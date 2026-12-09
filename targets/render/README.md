# Render

Render a score of kicks, hats and pads to a WAV file. This is the audio engine's first instrument code (ROADMAP.md, phase 3): every sound is computed sample by sample, and every hit starts on its exact sample.

```
render SCORE OUTPUT
```

`render` reads the text file `SCORE`, writes `OUTPUT`, and prints how many frames it wrote:

```
wrote 360000 frames
```

## The score

A score is lines of words separated by one or more spaces. Lines end with a newline; the last one may not. A blank line, or one whose first word starts with `#`, is skipped.

```
# Four bars at 128 BPM.
rate 48000
tempo 128
length 64

0 kick 50 127
0 pad 57 30 70
2 hat closed 90
10 hat open 100
```

Three lines are settings:

| Line | Means | Range | If missing |
|---|---|---|---|
| `rate R` | samples per second | 8000 to 96000, a multiple of 10 | 48000 |
| `tempo T` | beats per minute | 40 to 300 | 120 |
| `length L` | the score's length in steps | 1 to 1024 | an error |

A setting may come anywhere, and a later line replaces an earlier one.

Every other line is a hit. It starts with its step, `S`, from 0 to 1023. A step is a sixteenth note, so step `S` starts at sample `S × R × 15 / T`, rounded down (whole numbers throughout).

| Line | Ranges |
|---|---|
| `S kick PITCH VELOCITY` | `PITCH` 20 to 200 (Hz) |
| `S hat closed VELOCITY` or `S hat open VELOCITY` | |
| `S pad NOTE STEPS VELOCITY` | `NOTE` 0 to 127 (MIDI, 69 is A 440 Hz); `STEPS` 1 to 1024, how long it's held |

`VELOCITY` is 1 to 127 for all three. A number is one to nine digits, `0` to `9`, nothing else.

## The sounds

The output is `L` steps long: the start of step `L`, in samples. For each hit, `n` counts its samples from 0 at its start, and `t = n / R` is its time in seconds. Compute every sample from `n` and `t`, not by adding a step to a running phase, which drifts. A sound that runs past the end is cut there.

**Kick.** A sine that falls from five times its pitch to its pitch, `R / 2` samples long (rounded down):

```
0.6 × VELOCITY / 127 × e^(−t / 0.08) × sin(2π × (PITCH × t + 0.12 × PITCH × (1 − e^(−t / 0.03))))
```

**Hat.** Noise, `R / 10` samples long for a closed hat and `R / 2` for an open one, with a decay `D` of 0.02 or 0.1. A hat stops early where the next hat that starts later begins, so a closed hat cuts off an open one. Hats on the same step don't cut each other. The noise comes from a `u32` `x`, which starts as `s × 2654435761 + 1` modulo 2³², where `s` is the hit's first sample; if that is 0, `x` starts as 1. For each sample, first step `x`:

```
x = x XOR (x << 13)      (in u32: the bits shifted out are dropped)
x = x XOR (x >> 17)
x = x XOR (x << 5)
white = x / 2³¹ − 1
```

The sample is `VELOCITY / 127 × e^(−t / D) × 0.5 × (white − previous white)`, where the previous white before the first sample is 0.

**Pad.** Four sines, held `STEPS` steps and then released. Its frequency is `f = 440 × 2^((NOTE − 69) / 12)`, and with `w = 2π × f × t` its tone is:

```
sin(w) + sin(1.004 × w) + sin(0.996 × w) + 0.5 × sin(0.5 × w)
```

It is held for `H` samples, from its start to the start of step `S + STEPS` (which may be past the end). Its attack is `A = R / 4` samples and its release `E = R / 2` (rounded down). The envelope is `min(1, n / A)` while `n < H`. After that it falls in a straight line, from `min(1, H / A)` at `n = H` to 0 at `n = H + E`, where the pad ends: `min(1, H / A) × (1 − (n − H) / E)`. The sample is `0.08 × VELOCITY / 127 × envelope × tone`.

**The mix** is the sum of every hit's samples. Work in `f64`, and turn each sum into an `f32` once, at the end (`truncate`, nearest).

## The output

`OUTPUT` is a mono 32-bit float WAV with a plain header: `RIFF`, the size, `WAVE`, a 16-byte `fmt ` chunk with format 3, 1 channel, rate `R`, `4 × R` bytes a second, block align 4, 32 bits, then `data` and its size. The samples follow, little-endian.

`OUTPUT` must not exist already. Work out every byte before creating it.

## Errors

Print one line and exit with status 1, writing nothing:

| Line | When |
|---|---|
| `can't open the score` | `SCORE` can't be opened or read |
| `bad score at line N` | line `N` is not blank, a comment, a setting or a hit, or one of its numbers is out of range. Report the first such line |
| `bad score: no length` | every line is good, but none is `length` |
| `bad score at line N` | every line is good, but the hit on line `N` starts at step `L` or later. Report the first such line |
| `can't write the output` | `OUTPUT` exists, or can't be created or written |

With any other number of arguments, print `usage: render SCORE OUTPUT` and exit with status 2.

## Checking

```bash
python3 -I targets/check.py render workspace/render
```

The checker runs the commands in [`output.expected`](fixtures/output.expected) in a fresh copy of the fixtures and compares what each prints and its exit status. It compares each `OUTPUT` with the golden render beside the score (`groove.reference.wav` for `groove.txt`): the same header and size, and every sample within 0.00001 (−100 dBFS).

The reference is [`targets/synth.py`](../synth.py): `python3 -I targets/synth.py SCORE OUTPUT.wav` renders a score. `groove.txt` is a four-bar loop worth listening to. `slow.txt` is the edge cases: a tempo where a step isn't a whole number of samples, two hats on one step, a pad released before its attack ends, and sounds cut at the end.

## The MotL part

A hit fits a choice with data (SPEC.md section 5): `kick with pitch, velocity`, `hat with open, velocity`, `pad with note, steps, velocity`, each with its step. A `match` in the render loop picks the sound.

The score's size, the number of hits and the output's length are known only when it runs, so they go in a region (section 9.6). One way: read the file into a `slice of u8`; parse it once to check it and count the hits; take a `slice of` hits and parse again to fill it; then take a `slice of f64` for the mix and a `slice of u8` for the file. The sines and exponentials are in the math library (section 6), and the noise needs `bit_exclusive_or`, `shift_left`, `shift_right` and `wrap_multiply` on `u32`s.
