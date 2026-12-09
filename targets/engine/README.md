# Engine

Render a song of tracks, effects, sends and automation to a stereo mix and stems. This is the first program that can take a song away from Live (ROADMAP.md, phase 5). A zpkt adapter turns an agent's song spec into a project file and runs this program where it would ask Live for a bounce.

```
engine PROJECT MIX [TRACK STEM]...
```

`engine` reads the text file `PROJECT` and writes the mix to `MIX`. Each `TRACK STEM` pair, up to four, also writes that track's own signal to `STEM`. It prints how many frames each file has:

```
wrote 744000 frames
```

Every output must match the reference's byte for byte, so this brief gives the order of every floating-point step. Compute in `f64`, in the order written, left to right.

## The project

A project is lines of words separated by one or more spaces. Lines end with a newline; the last one may not. A blank line, or one whose first word starts with `#`, is skipped. Only the space byte separates words: a tab or a carriage return is part of a word, so a file with Windows line ends is bad at its first line that isn't a comment.

```
# Two bars at 124 BPM: drums and a bass.
tempo 124
bars 2
track drums kit
track bass synth
sample drums 36 kick.wav
sample drums 42 closed.wav
sample drums 46 open.wav
choke drums 42 46
note drums 0 0.25 36 120
note drums 0.5 0.25 42 90
note bass 0 1.5 33 100
effect bass eq low_pass 900 0 0.7
effect bass saturate 6 0.5
volume bass -6
pan bass -0.2
send drums space 0.15
automate bass cutoff 0 300
automate bass cutoff 8 2400
```

Every line but `tempo`, `bars` and `bounce` names a track, which must be declared by an earlier `track` line.

| Line | Means | Ranges |
|---|---|---|
| `tempo T` | beats per minute | 40 to 300, with up to two decimals |
| `bars B` | the song's length, four beats to a bar | 1 to 128 |
| `bounce FIRST LAST` | which bars the outputs hold, counting from 1 | `1 ≤ FIRST ≤ LAST ≤ B`; if missing, all of them |
| `track NAME KIND` | a track; `KIND` is `kit` or `synth` | up to 8 tracks; `NAME` is 1 to 40 bytes of `a`–`z`, `0`–`9`, `_` and `-`, not `space` or `echo`, and not a name already declared |
| `sample NAME PITCH FILE` | the sound a kit plays for `PITCH` | `PITCH` 0 to 127, one sample a pitch; `FILE` is a path relative to the project's folder |
| `choke NAME PITCH PITCH...` | pitches that cut each other off | 2 to 8 different pitches; a pitch is in at most one choke of its track |
| `note NAME BEAT LENGTH PITCH VELOCITY` | a note | `BEAT` from 0, before the song's end; `LENGTH` above 0; `PITCH` 0 to 127; `VELOCITY` 1 to 127; up to 65536 notes in all |
| `effect NAME KIND ...` | the next effect in the track's chain | the effects target's chain lines: `eq`, `compress`, `saturate`, `delay`, `reverb`, with their ranges; up to 8 a track |
| `volume NAME DECIBELS` | the track's fader | −70 to 6; −70 is silence; default 0 |
| `pan NAME PAN` | balance | −1 to 1; default 0 |
| `send NAME RETURN LEVEL` | how much goes to a return | `RETURN` is `space` or `echo`; `LEVEL` 0 to 1; default 0 |
| `automate NAME WHAT BEAT VALUE` | a point of an automation line | `WHAT` is `volume`, `pan`, `space`, `echo` or (synth tracks) `cutoff`; `BEAT` from 0, and it may be at or past the song's end; `VALUE` in that setting's range, `cutoff` 20 to 6000 Hz; up to 65536 points in all |

Kits only take `sample` and `choke`; synth tracks only `cutoff`. If a project has several `tempo`, `bars` or `bounce` lines, the last counts. So it does for a track's `volume`, its `pan`, and its `send` to each return.

**Numbers.** A whole number (`bars`, `bounce`'s bars, a pitch, a velocity) is one to three digits. A tempo is one to three digits, and optionally `.` and one or two more. A beat or a length is one to six digits, and optionally `.` and one to three more: a whole number of thousandths of a beat, so it can say a sixteenth (0.25) and a sixteenth triplet (0.167 is close enough). Neither has a sign. Every other number (a volume, a pan, a send's level, an automation value, and the effects' numbers) is the effects target's: an optional `-`, one to six digits, and optionally `.` and one to three more. Its value is the digits as a whole number divided by 10, 100 or 1000 for the digits after the point, in `f64`, negated if it has a `-`. The ranges include their ends.

**Samples.** A `sample` line's file is read at `PROJECT`'s path up to and including its last `/`, followed by `FILE`; if `PROJECT` has no `/`, at `FILE` itself. So `sample drums 36 ../kit/kick.wav` in `songs/a.txt` reads `songs/../kit/kick.wav`. A sample file is a WAV file at 48000 Hz, mono or stereo, of 16- or 24-bit PCM or 32-bit float, plain or extensible, read as the effects target reads its input: samples where full scale is 1.0, into `f64`.

### Time

Everything runs at 48000 frames a second. A beat is `60 / T` seconds, so beat `b` starts at frame `⌊b × 2880000 / T⌋`. Work it out exactly in whole numbers: with `b` in thousandths of a beat and `T` in hundredths (`H`), beat `b` starts at frame `⌊b × 288000 / H⌋`. The song is `4 × B` beats long, so it has `⌊4000 × B × 288000 / H⌋` frames; frames past the end aren't rendered, and a note or a tail that runs past it is cut there. A note's end is its start plus its length, in thousandths, turned into a frame the same way.

## The sounds

Each track makes a frame of two channels, `left` and `right`, every frame.

**A kit** plays its samples. For each pitch, it holds up to two sounds: one **playing** and one **fading**. A sound has a sample, a position in it starting at 0, and a gain of `VELOCITY / 127`.

When a note starts, at its first frame and before that frame is made: for its pitch and every other pitch in its choke, that pitch's playing sound, if it has one, becomes its fading sound, with a fade of 64. It takes the place of any sound already fading there, which stops at once. Then, if the note's pitch has a sample with at least one frame, a new playing sound starts for it. Notes that start on one frame do this in the order of their lines. A note's length doesn't matter. A pitch with no sample is silent, but its notes still cut off the pitches in its choke.

Each frame, `left` and `right` start at 0. For each pitch from 0 to 127, its fading sound first, then its playing sound:

```
l = the sample's left channel at the position × gain
r = the sample's right channel at the position × gain   (a mono sample: its one channel for both)
if the sound is fading:
  l = l × (fade / 64)
  r = r × (fade / 64)
  fade = fade − 1, and the sound stops when it reaches 0
left = left + l
right = right + r
position = position + 1, and the sound stops after the sample's last frame
```

So a sound that is cut off fades to nothing in a straight line over 64 frames: 64/64 of it on the frame the note starts, then 63/64, down to 1/64.

**A synth** is the realtime target's synthesizer without its echo and volume: 16 voices, voice stealing, two detuned saws and the state-variable low-pass, panned and scaled by velocity, all as that brief says. Its frame is `left` and `right` at the end of realtime's "Each frame" steps for the voices, before the ping-pong echo. A note starts at its first frame and ends at its end frame, as realtime's notes start and end: a note's end lets go of every voice holding its key, even one that a later note on the same key restarted. At one frame the notes that end come first, then the notes that start, each in the order of their lines.

A synth reads its cutoff once every 128 frames, at frames 0, 128, 256 and so on, before the frame is made: `tune = 2 × sin(π × HERTZ / 48000)`, with `HERTZ` the cutoff's automation at that frame, or 6000 if the track has no cutoff line.

## The mix

Each frame, in this order, in `f64`:

1. Each track makes its frame: the instrument, then its effects in order. The effects are the effects target's, sample for sample, each with its own state for the whole song. They see two channels, left then right: `compress` takes the larger `|x|` of the two, and `reverb`'s input is `(0 + left + right) × 0.015`.
2. The fader: `g = 10^(volume / 20)`, or `g = 0` at −70. Then `left = left × g` and `right = right × g`. This is a multiplication even at −70, so a negative sample becomes −0.
3. Balance: `left = left × min(1, 1 − pan)`, `right = right × min(1, 1 + pan)`. This is the track's **stem** frame.
4. The sends: each return's input starts at 0, and for each track in the order of the `track` lines, `input = input + stem × level`, for each channel.
5. The returns: `space` is the effects target's `reverb 0.8 0.5 1`. `echo` is its `delay` with a feedback of 0.4 and a mix of 1, and a line three sixteenths long, worked out exactly as the frame of beat 0.75: `⌊216000000 / H⌋` frames. (Don't go through milliseconds: at 43.2 BPM, `45000 / T` ms gives 49999.99... frames in `f64`, one short.) Each runs on its input.
6. The **mix** frame starts at 0, adds each track's stem frame in the order of the `track` lines, then the `space` return's frame, then the `echo` return's.

An automation line holds its first point's value before that point, its last point's after, and runs straight between neighbours, in the setting's own units (decibels for `volume`, hertz for `cutoff`). A setting with a line ignores its plain line (`volume`, `pan`, `send`). Exactly:

- Each point's beat becomes a frame, as a note's does. Take a line's points in order of beat, and points on one beat in the order of their lines.
- At frame `n`, let `P` be the last point whose frame is at most `n`. If there is none, the value is the first point's. If `P` is the last point, the value is `P`'s. Otherwise, with `Q` the point after `P`, it is `P.value + (Q.value − P.value) × ((n − P.frame) / (Q.frame − P.frame))`, the two frame differences turned into `f64` first.
- So two points on one beat make a step: the line runs to the earlier one, and the later one counts from that beat on.
- `volume`, `pan` and the sends are worked out on every frame; `cutoff` only when the synth reads it.

Keep IEEE arithmetic exactly: no fused multiply-adds (the checker's C is built with `-ffp-contract=off`), and no flushing of tiny numbers to zero. A filter's tail runs down through the subnormal numbers, and the reference keeps them.

## The output

`MIX` and each `STEM` are 32-bit float stereo WAV files with a plain 44-byte header, as the realtime target writes, holding the frames of bars `FIRST` to `LAST`: from the frame of beat `4 × (FIRST − 1)` up to, not including, the frame of beat `4 × LAST`. The whole song is rendered from frame 0 regardless, so a sound started before `FIRST` is still heard. Turn each sum into an `f32` once, when it is written: the nearest `f32`, ties to even, as `truncate` does, and infinity if it is too large. A `TRACK` may have more than one stem. An output must not exist already. If the program fails after creating one, it removes it.

## Errors

Print one line and exit with status 1:

| When | Line |
|---|---|
| The arguments are wrong | the usage line, exit status 2 |
| `PROJECT` can't be read | `can't open the project` |
| A line is wrong, a name is unknown, a range is broken, or a limit is passed | `bad project at line N` |
| `tempo` or `bars` is missing | `bad project: no tempo` or `bad project: no bars` |
| A sample can't be read or isn't 48000 Hz | `bad sample at line N` |
| A stem's `TRACK` isn't a track | `no track NAME` |
| An output can't be written | `can't write OUTPUT` |

The usage line is `usage: engine PROJECT MIX [TRACK STEM]...`.

Check in this order, and print only the first problem:

1. The arguments: `PROJECT`, `MIX`, and up to four `TRACK STEM` pairs.
2. `PROJECT` can be opened and read.
3. Each line on its own, in order: the first line that isn't blank, a comment or one of the lines above, has a word or a number out of its range, names a track that no earlier line declared or a track of the wrong kind, repeats a track's name, a kit's pitch or a choke's pitch, or passes a limit, is `bad project at line N`. A limit is passed on the line that goes past it: the ninth `track`, the 65537th `note`.
4. `tempo`, then `bars`.
5. Against the song's length, in the order of the lines: a `note` that doesn't start before the song's end, or the `bounce` that counts if its `LAST` is past `bars`, is `bad project at line N`. So a bad line comes before a note past the end, even when the note is earlier.
6. Each `sample` line's file, in the order of the lines: `bad sample at line N` if it can't be opened or read, isn't a WAV file the effects target reads, or isn't 48000 Hz.
7. Each `TRACK`, in the order of the arguments: `no track NAME`, with `NAME` as given.
8. Each output, `MIX` and then the `STEM`s in order: `can't write OUTPUT`, with `OUTPUT` as given, if it exists, if an earlier output has the same path, or if it can't be created or written.

## Checking

```bash
python3 -I targets/check.py engine workspace/engine
```

The checker first confirms that its reference streams the effects right: [engine.py](../engine.py) runs the effects target's effects one frame at a time, and on every chain of the effects target that writes, its results must be [effects.py](../effects.py)'s, bit for bit.

Then it runs the commands in [`output.expected`](fixtures/output.expected) in a fresh copy of the fixtures, and compares what each prints and its exit status. It works out every output with the reference and compares the files byte for byte; the first difference is reported as a frame and a channel. A command that fails must leave every file as it was, and one that works must write its outputs and nothing else. It takes about 10 seconds, most of them the reference.

The projects are small, one or two bars each. `song.txt` has a bit of everything: a kit with a choke, two synths, all five effects, both returns, every kind of automation, a bounce and four stems. `steal.txt` holds more than 16 notes on one synth. `edge/edges.txt` holds the edge cases, and reads its samples from `../kit`. `plain.txt` sets nothing it doesn't have to. Each of the others fails in one way. `python3 -I targets/engine.py PROJECT MIX [TRACK STEM]...` runs the reference on any project.

## The MotL part

The engine is the first program large enough to need what v0.6 adds (DECISIONS.md):

- **A profiler.** `python3 -I tools/motl.py profile PACKAGE -- ARGS...` shows where the time goes, by MotL function and line (SPEC.md section 15.3).
- **Vectorizable loops**, if the profile says a hot loop needs them.
- **Incremental builds**, if building the package gets slow.

It renders on one thread, so the interpreter runs it too.
