# MotL v0.2 compiler, C implementation.
#   make         build ./motlc
#   make check   build with UBSan and ASan, run the corpus with it, then
#                rebuild the normal ./motlc

CC      ?= cc
CFLAGS  ?= -std=c11 -O2 -Wall -Wextra -Werror
SAN     := -std=c11 -O1 -g -Wall -Wextra -Werror -fsanitize=undefined,address -fno-sanitize-recover=all -fno-omit-frame-pointer

SRCS := main.c util.c messages.c messages_table.c nfc.c nfc_table.c lexicon_table.c words.c source.c lexer.c parser.c types.c \
        builtins.c check.c handles.c emit.c
OBJS := $(SRCS:.c=.o)
HDRS := common.h messages.h builtins.h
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

# Regenerate the message templates from MESSAGES.md, the NFC tables
# from ../unicode, and the lexicon from ../lexicon (needs python3).
messages: messages_table.c
nfc: nfc_table.c
lexicon: lexicon_table.c

messages_table.c: ../MESSAGES.md gen_messages.py
	python3 -I gen_messages.py ../MESSAGES.md messages_table.c

nfc_table.c: ../unicode/decompositions.txt ../unicode/ccc.txt ../unicode/compositions.txt gen_nfc.py
	python3 -I gen_nfc.py ../unicode nfc_table.c

lexicon_table.c: $(wildcard ../lexicon/*.txt) ../tools/lexicon.py gen_lexicon.py
	python3 -I gen_lexicon.py lexicon_table.c

# The NFC tables against every line of unicode/nfc_tests.txt.
nfc-test: nfc_test.c nfc.c nfc_table.c util.c common.h
	$(CC) $(CFLAGS) -o ../build/nfc_test nfc_test.c nfc.c nfc_table.c util.c
	../build/nfc_test ../unicode/nfc_tests.txt

clean:
	rm -rf motlc $(OBJS) $(dir $(SANBIN))

.PHONY: check clean messages nfc lexicon nfc-test
