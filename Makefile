# MotL v0.1: three prototype compilers, one corpus, the runtime, the IDE.

.PHONY: all c ocaml rust test kernel play stop corpus

all: c ocaml rust

c:
	$(MAKE) -C c

ocaml:
	dune build --root ocaml

rust:
	cargo build --release --quiet --manifest-path rust/Cargo.toml

# Every compiler against the corpus, plus where they disagree.
test: all
	python3 -I tools/run_corpus.py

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

# Regenerate the corpus from tools/gen_corpus.py (overwrites corpus files).
corpus:
	python3 -I tools/gen_corpus.py .
	python3 -I tools/gen_corpus_v01.py
