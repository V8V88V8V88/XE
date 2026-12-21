# Benchmarks

XE compiles to a native program, so loops over numbers, calls between functions and
list indexing run faster than the same code in Python. Code that spends most of its time
in maps and struct fields is a different story today: there XE is still slower than
Python. This page shows both, and you can run every program yourself.

## Results

Each program was run 5 times, and the table shows the middle time. Python 3.11.18 and XE
v0.3.6 ran on Linux with an Intel Core i7-12700H.

| Program | What it does | XE | Python | Speedup |
|---|---|---:|---:|---:|
| fib | Recursive Fibonacci of 32 | 12 ms | 251 ms | 20.9x |
| counter | A function updates two top-level counters 20 million times | 265 ms | 1824 ms | 6.9x |
| collatz | Longest Collatz chain below one million | 1111 ms | 6875 ms | 6.2x |
| sieve | Counts primes below 10 million in a list of booleans | 944 ms | 1265 ms | 1.3x |
| words | Counts 5 million words in a map | 638 ms | 485 ms | 0.8x |
| particles | Moves 10,000 structs for 300 steps | 474 ms | 261 ms | 0.6x |

A speedup above 1x means XE was faster.

## Why the numbers differ

In `fib`, `collatz` and `counter`, XE knows every value is a number. It compiles them to
plain machine integers, so there's no work left at run time beyond the arithmetic.

Lists, maps and struct fields can hold any kind of value, so XE checks the type of each
item when the program reads or changes it. When the index is a number, as in `sieve`'s
`marks[j] = false`, XE goes straight to the item, which is why `sieve` is ahead. Map
lookups by text in `words` and field lookups by name in `particles` still take the
general path. Python does the same kind of work, but its dictionary and object code has
had decades of tuning. Making these two faster is the next big piece of work on the
compiler.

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
