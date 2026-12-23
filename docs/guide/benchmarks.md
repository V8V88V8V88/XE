# Benchmarks

XE compiles to a native program, so loops over numbers and calls between functions run
many times faster than the same code in Python. Code that works mostly with lists or struct
fields is about twice as fast, and code that spends most of its time in maps runs at about
the same speed. This page shows all of these, and you can run every program yourself.

## Results

Each program was run 5 times, and the table shows the middle time. Python 3.11.18 and XE
v0.3.8 ran on Linux with an Intel Core i7-12700H.

| Program | What it does | XE | Python | Speedup |
|---|---|---:|---:|---:|
| fib | Recursive Fibonacci of 32 | 12 ms | 268 ms | 22.3x |
| counter | A function updates two top-level counters 20 million times | 60 ms | 1936 ms | 32.3x |
| collatz | Longest Collatz chain below one million | 223 ms | 6356 ms | 28.5x |
| sieve | Counts primes below 10 million in a list of booleans | 575 ms | 1203 ms | 2.1x |
| words | Counts 5 million words in a map | 535 ms | 525 ms | 1.0x |
| particles | Moves 10,000 structs for 300 steps | 126 ms | 250 ms | 2.0x |

A speedup above 1x means XE was faster.

## Why the numbers differ

In `fib`, `collatz` and `counter`, XE knows every value is a number. It compiles them to
plain machine integers, so there's no work left at run time beyond the arithmetic.

Lists, maps and struct fields can hold any kind of value, so XE checks the type of an item
when the program reads it. For `sieve` and `particles` that check is most of the work: the
compiler already knows where `marks[j]` and `p.x` are stored and goes straight there. A list
that holds only numbers stores them as plain numbers since v0.3.8, which saves memory and
makes loops over such lists faster.

Map lookups by text, as in `words`, take the most work. Python does the same kind of work,
and its dictionary code has had decades of tuning.

## Run them yourself

The programs live in [`benchmarks/`](https://github.com/V8V88V8V88/XE/tree/main/benchmarks).
Each one comes in two versions, `name.xe` and `name.py`, which do the same thing. The
script builds each XE program, checks that both versions print the same result, then
times them:

```sh
./scripts/bench.sh
```

It uses `xe` and `python3` from your `PATH`. To change that, or the number of runs, set
these variables:

```sh
XE=./target/release/xe PYTHON=python3.12 RUNS=11 ./scripts/bench.sh
```

The times include starting the program, and for Python, starting the interpreter. XE's
build time isn't counted, since a built program can run many times. Run it with your
laptop plugged in: on battery, power saving can make every number twice as slow.
