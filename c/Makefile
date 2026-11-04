# MotL slice 1 compiler, C implementation.
#   make         build ./motlc
#   make check   build with UBSan and ASan, run the corpus with it, then
#                rebuild the normal ./motlc

CC      ?= cc
CFLAGS  ?= -std=c11 -O2 -Wall -Wextra -Werror
SAN     := -std=c11 -O1 -g -Wall -Wextra -Werror -fsanitize=undefined,address -fno-sanitize-recover=all -fno-omit-frame-pointer

SRCS := main.c util.c messages.c messages_table.c source.c lexer.c parser.c checker.c emitter.c
OBJS := $(SRCS:.c=.o)
HDRS := common.h messages.h
# Outside the source tree: ../build is ignored by git.
SANBIN := ../build/c-san/motlc

motlc: $(OBJS)
	$(CC) $(CFLAGS) -o $@ $(OBJS)

%.o: %.c $(HDRS)
	$(CC) $(CFLAGS) -c -o $@ $<

$(SANBIN): $(SRCS) $(HDRS)
	@mkdir -p $(dir $(SANBIN))
	$(CC) $(SAN) -o $@ $(SRCS)

# The corpus runner always runs c/motlc, so the sanitizer build stands in
# for it during the run and the normal build is restored afterwards.
check: $(SANBIN)
	rm -f motlc
	cp $(SANBIN) motlc
	cd .. && python3 -I tools/run_corpus.py c; status=$$?; rm -f c/motlc; $(MAKE) -C c motlc >/dev/null; exit $$status

# Regenerate the message templates from MESSAGES.md (needs python3).
messages:
	python3 -I gen_messages.py ../MESSAGES.md messages_table.c

clean:
	rm -rf motlc $(OBJS) $(dir $(SANBIN))

.PHONY: check clean messages
