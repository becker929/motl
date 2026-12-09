# Song

Render a song of tracks, audio clips, groups and effects to a stereo mix and stems, with no Live in the loop. This is phase 6's program (ROADMAP.md): it is the [engine](../engine/README.md) with what zpkt's steps still asked Live for (DECISIONS.md, v0.7): audio clips, groups, sidechains, a chain on the main with a limiter, each kit pad's tune, volume and pan, automation of any effect's numbers, and larger limits.

```
song PROJECT MIX [NAME STEM]...
```

`song` reads the text file `PROJECT` and writes the mix to `MIX`. Each `NAME STEM` pair, as many as you like, also writes the signal of `NAME` to `STEM`: a track's, a group's, or a return's (`space` or `echo`). It prints how many frames each file has:

```
wrote 153600 frames
```

**Every engine project is a song project, and renders to the same bytes**: the same line printed, the same exit status, the same files, error messages included. This brief is the engine's brief with what is added and changed, so read [that one](../engine/README.md) first. What it says holds here unless this brief says otherwise. Its only changes to what an engine project does are the larger limits below and the usage line, which names `song`.

Every output must match the reference's byte for byte. Compute in `f64`, in the order written, left to right, as the engine brief says.

## The project

```
# One bar at 128 BPM: a kick and a bass in a group, the bass ducking
# under the kick, a clip, and a limiter on the main.
tempo 128
bars 1
track drums group
track kick kit
track bass synth
track vox audio
route kick drums
route bass drums
sample kick 36 kit/kick.wav
pad kick 36 tune -2
note kick 0 0.25 36 127
note kick 1 0.25 36 127
note bass 0 2 33 110
effect bass compress -30 8 0.5 120 0 key kick
clip vox 0.5 audio/chop.wav -6
effect kick eq peak 300 -6 1.2
automate kick effect 1 1 0 200
automate kick effect 1 1 4 500
effect main limit -1 60
```

These lines are new or changed. Every other line is the engine's, with its ranges.

| Line | Means | Ranges |
|---|---|---|
| `bars B` | the song's length | 1 to 512 |
| `bounce FIRST LAST` | which bars the outputs hold | `1 ≤ FIRST ≤ LAST ≤ B`, so up to 512 |
| `track NAME KIND` | a track; `KIND` is `kit`, `synth`, `audio` or `group` | up to 64 tracks, groups included; `NAME` as in the engine |
| `clip NAME BEAT FILE GAIN` | an audio track plays `FILE` whole from `BEAT`, at `GAIN` dB | `BEAT` from 0, before the song's end; `GAIN` −70 to 24, and −70 is silence; up to 65536 clips in all |
| `route NAME GROUP` | `NAME`'s stem goes into the group `GROUP` and not into the main | `GROUP` is a group; a track is routed at most once, and not to itself; see [Needs](#needs) |
| `pad NAME PITCH WHAT VALUE` | a kit pad's setting | `PITCH` 0 to 127, with a `sample` line before this one; `WHAT` is `tune` (semitones, −48 to 48), `volume` (dB, −70 to 6, and −70 is silence) or `pan` (−1 to 1) |
| `effect NAME compress T R A L M key SOURCE` | a compressor whose detector hears `SOURCE` | `SOURCE` is a track or a group declared before this line; see [Needs](#needs) |
| `effect NAME limit CEILING RELEASE` | a lookahead peak limiter | `CEILING` −30 to 0 dB; `RELEASE` 1 to 5000 ms |
| `effect main KIND ...` | the next effect in the main's chain | any effect a track takes; up to 8 |
| `automate NAME effect INDEX NUMBER BEAT VALUE` | a point of an automation line for one of an effect's numbers | `INDEX` is the effect's place in `NAME`'s chain, from 1, and an earlier line made that effect; `NUMBER` is the number's place among the effect's numbers, from 1; `BEAT` as for the engine's `automate`; `VALUE` in that number's range; these points count toward the engine's 65536 |

**Which tracks take which lines.** A kit takes `sample`, `choke`, `pad` and `note`; a synth `note` and `automate NAME cutoff`; an audio track `clip`. A group has nothing of its own. Every track, of any kind, takes `effect`, `volume`, `pan`, `send`, `route` and `automate` of `volume`, `pan`, `space`, `echo` and `effect`. As in the engine, a later `volume`, `pan`, `send` to a return, or `pad` setting of one pitch takes the place of an earlier one.

**The main.** A line's `NAME` is a track declared by an earlier line. If no track of that name has been declared, `main` is the main, which takes `effect main ...` and `automate main effect ...` and no other line. The engine lets a track be called `main`, and so does `song`: from that track's line on, `main` names the track, and the main takes no more lines.

**An effect's numbers**, in order, are the numbers on its line. An eq's type isn't one.

| Effect | Its numbers |
|---|---|
| `eq` | 1 frequency, 2 gain, 3 q |
| `compress` | 1 threshold, 2 ratio, 3 attack, 4 release, 5 makeup (`key SOURCE` isn't one) |
| `saturate` | 1 drive, 2 mix |
| `delay` | 1 time, 2 feedback, 3 mix |
| `reverb` | 1 size, 2 damping, 3 mix |
| `limit` | 1 ceiling, 2 release |

**Numbers.** `INDEX` and `NUMBER` are whole numbers, one to three digits. A clip's `BEAT` is a beat, as a note's. `GAIN`, a pad's `VALUE`, `CEILING` and `RELEASE` are the effects target's numbers, as a volume is.

**Files.** A clip's file is read as a `sample` line's is: at `PROJECT`'s path up to and including its last `/`, followed by `FILE`; a WAV file at 48000 Hz, mono or stereo, of 16- or 24-bit PCM or 32-bit float, plain or extensible, read into `f64` where full scale is 1.0.

### Needs

Each frame, a track **needs** the frames of some others before it can be worked out: a group needs the tracks routed to it, and a track whose chain has a `compress ... key SOURCE` needs `SOURCE`. A track also needs whatever those need. Nothing may need itself:

- A `route NAME GROUP` line is bad if `NAME` is `GROUP`, or if `NAME` already needs `GROUP` (say `NAME` is a group that holds `GROUP`, or is keyed by it).
- A `key SOURCE` on `NAME`'s chain is bad if `SOURCE` is `NAME`, or if `SOURCE` already needs `NAME` (say `SOURCE` is the group `NAME` is routed to).
- The main can't be a `SOURCE`, and a key on the main's chain can name any track: nothing needs the main.

Each line is checked against the lines before it, so the line that would close the circle is the bad one.

## The sounds

**A kit's pads.** A pitch's pad has a gain `v = 10^(volume / 20)`, or 0 at −70, or 1 with no `volume` line; a balance `pl = min(1, 1 − pan)` and `pr = min(1, 1 + pan)`, or 1 and 1 with no `pan` line; and with a `tune` line other than 0, a rate `ratio = 2^(tune / 12)`, worked out as `power(2, tune / 12)`. A sound's gain is `(VELOCITY / 127) × v`. Everything else is the engine's kit: the playing and the fading sound, the choke, the fade and the order. The frame's steps for each sound become:

```
if the pad is not tuned:
  l = the sample's left channel at the position × gain
  r = the sample's right channel at the position × gain
if it is tuned, for the sound's frame k (k from 0, as f64):
  place = k × ratio
  i = ⌊place⌋, f = place − i
  l = (a + (b − a) × f) × gain, with a the left channel at i and b at i + 1, or 0 if i + 1 is past the last frame
  r = the same, from the right channel
l = l × pl
r = r × pr
then the fade, as in the engine, and left = left + l, right = right + r
```

An untuned sound stops after its last frame, as in the engine. A tuned one stops after its frame `k` if `(k + 1) × ratio` is at least the sample's length in frames. Either may stop sooner, when its fade ends. A pad with no settings, or with a tune of 0, a volume of 0 and a pan of 0, plays exactly as the engine's: `(VELOCITY / 127) × 1` and `x × 1` change nothing.

**An audio track** plays its clips. A clip starts at the frame of its beat, `first`, and plays its file's frames in order, one a frame, to the file's end or the render's (which may run past the song's end; see [The output](#the-output)). Its gain is `g = 10^(GAIN / 20)`, or 0 at −70. Each frame `n`, `left` and `right` start at 0, and for each clip playing at `n`, in the order of the `clip` lines:

```
left = left + file_left[n − first] × g
right = right + file_right[n − first] × g   (a mono file: its one channel for both)
```

**A group** has no instrument. Each frame its `left` and `right` start at 0, and for each track routed to it, in the order of the `track` lines (not the `route` lines), `left = left + the track's stem left`, `right = right + the track's stem right`.

## The mix

Each frame, in `f64`:

1. Each track is worked out after every track it needs, so first in an order where each comes after what it needs. Any such order gives the same numbers, since a track's frame depends only on its own state and on the frames it needs. For each track:
   1. Its instrument makes the frame: the kit, the synth, the clips, or for a group the sum above.
   2. Its effects, in order, each with its own state for the whole song, as in the engine. A keyed `compress` is the engine's compressor, except that its `peak` is the larger `|x|` of the two channels of `SOURCE`'s **key frame** at this frame, in place of its own input. Its gain still multiplies its own input.
   3. The fader: `left = left × g`, `right = right × g`, with `g` as in the engine. This is the track's key frame: what a compressor keyed by it hears, after the track's own chain and fader and before its balance.
   4. Balance, as in the engine. This is the track's **stem** frame.
2. The sends: each return's input starts at 0, and for each track, groups and routed tracks included, in the order of the `track` lines, `input = input + stem × level`, for each channel.
3. The returns, as in the engine.
4. The **main**: its frame starts at 0, adds the stem frame of each track routed to no group, in the order of the `track` lines, then the `space` return's frame, then the `echo` return's. Then the main's effects run on it, in order. That is the **mix** frame.

Without groups, keys or effects on the main, these are the engine's steps.

### Automating an effect

An effect's number with an automation line takes its value from the line, as the engine's settings do (its first point's value before that point, its last point's after, straight between neighbours, points ordered by beat and then by line), and the number on the effect's own line is ignored. It is read once every 128 frames, as a synth's cutoff is: at frames 0, 128, 256 and so on, before the frame is made. Then the effect works out again what it keeps from its numbers, from every number it has, as the effects target does when it starts, with `R = 48000`:

| Effect | Worked out again | Carries on |
|---|---|---|
| `eq` | `b0`, `b1`, `b2`, `a1`, `a2`, from the cookbook's formulas, divided by `a0` | its last two inputs and outputs per channel |
| `compress` | `up = e^(−1 / (ATTACK × R / 1000))`, `down` the same from `RELEASE`, the slope `1 − 1 / RATIO`, the threshold and the makeup | its reduction `g` |
| `saturate` | `d = 10^(DRIVE / 20)`, `tanh(d)`, the mix | |
| `delay` | `size = ⌊TIME × R / 1000⌋`, the feedback, the mix | its lines and its place |
| `reverb` | `feedback = SIZE × 0.28 + 0.7`, `damp = DAMPING × 0.4`, the mix | its combs, allpasses and stores |
| `limit` | `c` and `r` below | its line, targets and gain |

A delay whose time isn't automated keeps a line of `size` frames a channel, as the effects target's. A delay whose **time** is automated keeps a line of 96000 frames a channel (2000 ms, the longest time), and a place `at` from 0. Each frame, for each channel:

```
late = line[(at − size) modulo 96000]
line[at] = x + FEEDBACK × late
x becomes (1 − MIX) × x + MIX × late
```

then `at = (at + 1) modulo 96000`. With `size` fixed, that is the effects target's delay, frame for frame: `late` is what was written `size` frames ago, or 0.

### The limiter

`limit CEILING RELEASE` holds the signal under `CEILING` by looking 48 frames (1 ms) ahead. It keeps `c = 10^(CEILING / 20)` and `r = e^(−1 / (RELEASE × 48000 / 1000))`; a line of 48 frames a channel, all 0, and a place `at` from 0; the last 49 targets, all 1; and a gain, 1. Each frame:

```
peak = the larger |x| of the two channels
target = c / peak if peak > c, otherwise 1
the oldest of the 49 targets gives way to target
want = the smallest of the 49 targets
gain = min(want, r × gain + (1 − r) × want)
for each channel:
  y = line[at] × gain
  line[at] = x
  x becomes y
at = (at + 1) modulo 48
```

So it lets out each frame 48 frames late, times a gain that is no more than that frame's own target: no sample is above the ceiling but by the rounding of the last multiplication. The gain falls at once, 48 frames before a peak comes out, and comes back up toward 1 with the release's time constant once the peak has gone.

On a track or a group, nothing makes up for its delay: a limited track's key frame, stem, sends and part of the main are 48 frames late against the others'. On the main, `MIX` is moved 48 frames earlier for each limiter, so that it lines up with the stems (see [The output](#the-output)).

## The output

As in the engine: 32-bit float stereo WAV files with a plain 44-byte header, holding bars `FIRST` to `LAST`. A **stem** is what `NAME` names:

- a track or a group: its stem frames, after its fader and balance, wherever it is routed;
- `space` or `echo`: the return's frames, what it adds to the main.

The main's own frames are `MIX`, moved to make up for its limiters. Let `L` be 48 times the number of `limit` effects in the main's chain, so 0 to 384, and let the window be frames `start` up to, not including, `end`: from beat `4 × (FIRST − 1)` to beat `4 × LAST`. Then `MIX` holds the mix frames `start + L` up to `end + L`, and its frame `f` is the main chain's output at frame `f + L`. Stems still hold `start` to `end`, and the line printed still counts `end − start` frames.

So the render runs `L` frames past the window's end. Tracks, groups and returns make those frames as they make any other: when `LAST` is before the song's last bar they are the next bar's, notes and clips starting in it; past the song's last bar, sounds and tails ring on and nothing new starts. A limiter looks ahead into them, so a peak just after the window pulls the gain down in its last frames.

Only `limit` on the main is made up for: not a limiter on a track or a group, and not any other effect anywhere. An engine project has no main chain, so its `L` is 0.

A `NAME` may be given more than once.

## Errors

Print one line and exit with status 1:

| When | Line |
|---|---|
| The arguments are wrong | the usage line, exit status 2 |
| `PROJECT` can't be read | `can't open the project` |
| A line is wrong, a name is unknown, a range is broken, or a limit is passed | `bad project at line N` |
| `tempo` or `bars` is missing | `bad project: no tempo` or `bad project: no bars` |
| A sample can't be read or isn't 48000 Hz | `bad sample at line N` |
| A clip's file can't be read or isn't 48000 Hz | `bad clip at line N` |
| A stem's `NAME` is neither a track nor `space` or `echo` | `no track NAME` |
| An output can't be written | `can't write OUTPUT` |

The usage line is `usage: song PROJECT MIX [NAME STEM]...`.

Check in this order, and print only the first problem:

1. The arguments: `PROJECT`, `MIX`, and any number of `NAME STEM` pairs.
2. `PROJECT` can be opened and read.
3. Each line on its own, in order, as in the engine. A line is also bad if it gives a track a line its kind doesn't take, routes to a track that isn't a group, routes a track a second time, makes a track need itself, names an effect its track's chain doesn't have yet or a number that effect doesn't have, sets a pad of a pitch with no earlier `sample` line, gives the main a line other than `effect` or `automate main effect`, or passes a limit: the 65th `track`, the 9th effect on one chain, the 65537th `note`, `clip` or automation point.
4. `tempo`, then `bars`.
5. Against the song's length, in the order of the lines: a `note` or a `clip` that doesn't start before the song's end, or the `bounce` that counts if its `LAST` is past `bars`, is `bad project at line N`.
6. Each `sample` and `clip` line's file, in the order of the lines: `bad sample at line N` or `bad clip at line N` if it can't be opened or read, isn't a WAV file the effects target reads, or isn't 48000 Hz.
7. Each `NAME`, in the order of the arguments: `no track NAME`, with `NAME` as given.
8. Each output, `MIX` and then the `STEM`s in order, as in the engine.

## Checking

```bash
python3 -I targets/check.py song workspace/song
```

The checker first checks its reference. [song.py](../song.py) runs the effects one frame at a time, and on every chain of the effects target that writes, its results must be [effects.py](../effects.py)'s, bit for bit, both as they are and worked out again every 128 frames from their own numbers, a delay keeping 96000 frames, as an automated effect is. Then song.py must render every command of the engine's checker as [engine.py](../engine.py) does, but for the three it changes on purpose: the usage line, nine tracks (`bad_tracks.txt` renders), and five stems.

Then it runs the commands in [`output.expected`](fixtures/output.expected) in a fresh copy of the fixtures, and every command of the engine's checker in a fresh copy of the engine's, and compares what each prints, its exit status and every byte it writes, with the reference's (for the engine's commands, engine.py's). A command that fails must leave every file as it was, and one that works must write its outputs and nothing else. It takes about 40 seconds, most of them the reference.

The projects are short, one to three bars each:

- `song.txt` has a bit of everything: groups two deep, tuned and panned hats with a choke, a bass and a group keyed by the kick, the kick's scooping EQ automated, a collage of clips, both returns, and a limiter on the main with its ceiling automated. Its stems are a track, two groups, a keyed track, an audio track and both returns.
- `collage.txt` holds clips that overlap, start on one beat, run past the end, are empty, silent or loud, in each kind of file.
- `groups.txt` nests groups three deep, with tracks declared before and after their groups, and an empty group.
- `sidechain.txt` keys a bass declared before its kick, a group, a track by a panned group (the key is before the balance), a track by a silent one, and the main.
- `limit.txt` limits a track, a kit with its release automated, and the main with its ceiling automated.
- `lineup.txt` has two limiters on the main, so `MIX` is moved 96 frames and its hits line up with the unlimited `hits` stem. It bounces bar 2 of 3, so the hit that starts bar 3 comes in those 96 frames and pulls the main's gain down before the window ends. Its synth has a limiter of its own, not made up for.
- `pads.txt` tunes pads up and down, by fractions, by four octaves, with chokes, volumes and pans.
- `automation.txt` automates every number of every effect, a delay's time from 1 ms to 2000 among them, and bounces its second bar.
- `edge/edges.txt` holds the edge cases, and reads its files from `../kit` and `../audio`: `main` as the main and then as a track, an empty group, keys on silence.
- `wide.txt` has 64 tracks: groups 63 deep, the outermost declared first.
- `long.txt` is 512 bars, and fails at a missing clip before anything is rendered.

Each of the others fails in one way. Two projects too big to keep in git, `too_many_clips.txt` and `too_many_points.txt`, are written into the work folder at check time. `python3 -I targets/song.py PROJECT MIX [NAME STEM]...` runs the reference on any project.

## The MotL part

The song streams. 512 bars at 40 BPM is 147 million frames, so a track's whole signal doesn't fit in memory: work each frame (or each block of frames) through every track, in the order of the needs, keeping only each track's state and its current key and stem frames. MotL has no recursion (SPEC.md section 10), so the order is a loop, worked out once: take the first track whose needs are all in the order, again and again. Whether a line makes a track need itself is a loop too, over the needs found so far.

A clip's file can be named by many lines. Read each file once.
