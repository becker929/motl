# CompCert on macOS arm64

Checked 2026-11-03 on the Mac mini (Apple M6, macOS 27).

- **Version:** CompCert tag v3.18 (commit 14d6160, 2026-08-27). `ccomp -version` prints 3.17, because upstream didn't bump the VERSION file.
- **Target:** `aarch64-macos` is an official target ("AArch64, i.e. Apple silicon, MacOS"), since release 3.9.
- **Build dependencies:** Homebrew `rocq` 9.3.0 and `menhir` 20260209, with OCaml 5.5.2 and no opam.
- **Rocq version:** 9.3.0 is newer than CompCert accepts (9.0 to 9.2), so configure needs `-ignore-rocq-version`. With it, all 179 proof files check under Rocq 9.3; there are deprecation warnings only. The build takes 69 s.
- **Build commands:** `./configure -prefix ~/_agent_scratch/compcert/install -ignore-rocq-version aarch64-macos && make -j8 all && make install`
- **C dialect:** the default is `-std=c99`, and it also accepts c11 and c18. `_Static_assert` is accepted under c99, and a false one fails the build.
- **Slice 1 results:** all 42 run and trap programs (C from `c/motlc`) pass with `ccomp -I runtime OUT.c motl_rt.o`. They pass under default flags, `-std=c99`, `-std=c11`, `-std=c18` and `-O0`, with `-Wall -Werror`, and ccomp prints no diagnostics.
- **Assembler warning:** CompCert writes `\077` back into string data as a literal `?`, so Apple's assembler warns "trigraph ignored". The warning is harmless, and `-Werror` doesn't cover it.
- **The interpreter can't run MotL programs:** `ccomp -interp` has no model for `memcpy`, `write` or `_exit`.
- **Reproduce:** compile the runtime and an emitted file with `~/_agent_scratch/compcert/install/bin/ccomp -I runtime OUT.c runtime/motl_rt.c -o PROGRAM`, then run it. The check covered slice 1; rerunning it on v0.1 output is a follow-up.

**Conclusion:** the C99 plus `_Static_assert` dialect works on both Clang and CompCert here. The design doc's gate for the C dialect ("CompCert's C version and macOS arm64 support are checked") is met.
