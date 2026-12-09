# WAV tools

Measure a WAV file's loudness, and normalize it to a loudness target. This is the first program of the audio engine (ROADMAP.md, phase 3): every later one reads and writes WAV files, and checks its output's loudness.

```
wav_tools measure FILE
wav_tools normalize FILE OUTPUT TARGET
```

`measure` prints the file's integrated loudness and its sample peak:

```
loudness -27.37 LUFS, peak -12.96 dBFS
```

`normalize` writes `OUTPUT`, the file with a gain that brings it to `TARGET` LUFS, a whole number like `-16`, and prints the gain:

```
gain 11.37 dB
```

Print each number rounded to hundredths. A number that ends in zeros may drop them, as `print_f64` does (`2.4` for 2.40); the checker reads the number.

## Reading

Accept these WAV files, in any sample rate that is a whole number of tens of hertz, with one or two channels:

| Format | `fmt ` chunk |
|---|---|
| 16-bit integer PCM | format 1, 16 bits |
| 24-bit integer PCM | format 1, 24 bits |
| 32-bit float | format 3, 32 bits |

Each of these may also come as format `0xFFFE` (WAVE_FORMAT_EXTENSIBLE), a `fmt ` chunk of at least 40 bytes whose subformat GUID, at byte 24, starts with the 2-byte format (1 or 3) and ends with the 14 bytes `00 00 00 00 10 00 80 00 00 AA 00 38 9B 71`. 24-bit files usually do.

A file is the 12 bytes `RIFF`, a size and `WAVE`, then chunks: a 4-byte id, a 4-byte little-endian size, and that many bytes, plus one zero byte when the size is odd. Use the first `fmt ` chunk and the first `data` chunk, wherever they are, and skip every other chunk (`LIST`, `fact`, `junk` and so on). The fixtures have all of these.

Samples are little-endian and interleaved, left first. Read them as numbers where full scale is 1.0: a 16-bit sample divided by 32768, a 24-bit one by 8388608, a float as it is.

## Measuring

Integrated loudness is ITU-R BS.1770-4's:

1. **K-weighting.** Filter each channel with two biquads, a high shelf and then a high-pass. Their coefficients depend on the sample rate. With `K = tan(π f0 / rate)`:
   - Shelf: `f0 = 1681.974450955533`, `Q = 0.7071752369554196`, `Vh = 10^(3.999843853973347 / 20)`, `Vb = Vh^0.4996667741545416`. With `a0 = 1 + K/Q + K²`: `b0 = (Vh + Vb·K/Q + K²) / a0`, `b1 = 2(K² − Vh) / a0`, `b2 = (Vh − Vb·K/Q + K²) / a0`, `a1 = 2(K² − 1) / a0`, `a2 = (1 − K/Q + K²) / a0`.
   - High-pass: `f0 = 38.13547087602444`, `Q = 0.5003270373238773`. `b0 = 1`, `b1 = −2`, `b2 = 1`, and `a1`, `a2` as for the shelf.
   - Each filter starts from rest: `y[n] = b0·x[n] + b1·x[n−1] + b2·x[n−2] − a1·y[n−1] − a2·y[n−2]`, with everything before the first sample zero. At 48 kHz these are the standard's own coefficients.
2. **Blocks.** A block is `rate × 4 / 10` samples (400 ms). Blocks start every `rate / 10` samples (100 ms), from the first sample, and the last block is the last one that fits whole. For each block, take the mean of the filtered samples' squares in each channel and add the channels: that's the block's power `z`. Its loudness is `−0.691 + 10·log10(z)`.
3. **Gates.** Keep the blocks louder than −70 LUFS. Their mean power, as a loudness, minus 10, is the relative gate: keep the blocks louder than that too.
4. The integrated loudness is the loudness of the kept blocks' mean power.

If no block is kept, because the file is shorter than 400 ms or quieter than −70 LUFS throughout, `measure` prints `silent`.

The sample peak is the largest absolute sample, in dBFS: `20·log10(peak)`.

Work in `f64`. The checker accepts each printed number within 0.05 of the reference's (the peak within 0.02).

## Normalizing

The gain is `TARGET − loudness` dB. **The peak stays at or under −1 dBFS:** if the gain would take the sample peak above −1 dBFS, use the gain that puts it at −1 dBFS exactly, and print `, limited` after it:

```
gain 2.41 dB, limited
```

Multiply every sample by `10^(gain / 20)`, in `f64`, and write `OUTPUT` with the input's channels, rate and sample format: an integer sample is the product times 32768 (or 8388608), rounded to the nearest integer (`round`, ties to even), and held within the format's range; a float sample is the product as `f32`. Write a plain header: `RIFF`, the size, `WAVE`, a 16-byte `fmt ` chunk with format 1 (integers) or 3 (floats), then `data`. Add the zero pad byte if the data's size is odd.

`OUTPUT` must not exist already. Work out every output byte before creating it, so that a failure leaves no file behind, except a failure to write the file itself.

## Errors

Print one line and exit with status 1, writing nothing:

| Line | When |
|---|---|
| `can't open the file` | `FILE` can't be opened or read |
| `not a WAV file` | it doesn't start with `RIFF`, a size and `WAVE`; a chunk runs past the end of the file; or it has no `fmt ` or `data` chunk |
| `unsupported format` | any format, bit depth, channel count or sample rate the table above doesn't allow, or a block align that isn't the channels times the sample's bytes |
| `silent` | `normalize` of a file `measure` calls silent |
| `can't write the output` | `OUTPUT` exists, or can't be created or written |

With any other arguments, print this and exit with status 2:

```
usage: wav_tools measure FILE
       wav_tools normalize FILE OUTPUT TARGET
```

`TARGET` is an optional `-` and one to three digits; anything else is a usage error.

## Checking

```bash
python3 -I targets/check.py wav_tools workspace/wav_tools
```

The checker runs the commands in [`output.expected`](fixtures/output.expected) in a fresh copy of the fixtures, and compares what each prints and its exit status. After each `normalize` it reads `OUTPUT`: every sample within one step of the reference's (float rounding for floats), and the result measured again: at the target within 0.05 LU, or peaking at −1 dBFS when limited.

The reference is [`targets/bs1770.py`](../bs1770.py) (`python3 -I targets/bs1770.py FILE.wav` measures a file). On the fixtures it agrees with `ears`, zpkt's loudness meter, to 0.0001 LU. pyloudnorm reads about 0.04 LU lower, because it designs its filters differently.

## The MotL part

The file's size is known only when it runs, so the samples go in a region (SPEC.md section 9.6): `file_size`, then `region_create`, then `region_take` a `slice of u8` for the file and a `slice of f64` for each channel. Parse the header with `shift_left` and `bit_or` on `u32`s. A float sample is `bitcast` from its `u32` bits, and back (section 5). The logarithms, powers and tangent are in the math library (section 6). Program arguments come from `argument_count` and `argument_copy` (section 9.5); parse `TARGET` by hand.

A choice fits the errors: one variant for each line above, failed from every step and printed in one place in `main`. A choice with data fits the sample formats: an integer format has a width and a scale, a float format has neither.
