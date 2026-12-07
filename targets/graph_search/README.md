# Graph search: shortest paths in mazes

`maze.txt` holds several mazes, separated by one blank line. In each maze, every row has the same length:

| Character | Meaning |
|---|---|
| `#` | a wall |
| `.` | open floor |
| `S` | the start (exactly one) |
| `E` | the end (exactly one) |

For each maze, in order, find a shortest path from S to E with breadth-first search, moving up, down, left and right. Print:

```
maze N: L steps
<the maze, with the path's cells marked *>

```

L counts moves. Every cell on the path except S and E is marked `*`. When there's no path, print `maze N: no path` and a blank line, without the maze.

**Which shortest path:** search from S, and from each cell look at its neighbors in the order up, right, down, left. A cell's parent is the cell it was first reached from, and the path is E's chain of parents back to S. This choice makes the output exact.

Expected output: `fixtures/output.expected`. The biggest maze is 41 × 21.

## The MotL part

The queue is a fixed array with head and tail indices, and the parents are another array, indexed by `row × width + column`. Values only, with no references: this is how graphs work in MotL, and it is the evidence the design doc's "graphs and cycles" gate asks for.
