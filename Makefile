# MotL slice 1: three prototype compilers, one corpus, one playground.

.PHONY: all c ocaml rust test play stop corpus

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

# The playground runs in tmux session motl-playground on 127.0.0.1:8850.
play: all
	tmux has-session -t motl-playground 2>/dev/null || tmux new-session -d -s motl-playground ./playground/serve.sh
	@echo "http://127.0.0.1:8850/"

stop:
	tmux kill-session -t motl-playground

# Regenerate the corpus from tools/gen_corpus.py (overwrites corpus files).
corpus:
	python3 -I tools/gen_corpus.py .
	python3 -I tools/gen_corpus_v01.py
