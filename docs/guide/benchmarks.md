# Benchmarks

XE compiles to a native program, so loops over numbers, calls between functions and
list indexing run faster than the same code in Python. Code that works mostly with struct
fields runs at about the same speed, and code that spends most of its time in maps is
still slower. This page shows all of these, and you can run every program yourself.

## Results

Each program was run 5 times, and the table shows the middle time. Python 3.11.18 and XE
v0.3.7 ran on Linux with an Intel Core i7-12700H.

| Program | What it does | XE | Python | Speedup |
|---|---|---:|---:|---:|
| fib | Recursive Fibonacci of 32 | 11 ms | 246 ms | 22.4x |
| counter | A function updates two top-level counters 20 million times | 256 ms | 2013 ms | 7.9x |
| collatz | Longest Collatz chain below one million | 994 ms | 6275 ms | 6.3x |
| sieve | Counts primes below 10 million in a list of booleans | 733 ms | 1209 ms | 1.6x |
| words | Counts 5 million words in a map | 655 ms | 485 ms | 0.7x |
| particles | Moves 10,000 structs for 300 steps | 234 ms | 254 ms | 1.1x |

A speedup above 1x means XE was faster.

## Why the numbers differ

In `fib`, `collatz` and `counter`, XE knows every value is a number. It compiles them to
plain machine integers, so there's no work left at run time beyond the arithmetic.

Lists, maps and struct fields can hold any kind of value, so XE checks the type of each
item when the program reads or changes it. When the index is a number, as in `sieve`'s
`marks[j] = false`, XE goes straight to the item, which is why `sieve` is ahead. Struct
fields work the same way since v0.3.7: the compiler knows where `p.x` is stored, so
`particles` no longer looks fields up by name and takes half the time it did in v0.3.6.
Map lookups by text in `words` still take the general path. Python does the same kind of
work, but its dictionary code has had decades of tuning.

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
