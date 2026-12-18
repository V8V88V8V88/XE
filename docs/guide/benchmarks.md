# Benchmarks

XE compiles to a native program, so loops over numbers and calls between functions run
much faster than the same code in Python. Code that spends most of its time in lists,
maps and structs is a different story today: there XE is still slower than Python. This
page shows both, and you can run every program yourself.

## Results

Each program was run 7 times, and the table shows the middle time. Python 3.11.18 and XE
v0.3.6 ran on Linux with an Intel Core i7-12700H.

| Program | What it does | XE | Python | Speedup |
|---|---|---:|---:|---:|
| fib | Recursive Fibonacci of 32 | 14 ms | 271 ms | 19.4x |
| counter | A function updates two top-level counters 20 million times | 240 ms | 2013 ms | 8.4x |
| collatz | Longest Collatz chain below one million | 1178 ms | 7343 ms | 6.2x |
| words | Counts 5 million words in a map | 895 ms | 537 ms | 0.6x |
| sieve | Counts primes below 10 million in a list of booleans | 1983 ms | 1307 ms | 0.7x |
| particles | Moves 10,000 structs for 300 steps | 505 ms | 273 ms | 0.5x |

A speedup above 1x means XE was faster.

## Why the numbers differ

In `fib`, `collatz` and `counter`, XE knows every value is a number. It compiles them to
plain machine integers, so there's no work left at run time beyond the arithmetic.

Lists, maps and struct fields can hold any kind of value, so XE checks the type of each
item when the program reads or changes it. In `sieve`, every `marks[j] = false` goes
through that check. Python does the same kind of work, but its list and dictionary code
has had decades of tuning. Making these programs faster is the next big piece of work on
the compiler.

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
build time isn't counted, since a built program can run many times.
