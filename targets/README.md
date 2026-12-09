# Target programs

The first five are the programs the design doc names as v0.1's proof; `wav_tools`, `render` and `effects` are phase 3's audio programs, `realtime` is phase 4's, `engine` is phase 5's, and `song` is phase 6's (ROADMAP.md). Each is yours to write by hand in MotL. This folder holds what you need to know you're done: a brief, input fixtures, and a checker. There are no MotL solutions here.

| Program | What it exercises |
|---|---|
| [parser](parser/README.md) | an expression evaluator with operator precedence, written without recursion |
| [graph_search](graph_search/README.md) | breadth-first search over a maze read from a file |
| [game_loop](game_loop/README.md) | a paced simulation loop: the clock, sleeping and frame timing |
| [mp3_to_wav](mp3_to_wav/README.md) | bit-level parsing, Huffman tables, big constant tables, floats, the stack bound under load |
| [http_server](http_server/README.md) ([tutorial](http_server/TUTORIAL.md)) | sockets, error unions on every call, move-only handles, timeouts, byte parsing |
| [wav_tools](wav_tools/README.md) | regions, program arguments, the math library, choices with data, WAV files, BS.1770 loudness |
| [render](render/README.md) | choices with data, the math library, sample-accurate sequencing, parsing text, regions |
| [effects](effects/README.md) | delay lines in regions, proven indexes in inner loops, filters, parsing decimals |
| [realtime](realtime/README.md) | `realtime` functions, two threads in a `together` block, queues, an audio device, MIDI, standard input |
| [engine](engine/README.md) | a project of tracks, effects, sends and automation; the largest package yet; the profiler |
| [song](song/README.md) | the engine's projects and more: audio clips, groups, sidechains, a limiter on the main; streaming every track a frame at a time, in an order worked out without recursion |

## How to work on one

1. In the IDE, make a new program package named after the target, like `http_server`.
2. Copy the target's `fixtures` folder into the package folder, so Run finds the files. The IDE gives the package its target's lexicons in `motl.toml` (`net`, `graph`, `time`, `audio`, `math` or `parse`, or several), so names can use that domain's words. Run uses the package folder as the current directory.
3. Write it. Run and Test as you go; the error messages say what MotL wants.
4. Check it:

```bash
python3 -I targets/check.py http_server workspace/http_server
```

Or tap **Check targets** in the IDE menu. It checks every package in the workspace named after a target, with the Rust compiler, and shows the output under Jobs. From a shell, `python3 -I targets/check.py all workspace` does the same.

For the HTTP server there's also a fuzzer, [fuzz_http.py](fuzz_http.py), which sends thousands of generated requests and compares each response with a model of the brief.

The checker builds the package with the driver (checker, stack bound and all), copies the fixtures into a fresh directory, runs the program there, and compares.

The v0.1 programs read and write fixed file names in the current directory. The audio programs take their files as arguments (SPEC.md section 9.5).

`python3 -I targets/make_fixtures.py` regenerates the fixtures for every program but `mp3_to_wav` from reference implementations written in Python (for `wav_tools`, [bs1770.py](bs1770.py); for `render`, [synth.py](synth.py); for `effects`, [effects.py](effects.py); for `realtime`, [polysynth.py](polysynth.py); for `engine`, [engine.py](engine.py); for `song`, [song.py](song.py)). The MP3 fixtures are made with ffmpeg (see that README).
