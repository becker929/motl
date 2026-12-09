# Realtime

A synthesizer you can play while it runs. It plays a score, takes notes from MIDI keyboards, and takes settings typed on a control thread, all without a dropout. It is the audio engine's first real-time program (ROADMAP.md, phase 4): an audio thread that must never wait, a control thread beside it, and queues between them.

```
realtime render SCORE OUTPUT
realtime play SCORE [OUTPUT]
```

`render` plays `SCORE` into the WAV file `OUTPUT` as fast as it can, and prints how many frames it wrote:

```
wrote 144000 frames
```

`play` plays `SCORE` in real time, to the default output device, or with `OUTPUT` to a recording of it made in real time. While it plays, it takes notes from MIDI and commands from standard input. When the score ends, or on `quit`, it stops and prints how many blocks were late, that is, played as silence because the audio thread hadn't written them in time:

```
late blocks: 0
```

Both run the same synthesizer, block by block. With nothing typed and no MIDI, `play` writes exactly what `render` writes.

## The score

A score is lines of words separated by one or more spaces. Lines end with a newline; the last one may not. A blank line, or one whose first word starts with `#`, is skipped:

```
# Four chords under an arpeggio.
length 3.0
cutoff 0 600
note 0 0.7 57 90
note 0 0.1 69 70
cutoff 1.5 1800.5
volume 2.5 -6.5
```

| Line | Meaning |
|---|---|
| `length SECONDS` | how long the score is, 0.001 to 600 s. Every score has one; if there are several, the last counts |
| `note START HELD KEY VELOCITY` | a note from `START` for `HELD` seconds (0.001 to 600). `KEY` is a MIDI key, 0 to 127, where 69 is A 440 Hz; `VELOCITY` is 1 to 127 |
| `cutoff TIME HERTZ` | from `TIME` on, the filter's cutoff is `HERTZ`, 20 to 6000 |
| `volume TIME DECIBELS` | from `TIME` on, the volume is `DECIBELS`, −100 to 12 |

A time is one to four digits, and optionally a `.` and one to three more: whole milliseconds. At 48000 frames a second, a millisecond is 48 frames, so `0.25` is frame 12000. `START` and every `TIME` must be less than the length. A note may end after it; then it still sounds at the end.

`HERTZ` and `DECIBELS` are an optional `-`, one to five digits, and optionally a `.` and one to three more digits. Their value is the digits as a whole number divided by 10, 100 or 1000 for the digits after the point, in `f64`. The ranges include their ends.

Events happen at frames. At one frame, all the notes that end come first, then the settings, then the notes that start, each group in the order of the score's lines.

## The synthesizer

The rate is 48000 Hz and the output is stereo. The synthesizer has 16 voices. Compute every step in `f64` in the order written, so your results match the reference's to the last bit or nearly.

**Starting a note.** A counter counts every note that starts. For a note on `KEY`:

1. If a voice is holding `KEY` (its note started and hasn't ended), restart that voice, keeping its phases, filter and envelope.
2. Otherwise, take the first idle voice (in voice order) and clear it: phases, filter and envelope to 0.
3. Otherwise, take the voice whose note started first, and clear it.

Then set the voice: it holds `KEY`, with `frequency = 440 × 2^((KEY − 69) / 12)`, `step_1 = frequency × 1.003 / 48000` and `step_2 = frequency × 0.997 / 48000`. Its `gain = VELOCITY / 127 × 0.15`. Its `pan = (KEY − 60) / 48`, kept between −1 and 1, gives `left = 0.5 − 0.3 × pan` and `right = 0.5 + 0.3 × pan`.

**Ending a note** on `KEY`: every voice holding `KEY` lets go. It goes on sounding while its envelope falls.

**A voice is idle** when it holds nothing and its envelope is 0. All voices start idle.

**Settings.** The filter's `tune = 2 × sin(π × HERTZ / 48000)`, from a cutoff of 2000 Hz at the start. The volume's `gain = 10^(DECIBELS / 20)`, from 1 at the start.

**Each frame.** `left` and `right` start at 0. For each voice that isn't idle, in voice order:

```
if it holds a note:
  envelope = min(1, envelope + 1 / 240)
else:
  envelope = envelope × e^(−1 / 12000)
  if envelope < 0.0001: envelope = 0, and the voice adds nothing this frame
wave = (2 × phase_1 − 1) + (2 × phase_2 − 1)
phase_1 = phase_1 + step_1, then if phase_1 ≥ 1: phase_1 = phase_1 − 1
phase_2 = phase_2 + step_2, then the same
low = low + tune × band
high = 0.5 × wave − low − 0.8 × band
band = band + tune × high
out = low × envelope × gain
left = left + out × voice's left
right = right + out × voice's right
```

That is two sawtooth waves, a little apart, through a state-variable low-pass filter. Then a ping-pong echo, 14400 frames (0.3 s) long, adds to both. Keep two lines of 14400 samples and a position `p`, all starting at 0:

```
middle = 0.5 × (left + right)
late_left = line_left[p]
late_right = line_right[p]
line_left[p] = middle + 0.4 × late_right
line_right[p] = 0.4 × late_left
p = (p + 1) modulo 14400
left = (left + 0.3 × late_left) × volume
right = (right + 0.3 × late_right) × volume
```

## The output

The synthesizer runs in blocks of 128 frames, so the output holds the smallest whole number of blocks that covers the score's length: 3 seconds is 144000 frames, 1.001 seconds is 48128. Each sample is `truncate` to `f32` (nearest). The file has a plain header: `RIFF`, the size, `WAVE`, a 16-byte `fmt ` chunk with format 3, 2 channels, 48000 Hz, 384000 bytes a second, block align 8, 32 bits, then `data` and its size. The frames are interleaved, left first.

`OUTPUT` must not exist already.

## Playing

`play` runs two threads. The **audio thread** makes each block and hands it to the device with `audio_write`, which waits while the device has no room. It must be a `realtime` function (SPEC.md section 8.6): it never prints, takes memory or waits for anything else. The **control thread** reads commands from standard input, one a line, and passes them on:

| Command | What it does |
|---|---|
| `cutoff HERTZ` | sets the cutoff, as in a score |
| `volume DECIBELS` | sets the volume, as in a score |
| `level` | prints `level N`: the loudest sample of the blocks made since the last `level` (or since the start), as `20 × log10` of it rounded to the nearest whole number, halves up: `level -12`. If they were all 0, `level silent` |
| `quit` | stops playing |

Any other line prints `bad command`. A command counts from the start of the next block the audio thread makes. A `level` answer comes back from the audio thread through a queue, and the control thread prints it. At the end of standard input, the control thread stops reading, and the score plays on to its end.

MIDI comes from every source present when `play` starts, and from a virtual destination named `realtime` that another program, such as Live, can send to. A note on with velocity 0 is a note off. Control change 74 sets the cutoff to `20 × 300^(VALUE / 127)` Hz. Other messages are ignored. Like a command, a MIDI message counts from the start of the next block.

The score's notes and settings still happen at their exact frames: send them to the audio thread before it starts, and it applies each when its frame comes.

When the score ends, the audio thread stops, even if the control thread is waiting for a line. `play` then closes the device and prints `late blocks: N`, from `audio_late_blocks`. With `OUTPUT`, the recording is paced in real time, so it is a load test that makes no sound.

## Errors

Print one line and exit with status 1, writing nothing. Check the score first, then the output:

| Line | When |
|---|---|
| `can't open the score` | `SCORE` can't be opened or read |
| `bad score at line N` | line `N` is not blank, a comment or one of the lines above, a number is out of range, or an event's time is not less than the length. Report the first such line |
| `bad score: no length` | the score has no `length` |
| `can't write the output` | `OUTPUT` exists, or can't be created or written |
| `can't open the audio device` | `play` without `OUTPUT`, and the device won't open |
| `can't open MIDI` | `play`, and MIDI won't start |

With any other arguments, print these two lines and exit with status 2:

```
usage: realtime render SCORE OUTPUT
       realtime play SCORE [OUTPUT]
```

## Checking

```bash
python3 -I targets/check.py realtime workspace/realtime
```

The checker runs `render` on each score in a fresh copy of the fixtures, and compares what it prints, its exit status, and every sample, within 0.00001, with the reference, [`targets/polysynth.py`](../polysynth.py). `python3 -I targets/polysynth.py SCORE OUTPUT.wav` runs the reference on any score.

Then it plays three times, each to a recording, so nothing sounds:

1. `long.txt`, 8 seconds that use all 16 voices, with nothing typed, while every core is kept busy. The recording must be `render`'s, byte for byte, and `play` must take the 8 seconds and print `late blocks: 0`.
2. `long.txt`, typing `level`, `hello`, `volume -100`, `level`, `level` and `quit` half a second or so apart. It checks what each prints, that the recording ends at the `quit`, and that it is silent after the `volume`.
3. `quiet.txt`, which has no notes, while [`midi_send.c`](midi_send.c) sends control 74 and two notes to the destination `realtime`. The first note, at a cutoff of 20 Hz, must be far quieter than the second, at 6000 Hz; the second must have the pitch of key 69, and fade out after its note on with velocity 0.

The checker builds `midi_send` with `clang`. The three plays take about 20 seconds.

## The MotL part

The synthesizer's state is ordinary variables: an array of 16 voice structs and the settings. The echo's two lines come from a region, taken before the audio thread starts (section 9.6), and so does the block the audio thread fills.

Three queues connect the threads (section 9.7): the score's events, sent before the start; the control thread's commands; and the audio thread's answers. A `together` block runs the two threads (section 8.7), and nothing else is shared between them. `render` can call the same audio loop directly, with a recording device that isn't paced.
