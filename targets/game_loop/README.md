# Game loop: Conway's life, paced

`start.txt` is a 40 × 20 grid: `#` is a live cell and `.` a dead one. The grid wraps around at its edges, like a torus.

Run 60 generations of Conway's life:
- a live cell with 2 or 3 live neighbors stays alive
- a dead cell with exactly 3 comes alive
- every other cell is dead in the next generation

Count all 8 neighbors, wrapping at the edges.

Print the grid and its population at generations 0, 20, 40 and 60:

```
<20 rows of 40 characters>
generation G: P alive

```

**Pacing:** advance at 30 generations a second. Use `clock_monotonic_nanoseconds` to know when each generation is due, and `sleep_milliseconds` to wait for it. The whole run must take at least 2 seconds, and the checker measures that. Pace against the clock, not with a fixed sleep per frame, so the loop doesn't drift.

Expected output: `fixtures/output.expected`.

## The MotL part

Two `[20][40]bool` grids, swapped by copying (they're values). Handle the frame timing with `u64` nanosecond arithmetic and checked subtraction.
