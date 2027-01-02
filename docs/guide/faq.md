# FAQ

## What is XE?

XE is a programming language with Python-like, indentation-based syntax that compiles to native executables. The compiler translates XE into Rust and builds it with `rustc`, so a program runs as a standalone binary, with no interpreter or virtual machine.

## Why compile to Rust?

`rustc` and LLVM give XE a mature optimizer and native code for every platform Rust supports, without writing a code generator for each one. XE's own compiler parses the program, resolves names across modules and infers types. Where it can infer a type, a value compiles to a plain Rust integer, float, boolean or string. Values whose type can change are stored dynamically and checked while the program runs. See [Types and performance](/reference/language#types-and-performance).

## How fast is XE?

Code whose types XE can infer, such as arithmetic in functions, becomes plain Rust: a recursive `fib(32)` runs about 18 times faster than in CPython. Lists, maps and structs hold dynamic values, so the gain there is smaller: code that mostly works with struct fields is about twice as fast as in Python, and map-heavy code is only a little faster. The [benchmarks](./benchmarks) page has the numbers.

## Do I need Rust installed?

Yes, to build programs. `xe run` and `xe compile -o` call `rustc`, and XE offers to install it with rustup the first time. The programs XE builds do not need Rust or XE to run.

## Is XE memory safe?

XE has no pointers and no manual memory management, and the code it generates is safe Rust. The only exception is one call to the Windows system random number generator. An index out of range, an integer overflow or a division by zero stops the program with an error that names the line, instead of corrupting memory or giving a wrong answer. Functions you write yourself with [`c fun`, or with `unsafe` in a `rust fun`](./rust-and-c#c-functions), are outside this protection. An integer overflow inside a `rust fun` does not stop the program either: the number wraps around, as in any optimized Rust program.

## Can I use libraries from other languages?

Libraries from crates.io, yes: list them in `xe.toml` and call them from a [`rust fun`](./rust-and-c). Functions of C libraries that take numbers and text work with `c fun`.

## How does the module system work?

Each `.xe` file is a module. `import geometry` makes its functions and variables available as `geometry.name`, and `from geometry import area` imports single names. The compiler links every module into one binary and gives each module its own names, so two modules can use the same name without a clash. See [Modules and imports](/reference/language#modules-and-imports).

## Is XE ready for production?

Not yet. XE is pre-alpha: the language can change between releases, and XE has no packages of its own yet. It works well today for scripts, small command-line tools and puzzle solutions such as Advent of Code. See [Project Status](/reference/status).
