# MotL: the Rust compiler, one corpus, the runtime, the IDE.
# C and OCaml were frozen at v0.2 and live in git history (ROADMAP.md, phase 2).

.PHONY: all rust rust-target rust-check check check-steps selfhost-fmt selfhost-front selfhost-names selfhost-types selfhost-proofs selfhost-c selfhost-fixed-point test-long test-long-steps test fuzz-rust fuzz-interp kernel threads threads-tsan audio audio-device play stop lexicon wasm check-wasm profile-test

all: rust

# Rust builds (rust/README.md, "Builds"). tools/rust_target.py cleans
# rust/target when a new toolchain or a full disk calls for it. CI builds
# once from scratch, so incremental files would only take disk there.
RUST_TARGET_MB ?= 500
ifdef CI
export CARGO_INCREMENTAL = 0
endif

rust: rust-target
	cargo build --release --quiet --manifest-path rust/Cargo.toml

rust-target:
	@python3 -I tools/rust_target.py --budget-mb $(RUST_TARGET_MB)

# The tests come in two tiers. `make check` is the fast one: every CI run,
# and before each commit. `make test-long` is what it leaves out: before a
# merge, and on a schedule in CI. `make test` runs both.
#
# Each tier has a time budget. One that passes but runs over it fails, and
# names its slowest steps (tools/time_budget.py; rust/README.md, "When it
# gets slow"). make check-steps and make test-long-steps skip the budget.
CHECK_SECONDS ?= 30
LONG_SECONDS ?= 60
BUDGET = python3 -I tools/time_budget.py
TIMED = --no-print-directory SHELL=$(CURDIR)/tools/time_budget.py

check:
	@$(BUDGET) check $(CHECK_SECONDS) $(MAKE) $(TIMED) check-steps

test-long:
	@$(BUDGET) test-long $(LONG_SECONDS) $(MAKE) $(TIMED) test-long-steps

# The Rust compiler's own fast checks (rust/README.md): clippy with the
# lints in rust/Cargo.toml as errors, the unit tests, and 2,000 fuzz cases.
rust-check: rust
	cargo clippy --manifest-path rust/Cargo.toml --all-targets --quiet -- -D warnings
	cargo test --manifest-path rust/Cargo.toml --quiet
	rust/target/release/motlc_fuzz --cases 2000 --seed 1 corpus

# The fast tier: the Rust compiler's checks, the lexicons (and the tests of
# their synonym rule) and the tables built from them, the data files of the
# compiler written in MotL (tools/selfhost_data.py), the grammar (LL(1),
# and the same as SPEC.md's), the stored form of every program and document,
# no call two deep in the compiler in MotL (tools/flatness.py --nested),
# the reading-aloud test, the examples of The Mot Language Book
# (tools/book.py), the language server (tools/lsp_check.py), the stack
# budgets of the compiler in MotL, each at most four times its need
# (tools/stack_budgets.py), and the corpus two ways: compiled to C, and in
# the reference interpreter (`motlc run`), which must agree.
check-steps: rust-check
	python3 -I tools/lexicon.py
	python3 -I tools/test_lexicon.py
	python3 -I tools/selfhost_data.py
	python3 -I tools/grammar.py
	rust/target/release/motlc fmt --check corpus selfhost
	rust/target/release/motlc fmt --check --markdown README.md SPEC.md targets/http_server/TUTORIAL.md
	python3 -I tools/flatness.py --nested --check
	python3 -I tools/read_aloud.py --check
	python3 -I tools/book.py
	python3 -I tools/lsp_check.py
	python3 -I tools/test_build_cache.py
	python3 -I tools/stack_budgets.py
	python3 -I tools/run_corpus.py rust interp

# motlfmt, the formatter written in MotL (selfhost/fmt), against motlc fmt:
# every program and mutated copies of each, in print and check mode, and
# its --why against motlc's first error. About 25 s, so not in check-steps.
selfhost-fmt: rust
	python3 -I tools/selfhost_fmt.py

# The parser written in MotL (selfhost/front), through motltree
# (selfhost/tree), against the hidden `motlc tree`: the tree or the first
# error of every program, mutated copies of each, and programs nested
# 199 to 2,000 levels deep. About 10 s with its build, so not in check-steps.
selfhost-front: rust
	python3 -I tools/selfhost_front.py

# The name checks written in MotL (selfhost/names), through motlnames
# (selfhost/namer), against the hidden `motlc names`: steps 1 to 8 of every
# file and package, and of copies made to break a name. About 20 s with
# its build, so not in check-steps.
selfhost-names: rust
	python3 -I tools/selfhost_names.py

# The type checks written in MotL (selfhost/types), through motlnames
# --types, against the hidden `motlc types`: the types written in every
# file and package, and the first error where it is a name error, a type
# error of the slice built so far, or a parse or package error; on copies
# made to break a type too. About 20 s with its build, so not in
# check-steps.
selfhost-types: rust
	python3 -I tools/selfhost_types.py

# The proofs written in MotL (selfhost/types), through motlnames --check,
# against the hidden `motlc check`: the first error of a build, on every
# program, package and mutated copy; every `.err` file of the corpus is
# the gate. About a minute with its build, so not in check-steps.
selfhost-proofs: rust
	python3 -I tools/selfhost_proofs.py

# The C emitter written in MotL (selfhost/emit), through motlnames --c
# and --c-test, against motlc's C, byte for byte: every program of
# corpus/run and corpus/trap and every program package, and every test
# file and package's tests.
selfhost-c: rust
	python3 -I tools/selfhost_c.py

# Stage 6, the fixed point: motlnames compiles itself, and the C the
# compiler it builds writes for itself is the C it wrote, byte for byte
# (and Rust's). About a minute and a half.
selfhost-fixed-point: rust
	python3 -I tools/selfhost_fixed_point.py

# The long tier: the unit tests marked #[ignore] and 20,000 more fuzz cases.
test-long-steps: all
	cargo test --manifest-path rust/Cargo.toml --quiet -- --ignored
	rust/target/release/motlc_fuzz --cases 20000 --seed 2 corpus

# Both tiers, the fast one first: a failure there stops before the long one.
# Then the WebAssembly build, against the native compiler.
test: check
	$(MAKE) test-long
	$(MAKE) check-wasm

# The compiler for a page, with no server (rust/README.md, "WebAssembly"):
# motlc_wasm, which checks and formats, built for WebAssembly into
# build/motlc.wasm. The IDE runs it in the browser. Its stack is in its own
# memory: 8 MiB, ten times what 200 levels of nesting need.
WASM_STACK ?= 8388608
wasm: rust-target
	@rustup target add wasm32-wasip1 >/dev/null 2>&1 || true
	CARGO_TARGET_WASM32_WASIP1_RUSTFLAGS="-C link-arg=-zstack-size=$(WASM_STACK)" \
		cargo build --quiet --profile wasm --target wasm32-wasip1 --bin motlc_wasm --manifest-path rust/Cargo.toml
	@mkdir -p build
	cp rust/target/wasm32-wasip1/wasm/motlc_wasm.wasm build/motlc.wasm

# The WebAssembly build under node, against the native compiler: every corpus
# program's check and stored form, and every document's (tools/wasm_check.js).
check-wasm: rust wasm
	node tools/wasm_check.js

# A longer run of the Rust compiler's fuzzer: make fuzz-rust FUZZ_SECONDS=3600 SEED=7
FUZZ_SECONDS ?= 600
SEED ?= 1
fuzz-rust: rust
	rust/target/release/motlc_fuzz --seconds $(FUZZ_SECONDS) --seed $(SEED) corpus

# The same, with each mutant that compiles also built with clang and run, to
# agree with the interpreter: make fuzz-interp FUZZ_SECONDS=600 SEED=7
fuzz-interp: rust
	rust/target/release/motlc_fuzz --seconds $(FUZZ_SECONDS) --seed $(SEED) --against-c corpus

# Regenerate the compiler's word table from lexicon/ (SPEC.md section 7.5),
# and its table of built-ins from SPEC.md (sections 6, 9 and 14.2).
lexicon:
	python3 -I rust/tools/gen_lexicon.py rust/src/lexicon_data.rs
	python3 -I rust/tools/gen_builtins.py rust/src/builtins_data.rs

# The runtime's kernel contracts against the real OS (runtime/test/test_kernel.c):
# files, sockets, regions and standard input.
kernel:
	mkdir -p build
	clang -std=c99 -O1 -g -Wall -Wextra -Werror -fsanitize=undefined,address -fno-sanitize-recover=all \
		-I runtime runtime/test/test_kernel.c runtime/motl_rt.c -o build/test_kernel
	build/test_kernel

# The runtime's queues and threads (runtime/test/test_threads.c): one thread,
# then senders and receivers on threads at once. `make threads-tsan` runs the
# same under ThreadSanitizer, which can't share a build with AddressSanitizer.
threads:
	mkdir -p build
	clang -std=c99 -O1 -g -Wall -Wextra -Werror -fsanitize=undefined,address -fno-sanitize-recover=all \
		-I runtime runtime/test/test_threads.c runtime/motl_rt.c -o build/test_threads
	build/test_threads

threads-tsan:
	mkdir -p build
	clang -std=c99 -O1 -g -Wall -Wextra -Werror -fsanitize=thread \
		-I runtime runtime/test/test_threads.c runtime/motl_rt.c -o build/test_threads_tsan
	TSAN_OPTIONS=halt_on_error=1 build/test_threads_tsan

# The audio device and MIDI against the real OS (runtime/test/test_audio.c):
# recordings, a paced load test with every core busy, MIDI sent to a virtual
# destination. audio-device also plays half a second of silence on the
# default output. Standard input is in motl_rt.c, tested by `make kernel`.
AUDIO_FRAMEWORKS = -framework AudioToolbox -framework CoreAudio -framework CoreMIDI -framework CoreFoundation
audio:
	mkdir -p build
	clang -std=c99 -O1 -g -Wall -Wextra -Werror -fsanitize=undefined,address -fno-sanitize-recover=all \
		-I runtime runtime/test/test_audio.c runtime/motl_audio.c $(AUDIO_FRAMEWORKS) -o build/test_audio
	build/test_audio < /dev/null
	clang -std=c99 -O1 -g -Wall -Wextra -Werror -fsanitize=thread \
		-I runtime runtime/test/test_audio.c runtime/motl_audio.c $(AUDIO_FRAMEWORKS) -o build/test_audio_tsan
	build/test_audio_tsan < /dev/null

audio-device: audio
	build/test_audio device < /dev/null

# The profiler (tools/profiler.py; SPEC.md section 15.3) on a package whose
# time goes to one known function and line. It samples a real run, needs
# macOS in Developer Mode, and takes about 2 s, so it isn't in check-steps.
profile-test: rust
	python3 -I tools/test_profile.py

# The IDE runs on 127.0.0.1:8850 under the LaunchAgent me.anthonybecker.motl-ide
# (~/Library/LaunchAgents), or, on a Mac without it, in tmux session motl-ide.
# It checks and formats in the browser with build/motlc.wasm, or on the server
# without it. `make play` restarts it so it runs the code checked out now.
IDE_AGENT = gui/$(shell id -u)/me.anthonybecker.motl-ide
play: all
	-$(MAKE) --no-print-directory wasm
	launchctl kickstart -k $(IDE_AGENT) 2>/dev/null || tmux has-session -t motl-ide 2>/dev/null || tmux new-session -d -s motl-ide ./ide/serve.sh
	@echo "http://127.0.0.1:8850/"

# Under the LaunchAgent: launchctl bootout $(IDE_AGENT)
stop:
	tmux kill-session -t motl-ide
