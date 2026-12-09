# Engine

Render a song of tracks, effects, sends and automation to a stereo mix and stems. This is the first program that can take a song away from Live (ROADMAP.md, phase 5). A zpkt adapter turns an agent's song spec into a project file and runs this program where it would ask Live for a bounce.

```
engine PROJECT MIX [TRACK STEM]...
```

`engine` reads the text file `PROJECT` and writes the mix to `MIX`. Each `TRACK STEM` pair, up to four, also writes that track's own signal to `STEM`. It prints how many frames each file has:

```
wrote 744000 frames
```

## The project

A project is lines of words separated by one or more spaces. Lines end with a newline; the last one may not. A blank line, or one whose first word starts with `#`, is skipped.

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
| `track NAME KIND` | a track; `KIND` is `kit` or `synth` | up to 8 tracks; `NAME` is 1 to 40 bytes of `a`–`z`, `0`–`9`, `_` and `-`, not `space` or `echo` |
| `sample NAME PITCH FILE` | the sound a kit plays for `PITCH` | `PITCH` 0 to 127; `FILE` is a path relative to the project's folder |
| `choke NAME PITCH PITCH...` | pitches that cut each other off | 2 to 8 pitches; a pitch is in at most one choke |
| `note NAME BEAT LENGTH PITCH VELOCITY` | a note | `BEAT` from 0, before the song's end; `LENGTH` above 0; `PITCH` 0 to 127; `VELOCITY` 1 to 127; up to 65536 notes |
| `effect NAME KIND ...` | the next effect in the track's chain | the effects target's chain lines: `eq`, `compress`, `saturate`, `delay`, `reverb`, with their ranges; up to 8 a track |
| `volume NAME DECIBELS` | the track's fader | −70 to 6; −70 is silence; default 0 |
| `pan NAME PAN` | balance | −1 to 1; default 0 |
| `send NAME RETURN LEVEL` | how much goes to a return | `RETURN` is `space` or `echo`; `LEVEL` 0 to 1; default 0 |
| `automate NAME WHAT BEAT VALUE` | a point of an automation line | `WHAT` is `volume`, `pan`, `space`, `echo` or (synth tracks) `cutoff`; `VALUE` in that setting's range, `cutoff` 20 to 6000 Hz |

Kits only take `sample` and `choke`; synth tracks only `cutoff`. A beat or a length is a decimal with up to three decimals, so it can say a sixteenth (0.25) and a sixteenth triplet (0.167 is close enough). A decimal is digits, then optionally `.` and one to three more digits; a minus sign comes first where the range allows one.

### Time

Everything runs at 48000 frames a second. A beat is `60 / T` seconds, so beat `b` starts at frame `⌊b × 2880000 / T⌋`, worked out exactly in whole numbers from the thousandths of `b` and the hundredths of `T`. The song is `4 × B` beats long; frames past the end aren't rendered, and a note or a tail that runs past it is cut there. A note's end is its start plus its length, turned into a frame the same way.

## The sounds

**A kit** plays its samples. A note starts its pitch's sample at the note's first frame, gain `VELOCITY / 127`; its length doesn't matter. A mono sample plays the same on both channels. A pitch with no sample is silent. When a note starts, the sound already playing for its pitch and for every pitch in its choke fades to nothing over 64 frames, in a straight line from where it is. A sample file is a WAV file at 48000 Hz, mono or stereo, of 16- or 24-bit PCM or 32-bit float, as the effects target reads its input.

**A synth** is the realtime target's synthesizer without its echo and volume: 16 voices, voice stealing, two detuned saws and the state-variable low-pass, panned and scaled by velocity as there. A note on starts at the note's first frame, a note off at its end. Its cutoff starts at 6000 Hz unless an automation line says otherwise, and the synth reads it once every 128 frames, at frames 0, 128, 256 and so on.

## The mix

Each frame, in this order, in `f64`:

1. Each track makes its frame: the instrument, then its effects in order. The effects are the effects target's, sample for sample, each with its own state for the whole song.
2. The fader: the track's frame times `10^(volume / 20)`, or 0 at −70.
3. Balance: the left channel times `min(1, 1 − pan)`, the right times `min(1, 1 + pan)`. This is the track's **stem** frame.
4. The sends: each return gets the stem frame times the send's level, summed over the tracks.
5. The returns: `space` is the effects target's `reverb 0.8 0.5 1`; `echo` is its `delay` with a time of three sixteenths, `45000 / T` ms, and `0.4 1`. Each runs on what it got.
6. The **mix** frame is the sum of the stem frames and the two returns' frames.

An automation line holds its first point's value before that point, its last point's after, and runs straight between neighbours, in the setting's own units (decibels for `volume`). A setting with a line ignores its plain line (`volume`, `pan`, `send`). Two points on one beat: the later line wins from that beat on.

## The output

`MIX` and each `STEM` are 32-bit float stereo WAV files with a plain 44-byte header, as the realtime target writes, holding the frames of bars `FIRST` to `LAST`. The whole song is rendered from frame 0 regardless, so a sound started before `FIRST` is still heard. Turn each sum into an `f32` once, when it is written. An output must not exist already. If the program fails after creating one, it removes it.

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

## Checking

`python3 -I targets/check.py engine PACKAGE` builds the package and runs it on the projects in `fixtures/`. Every output must be byte for byte what [engine.py](../engine.py), the Python reference, writes. The reference streams the effects target's effects sample by sample, and the checker also confirms that its streaming effects match [effects.py](../effects.py)'s.

## The MotL part

The engine is the first program large enough to need what v0.6 adds (DECISIONS.md):

- **A profiler.** `python3 -I tools/motl.py profile PACKAGE -- ARGS...` shows where the time goes, by MotL function and line (SPEC.md section 15.3).
- **Vectorizable loops**, if the profile says a hot loop needs them.
- **Incremental builds**, if building the package gets slow.

It renders on one thread, so the interpreter runs it too.
