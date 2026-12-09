# MotL v0.2: three prototype compilers, one corpus, the runtime, the IDE.
# Rust is the reference compiler and every tool's default (ROADMAP.md).

.PHONY: all c ocaml rust rust-target rust-check check check-steps test-long test-long-steps test fuzz-rust fuzz kernel play stop lexicon

all: rust c ocaml

c:
	$(MAKE) -C c

ocaml:
	dune build --root ocaml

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

# The fast tier: the Rust compiler's checks, the lexicons and the tables built
# from them, the grammar (LL(1), and the same as SPEC.md's), the stored form of
# every program and document, the reading-aloud test, the v0.1 converter, and
# the corpus against the Rust compiler.
check-steps: rust-check
	python3 -I tools/lexicon.py
	python3 -I tools/grammar.py
	python3 -I tools/format.py --check corpus
	python3 -I tools/format.py --check --markdown README.md SPEC.md targets/http_server/TUTORIAL.md
	python3 -I tools/read_aloud.py --check
	python3 -I tools/test_upgrade.py
	python3 -I tools/run_corpus.py rust

# The long tier: the unit tests marked #[ignore], 20,000 more fuzz cases, the
# C and OCaml compilers against the corpus, and the differential fuzzer: where
# any two compilers disagree.
test-long-steps: all
	cargo test --manifest-path rust/Cargo.toml --quiet -- --ignored
	rust/target/release/motlc_fuzz --cases 20000 --seed 2 corpus
	python3 -I tools/run_corpus.py c ocaml
	python3 -I tools/differential.py -n 1000 --seed 1

# Both tiers, the fast one first: a failure there stops before the long one.
test: check
	$(MAKE) test-long

# A longer run of the Rust compiler's fuzzer: make fuzz-rust FUZZ_SECONDS=3600 SEED=7
FUZZ_SECONDS ?= 600
fuzz-rust: rust
	rust/target/release/motlc_fuzz --seconds $(FUZZ_SECONDS) --seed $(SEED) corpus

# A longer differential run: make fuzz SEED=7 N=5000
SEED ?= 1
N ?= 3000
fuzz: all
	python3 -I tools/differential.py -n $(N) --seed $(SEED)

# Regenerate each compiler's word table from lexicon/ (SPEC.md section 7.5).
lexicon:
	python3 -I c/gen_lexicon.py c/lexicon_table.c
	python3 -I ocaml/gen_lexicon.py ocaml/bin/lexicon_data.ml
	python3 -I rust/tools/gen_lexicon.py rust/src/lexicon_data.rs

# The runtime's kernel contracts against the real OS (runtime/test/test_kernel.c).
kernel:
	mkdir -p build
	clang -std=c99 -O1 -g -Wall -Wextra -Werror -fsanitize=undefined,address -fno-sanitize-recover=all \
		-I runtime runtime/test/test_kernel.c runtime/motl_rt.c -o build/test_kernel
	build/test_kernel

# The IDE runs in tmux session motl-ide on 127.0.0.1:8850.
play: all
	tmux has-session -t motl-ide 2>/dev/null || tmux new-session -d -s motl-ide ./ide/serve.sh
	@echo "http://127.0.0.1:8850/"

stop:
	tmux kill-session -t motl-ide
