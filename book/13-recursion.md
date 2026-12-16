# 13. Recursion and the stack

Each call takes some stack, the memory where a function keeps its local values. A program that runs out of stack crashes, often with no clue why. MotL knows how much stack a program can need, before it runs. This chapter shows how, and what that asks of recursion.

## A function that calls itself

```motl
function factorial takes view count: u64
  returns u64
 if equal(count, 0) then
  return 1;
 end if
 return multiply(count,
   factorial(
   count: subtract(count, 1)));
end function

function main
 print_u64(value: factorial(count: 10));
end function
```

```output
error: recursion at 7:4: `factorial` calls itself, but doesn't say how deep it may go.
  help: Add `recurses` and a limit to its header, after `takes`, `returns` and `fails`: `recurses 200`. A call deeper than the limit stops the program, so its stack use is still known.
```

Python allows this, up to about a thousand calls deep. Past that it raises `RecursionError`. MotL asks for the limit in the code.

## recurses: how deep it may go

```motl
function factorial takes view count: u64
  returns u64 recurses 20
 if equal(count, 0) then
  return 1;
 end if
 let product: u64 =
   factorial(count: subtract(count, 1));
 return multiply(count, product);
end function

function main
 print_u64(value: factorial(count: 10));
 print(text: "\n");
end function
```

```output
3628800
```

`recurses 20` lets 20 calls be active at once, one inside the next. The 21st stops the program:

```motl
function factorial takes view count: u64
  returns u64 recurses 20
 if equal(count, 0) then
  return 1;
 end if
 let product: u64 =
   factorial(count: subtract(count, 1));
 return multiply(count, product);
end function

function main
 print_u64(value: factorial(count: 30));
 print(text: "\n");
end function
```

```output
trap: depth
```

Why 20? 21 factorial is too big for a `u64`, so deeper calls could only overflow. The number should say what bounds the recursion. Here it's the type. In a parser, it's how deeply the input may nest.

The clause must be true, too. A function that says `recurses` but never calls back to itself is an error, `recursion.unneeded`.

## Cycles of functions

Recursion can go through other functions. Here each calls the other:

```motl
function is_even takes view count: u64
  returns bool recurses 100
 if equal(count, 0) then
  return true;
 end if
 return is_odd(
   count: subtract(count, 1));
end function

function is_odd takes view count: u64
  returns bool recurses 100
 if equal(count, 0) then
  return false;
 end if
 return is_even(
   count: subtract(count, 1));
end function

function main
 print_bool(value: is_even(count: 10));
 print(text: "\n");
end function
```

```output
true
```

The two form a cycle, and each says `recurses`. The depth counts calls of the cycle, whichever function they're to.

A cycle of many functions may name its limit once, as a constant: `recurses most_depth`. The compiler written in MotL does this. Its cycles over a program's nesting take their limit from MotL's 200 levels.

## The stack budget

Each package says in `motl.toml` how much stack it may use: `stack_budget = 262144`. Building to C, MotL adds up the stack of every path of calls. A cycle counts as its depth times its largest function. The deepest path must fit the budget, or the build fails.

The message names the path. The numbers depend on the C compiler, so this one is only an example:

```text
error: stack_budget at shapes: The deepest call path needs 17248 bytes of stack, over the budget of 4096: `m_main` → `m_factorial ×20` → ...
  help: Raise `stack_budget` in `motl.toml`, or make the big local arrays on that path smaller.
```

So a MotL program can't run out of stack. Each thread of a `together` is checked the same way. This is one reason recursion needs a limit: without one, no budget could cover it.

A budget should also be close to the need. A loose budget hides growth until it's too late. MotL holds its own code to this. `make check` fails any budget of the compiler in MotL over four times its need. The checker of the target programs does too.

## What you've seen

- A function that calls itself, directly or through others, says `recurses` and a limit.
- A call past the limit stops the program with `trap: depth`.
- The limit should name what bounds the recursion.
- `stack_budget` in `motl.toml` is checked against every path of calls, before the program runs.
