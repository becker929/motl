# MotL v0.2: three prototype compilers, one corpus, the runtime, the IDE.
# Rust is the reference compiler and every tool's default (ROADMAP.md).

.PHONY: all c ocaml rust rust-check fuzz-rust test fuzz kernel play stop lexicon

all: rust c ocaml

c:
	$(MAKE) -C c

ocaml:
	dune build --root ocaml

rust:
	cargo build --release --quiet --manifest-path rust/Cargo.toml

# The Rust compiler's own checks (rust/README.md): clippy with the lints in
# rust/Cargo.toml as errors, the unit tests, and a short fuzz run seeded
# from the corpus.
rust-check:
	cargo clippy --manifest-path rust/Cargo.toml --all-targets --quiet -- -D warnings
	cargo test --manifest-path rust/Cargo.toml --quiet
	cargo run --manifest-path rust/Cargo.toml --profile fuzz --quiet --bin motlc_fuzz -- --cases 20000 --seed 1 corpus

# A longer run of the Rust compiler's fuzzer: make fuzz-rust FUZZ_SECONDS=3600 SEED=7
FUZZ_SECONDS ?= 600
fuzz-rust:
	cargo run --manifest-path rust/Cargo.toml --profile fuzz --quiet --bin motlc_fuzz -- --seconds $(FUZZ_SECONDS) --seed $(SEED) corpus

# The Rust compiler's own checks, the lexicons and the tables built from
# them, the grammar (LL(1), and the same as SPEC.md's), the stored form of
# every program and document, the reading-aloud test, every compiler against
# the corpus, and the differential fuzzer: where any two compilers disagree.
test: all rust-check
	python3 -I tools/lexicon.py
	python3 -I tools/grammar.py
	python3 -I tools/format.py --check corpus
	python3 -I tools/format.py --check --markdown README.md SPEC.md targets/http_server/TUTORIAL.md
	python3 -I tools/read_aloud.py --check
	python3 -I tools/run_corpus.py
	python3 -I tools/differential.py -n 1000 --seed 1

# A longer fuzzing run: make fuzz SEED=7 N=5000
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
