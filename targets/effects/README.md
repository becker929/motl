# Effects

Run a chain of effects over a WAV file: EQ, compressor, saturator, delay and reverb. These are the audio engine's first effects (ROADMAP.md, phase 3), and its first tight inner loops: filters and delay lines, sample by sample.

```
effects CHAIN INPUT OUTPUT
```

`effects` reads the text file `CHAIN` and the WAV file `INPUT`, runs each effect in turn over the whole file, writes `OUTPUT`, and prints how many frames it wrote:

```
wrote 96000 frames
```

## The chain

A chain is lines of words separated by one or more spaces. Lines end with a newline; the last one may not. A blank line, or one whose first word starts with `#`, is skipped. Every other line is one effect, run in the order of the lines:

```
# A bus chain.
eq high_pass 30 0 0.7
compress -20 3 10 150 4
saturate 4.5 0.25
delay 375 0.3 0.15
reverb 0.6 0.4 0.2
```

| Line | Ranges |
|---|---|
| `eq TYPE FREQUENCY GAIN Q` | `TYPE` is `peak`, `low_shelf`, `high_shelf`, `low_pass` or `high_pass`; `FREQUENCY` 20 to 20000 Hz; `GAIN` −24 to 24 dB (the passes don't use it); `Q` 0.1 to 10 |
| `compress THRESHOLD RATIO ATTACK RELEASE MAKEUP` | `THRESHOLD` −60 to 0 dB; `RATIO` 1 to 20; `ATTACK` 0.1 to 500 ms; `RELEASE` 1 to 5000 ms; `MAKEUP` 0 to 24 dB |
| `saturate DRIVE MIX` | `DRIVE` 0 to 36 dB; `MIX` 0 to 1 |
| `delay TIME FEEDBACK MIX` | `TIME` 1 to 2000 ms; `FEEDBACK` 0 to 0.95; `MIX` 0 to 1 |
| `reverb SIZE DAMPING MIX` | each 0 to 1 |

A number is an optional `-`, one to six digits, and optionally a `.` and one to three more digits: `-4.5`, `0.707`, `16000`. Its value is the digits as a whole number divided by 10, 100 or 1000 for the digits after the point, in `f64`. That division gives the `f64` nearest the decimal, so `0.7` is exactly the `0.7` in your code. The ranges include their ends.

## Reading

Accept what [`wav_tools`](../wav_tools/README.md#reading) accepts (16- and 24-bit integers and 32-bit floats, plain or extensible, mono or stereo), at a rate of at least 44100 Hz. Read the samples as numbers where full scale is 1.0, into `f64`.

## The effects

`R` is the sample rate. Every effect works on each channel's samples `x[n]` in `f64`, from the first sample to the last, and starts from rest: every earlier sample, and every delay line, is zero. Compute each step in the order written, so your results match the reference's to the last bit or nearly.

**EQ** is a biquad from Robert Bristow-Johnson's Audio EQ Cookbook. With `A = 10^(GAIN / 40)`, `w = 2π × FREQUENCY / R`, `c = cos(w)`, `α = sin(w) / (2 × Q)` and `s = 2 × √A × α`:

| `TYPE` | `b0` | `b1` | `b2` | `a0` | `a1` | `a2` |
|---|---|---|---|---|---|---|
| `peak` | `1 + α × A` | `−2c` | `1 − α × A` | `1 + α / A` | `−2c` | `1 − α / A` |
| `low_shelf` | `A × ((A + 1) − (A − 1) × c + s)` | `2A × ((A − 1) − (A + 1) × c)` | `A × ((A + 1) − (A − 1) × c − s)` | `(A + 1) + (A − 1) × c + s` | `−2 × ((A − 1) + (A + 1) × c)` | `(A + 1) + (A − 1) × c − s` |
| `high_shelf` | `A × ((A + 1) + (A − 1) × c + s)` | `−2A × ((A − 1) + (A + 1) × c)` | `A × ((A + 1) + (A − 1) × c − s)` | `(A + 1) − (A − 1) × c + s` | `2 × ((A − 1) − (A + 1) × c)` | `(A + 1) − (A − 1) × c − s` |
| `low_pass` | `(1 − c) / 2` | `1 − c` | `(1 − c) / 2` | `1 + α` | `−2c` | `1 − α` |
| `high_pass` | `(1 + c) / 2` | `−(1 + c)` | `(1 + c) / 2` | `1 + α` | `−2c` | `1 − α` |

Divide `b0`, `b1`, `b2`, `a1` and `a2` by `a0`, then filter each channel: `y[n] = b0·x[n] + b1·x[n−1] + b2·x[n−2] − a1·y[n−1] − a2·y[n−2]`.

**Compress** turns down whatever is louder than the threshold, the same amount on every channel. Its attack and release are one-pole smoothers, with `up = e^(−1 / (ATTACK × R / 1000))` and `down = e^(−1 / (RELEASE × R / 1000))`. The reduction `g`, in dB, starts at 0. For each frame:

1. `peak` is the largest `|x|` of the frame's channels. Its level is `20 × log10(peak)` dB if `peak > 0.00001`, and −100 dB otherwise.
2. The reduction it wants is `max(0, level − THRESHOLD) × (1 − 1 / RATIO)`.
3. If that is more than `g`, `g = up × g + (1 − up) × want`. Otherwise `g = down × g + (1 − down) × want`.
4. Multiply each of the frame's samples by `10^((MAKEUP − g) / 20)`.

**Saturate** rounds off peaks with `tanh`. With `d = 10^(DRIVE / 20)`, each sample becomes `MIX × (tanh(d × x) / tanh(d)) + (1 − MIX) × x`.

**Delay** is an echo that repeats. Its line is `L = floor(TIME × R / 1000)` samples long (`TIME × R` first, in `f64`). For each channel, keep a line of `L` samples and a position `p`, both starting at 0. For each sample:

```
late = line[p]
line[p] = x + FEEDBACK × late
p = (p + 1) modulo L
x becomes (1 − MIX) × x + MIX × late
```

**Reverb** is Jezar's Freeverb. Its `input` is the sum of the frame's dry channels (before the reverb changes any of them), times 0.015. Each output channel runs that input through eight damped combs, added together, then through four allpasses one after another. Their lengths are these, at 44100 Hz:

| | Lengths |
|---|---|
| Combs | 1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617 |
| Allpasses | 556, 441, 341, 225 |

For the second channel, add 23 to each length. At rate `R`, a length `N` becomes `floor(N × R / 44100)` (whole numbers). Each comb and allpass has its own line of that length and its own position, starting at 0. Each comb also has a store, starting at 0. With `feedback = SIZE × 0.28 + 0.7` and `damp = DAMPING × 0.4`, for each frame:

```
wet = 0
for each comb, in the order of the table:
  out = line[p]
  store = out × (1 − damp) + store × damp
  line[p] = input + store × feedback
  p = (p + 1) modulo the comb's length
  wet = wet + out
for each allpass, in order:
  late = line[p]
  line[p] = wet + late × 0.5
  p = (p + 1) modulo the allpass's length
  wet = late − wet
x becomes MIX × (wet × 3) + (1 − MIX) × x
```

## The output

`OUTPUT` has the input's channels, rate and number of frames, as 32-bit floats: each sample is `truncate` to `f32` (nearest). The reverb and delay are cut at the end of the file. Write a plain header: `RIFF`, the size, `WAVE`, a 16-byte `fmt ` chunk with format 3, the channels, rate, `4 × channels × R` bytes a second, block align `4 × channels`, 32 bits, then `data` and its size.

`OUTPUT` must not exist already. Work out every byte before creating it.

## Errors

Print one line and exit with status 1, writing nothing. Check the chain first, then the input, then the output:

| Line | When |
|---|---|
| `can't open the chain` | `CHAIN` can't be opened or read |
| `bad chain at line N` | line `N` is not blank, a comment or an effect, or one of its numbers is out of range. Report the first such line |
| `can't open the input` | `INPUT` can't be opened or read |
| `not a WAV file` | as in `wav_tools` |
| `unsupported format` | as in `wav_tools`, or a rate below 44100 Hz |
| `can't write the output` | `OUTPUT` exists, or can't be created or written |

With any other number of arguments, print `usage: effects CHAIN INPUT OUTPUT` and exit with status 2.

## Checking

```bash
python3 -I targets/check.py effects workspace/effects
```

The checker runs the commands in [`output.expected`](fixtures/output.expected) in a fresh copy of the fixtures and compares what each prints and its exit status. It works out what each `OUTPUT` should hold with the reference, [`targets/effects.py`](../effects.py), and checks the header, the size, and every sample within 0.00001 (−100 dBFS). It takes a few seconds, most of them the reference's reverb.

There is one chain per effect, so a failure points at one, then two whole chains: `master.txt` on the stereo drums and `vocal.txt` on the mono voice. `python3 -I targets/effects.py CHAIN INPUT.wav OUTPUT.wav` runs the reference on any file.

## The MotL part

Read the input as `wav_tools` does; its WAV code can be copied whole. An effect fits a choice with data (SPEC.md section 5): `eq with kind, frequency, gain, quality`, `compress with ...`, and so on, kept in a `slice` taken from a region once the chain's length is known.

The delay lines are the new part. Their lengths are known only when the program runs, so they come from a region too (section 9.6), and a position that wraps around must be proved in range at every read and write: `if less(position, length(values: line)) then`, or a handler. A slice can't be stored in a struct, so the reverb's 16 lines can live in one long slice, each at its own offset.
