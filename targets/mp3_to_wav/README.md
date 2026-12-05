# MP3 to WAV

Decode `stereo_44k.mp3` into `stereo_44k.wav`, and `mono_48k.mp3` into `mono_48k.wav`, in the current directory. Write 16-bit PCM WAV (a RIFF header, then the samples, little-endian), with the input's channel count and sample rate.

The inputs are MPEG-1 Layer III, at constant bit rates of 128 and 64 kbit/s, with no ID3 tags, no Xing or LAME header and no CRC. One is stereo at 44.1 kHz, using LAME's joint stereo, so expect mid/side frames. The other is mono at 48 kHz. The checker compares your output with ffmpeg's decoding of the same files (`*.reference.wav`):
- **Alignment:** it lines the two up within one frame, since decoders differ in how many leading samples they keep.
- **Accuracy:** it requires an RMS difference of at most 2 and no sample more than 64 apart, in 16-bit units. A correct floating-point decoder lands far inside that.

What you'll need from the standard (ISO/IEC 11172-3) or a careful reference:
- frame headers, side information and the bit reservoir (main_data_begin)
- scale factors (scfsi) and Huffman decoding, with the big_values tables and the count1 tables
- requantization, reordering for short blocks, and mid/side stereo (intensity stereo is not used in these files)
- antialiasing, the IMDCT with windowing and overlap-add, frequency inversion, and the polyphase synthesis filterbank

The design doc's rule: **no libm**, so MotL has none. The `pow(x, 4/3)`, `2^(x/4)` and cosine values come from constant tables you generate offline, with a script of your own, and paste in as `constant` arrays. That keeps the output bit-exact across the three compilers. The Huffman tables are constants too.

Regenerating the fixtures (not needed; they're checked in):

```bash
ffmpeg -f lavfi -i "sine=frequency=440:sample_rate=44100:duration=2" -f lavfi -i "sine=frequency=660:sample_rate=44100:duration=2" -filter_complex "[0][1]amerge=inputs=2,volume=0.6" -c:a libmp3lame -b:a 128k -ar 44100 -id3v2_version 0 -write_xing 0 -fflags +bitexact stereo_44k.mp3
```

## The MotL part

This one tests the stack bound and the strict numeric rules under load: big arrays live in a decoder state struct passed `inout`, bits come out with `shift_right` and `bit_and` on unsigned types, and every float-to-int step is an explicit `truncate`. Raise `stack_budget` in `motl.toml` if the driver says so, and note how far you had to raise it.
