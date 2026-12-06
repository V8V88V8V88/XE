# TODO

Gaps found while solving Advent of Code 2026 in XE (v0.3.0). The goal is simple, readable syntax with the power of a modern language like Rust or Go.

## Numbers

- [x] Add a real 64-bit integer type. All numbers are `f64` now, so numbers above 2^53 lose precision without any error. `print(2 ** 53 + 1)` prints `9007199254740992` instead of `9007199254740993`. Rust has `i64`/`u64`, and Go has `int64`.
  - It is also slow: `%` and `//` on `f64` make `total += i % 7` 25 times slower than Rust (0.50 s vs 0.02 s for 30 million loops), while `total += i * 2` runs as fast as Rust.
- [x] Make `==` and map keys agree for floats (integers now agree: `m[3]` and `m[3.0]` are one key). `0.1 + 0.2 == 0.3` is `true`, but `has_key({0.3: 1}, 0.1 + 0.2)` is `false`, and a map can hold both as separate keys.
- [x] Stop `==` from calling different large floats equal (integers now compare exactly). `1000000000000000.0 == 1000000000000000.1` is `true`; Rust, Go and Python say `false`.
- [x] Number literals: `1e5`, `1e-9`, `0x1F`, `0b101` and `1_000_000` are syntax errors. Rust and Go accept all of them.
- [ ] Math functions (`gcd` and `lcm` are done): `pow(a, b, mod)`, `log`, `exp`, `sin`, `cos`, `pi`, `hex`, `bin`, `divmod`.

## Types

- [ ] Allow type annotations, such as `x: int = 5` and `fun area(w: int, h: int) -> int`. Today `x: int = 5` is a syntax error. Rust and Go check types before the program runs.
- [ ] Add `enum`. For example, the six colors in Day 2 could be `enum Color: red, orange, yellow, green, blue, violet` instead of positions in the text `"roygbv"`.
- [ ] Add `match` for checking a value against several cases, like Rust's `match` and Go's `switch`.
- [ ] Keep struct types known. After `p = P(1, 2)`, `p.x + p.y` is a dynamic add, and fields are looked up by name in a list. A struct field loop runs at Python's speed (0.34 s vs 0.39 s for 10 million loops). Go and Rust read a field at a fixed offset.
- [ ] Typed lists. Every list item is a dynamic `XeValue` behind `Rc<RefCell>`, so list and map work is only about 1.3 times faster than Python and uses more memory (96 MB vs 76 MB for 2 million items). Go's `[]int64` is a plain array of numbers.

## Collections

- [x] Add a `set` type, like Python's `set`, Go's `map[T]bool` and Rust's `HashSet`.
- [x] Allow lists as map keys, so grid positions can be keys: `seen[[x, y]] = true`. Today it fails with `a list cannot be used as a map key`. The workaround, text keys like `f"{x},{y}"`, is twice as slow as Python's tuple set (0.78 s and 204 MB vs 0.35 s and 133 MB for a million positions).
- [x] Map and set hashing: a fast hash with a random seed per run, and a switch to randomly keyed SipHash for any map whose keys collide on purpose.
- [x] Add a heap (priority queue) for Dijkstra and other shortest paths, like Python's `heapq`, Go's `container/heap` and Rust's `BinaryHeap`.
- [x] Add a deque for BFS. `pop(list, 0)` shifts the whole list every time. Python has `deque`, and Rust has `VecDeque`.
- [x] Repeat lists and text: `[0] * n` and `"ab" * 3` are errors, so a grid cannot be made with `[[0] * w for y in range(h)]`.
- [x] `get(map, key, default)`, so counting does not need `has_key` and an `if`.
- [x] `sorted(list)`, which returns a new list instead of sorting in place.
- [x] `min` and `max` with `key`, like `sort`.
- [x] `index_of(list, item)` (`any` and `all` are done), `list("abc")`, and slices with a step, such as `items[::-1]`.
- [ ] `permutations`, `combinations` and `product`, like Python's `itertools`.

## Text

- [x] Make `s[i]` fast. Each `s[i]` scans the whole text, so looping over a 200,000-character text by index takes 0.58 s, against 0.02 s in Python, and 5.2 s when the text has one non-ASCII character. `length(s)` also counts every character each time.
- [x] `max("abc")` returns `"abc"`; Python returns `"c"`.
- [ ] `regex_find_all(pattern, text)` with the arguments swapped returns `[]` without an error. The order is the reverse of Python's `re.findall`.
- [x] Hashing and encoding: `md5`, `sha256`, `base64`. Some AoC puzzles need `md5`. Python has `hashlib`, and Go has `crypto/md5`.

## Speed

- [x] Top-level code is 10 times slower than the same code in a function (0.10 s vs 0.01 s for 30 million loops), because top-level variables live in `thread_local` + `RefCell` + `Option`. Most AoC scripts are top-level code.
  - Done in v0.3.3 for variables that only top-level code uses: 0.17 s to 0.05 s. A top-level variable that a function reads or assigns still uses the slow storage.
- [ ] `for x in list` copies the whole list first. (`for ch in text` no longer allocates: short text is stored inline.)

## Functions

- [ ] Variadic arguments: `fun f(a, *rest)` is a syntax error.

## Tooling

- [x] `assert`, and an `xe test` command, like `go test` and `cargo test`.
- [ ] `xe fmt`, like `gofmt` and `rustfmt`.
- [ ] A package manager, like `cargo` and `go mod`.
- [ ] Threads or goroutines. The runtime is built on `Rc` and `thread_local`, so adding them later needs a redesign. Decide early.

## Sorting

- [x] Let `sort()` compare lists, item by item, so `sort([[2, 5], [1, 7]])` works. Today it fails with `sort() cannot compare list and list`.
- [x] Let `sort()` take a key, such as `sort(items, key = lambda x: x[1])`. Today built-in functions reject keyword arguments. Rust has `sort_by_key`, and Go has `slices.SortFunc`.

## Language design (from the security review, 2026-12-05)

These overlap with items above; the review ranked them by how much they protect users from silent mistakes.

- [x] Floats: fix `==` and map keys first (see Numbers). Silent wrong answers are worse than errors.
- [ ] Type annotations (see Types), so mistakes are caught before the program runs.
- [x] `sha256`, `sha384` and `base64` (see Text). Without them people call `shell("sha256sum ...")`, which invites command injection.
- [x] A secure random builtin, such as `secure_random()` and `random_bytes(n)`, read from the operating system. `random()` stays a fast generator that is not for passwords or tokens.
- [ ] Decide the concurrency model before the runtime grows further (see Tooling): `Rc` and `thread_local` rule out threads without a redesign.
- [x] `assert` and `xe test` (see Tooling), so security fixes get regression tests.

## Entry point and tests (done in v0.3.3)

Today importing a module runs its top-level code, so a test that imports `day6.xe` also reads `input.txt` and prints the answers. The workaround is a separate `_lib.xe` file. These two features let a solution, its library code and its tests live in one file, as in Go, Rust and Zig.

- [x] `fun main()` as the entry point. `xe run file.xe` calls `main()` after the file's top-level code; importing the file never calls it.
  - A file that already calls `main()` at the top level, like the README example, must not run it twice: skip the automatic call when the file calls `main()` itself.
  - Top-level code still runs on import, because constants such as `pins = {...}` live there. Keep side effects such as `print` and `read_file` in `main()`. Restricting the top level to declarations, as Go does, would break existing scripts.
  - Code inside `main()` is function code, so it gets the fast path. Top-level variables and scripts without `main()` stay slow until the top-level speed item under Speed is fixed.
- [x] Inline test blocks: `test "name":` followed by an indented block, like Zig's `test "name" {}` and Rust's `#[test]`.
  - `test` is a keyword only when a text literal follows it, so variables and functions named `test` keep working.
  - `xe test` runs each block on its own and reports each by name, so one failing block does not hide the others. Blocks in imported modules do not run.
  - `xe run` and `xe compile` leave test blocks out of the binary.

## Gaps from the use-case review (2026-12-06)

Found while reading the docs and release notes to see what XE is good for today. Items already listed above are not repeated.

### Positioning and docs

- [ ] Pick one description of XE and use it everywhere. The README says "Python readability with native speed for developers", the home page says "pre-alpha, built for learning and experimentation", the FAQ says "learning and rapid prototyping", and this file says "the power of Rust or Go". The work so far points to "Python-style scripts for algorithms and small tools, compiled to one binary, with no silent wrong answers".
- [x] Update the README roadmap: `assert`/`xe test` and `md5`/`sha256`/`base64` shipped in v0.3.2 but are still unchecked. Split the trigonometry and logarithm item, which is still open, from the hashing item.
- [x] Fix the FAQ: "tiny standalone binaries" and "exhaustive static analysis" promise more than XE does.
- [ ] Say in the README which programs get native speed: scalar code in functions runs about 18 times faster than CPython, but list and map work is only about 1.3 times faster, and struct fields run at Python's speed.
- [x] Delete the stray `v1.2.2` tag from April 2026. It is not a release, but it sorts above `v0.3.2`.

### Building and distribution

- [ ] Building a program needs `rustc` on the machine, which Go, Zig and Nim users do not have to think about. Look at shipping a toolchain with XE, or a Cranelift backend for `xe run`, so a first run does not need Rust installed.
- [ ] The first compile of a program is slow, because every run goes through `rustc`. Go compiles in well under a second. Measure it and keep it in the README.

### Language

- [ ] Nested functions and structs: today they must be at the top level.
- [ ] Closures that capture variables by reference. Lambdas copy the variables they use when they are created, so a counter in a closure does not work as in Python, Go or Rust.
- [ ] Errors are only text. Add error values with a kind, so `catch` can tell a missing file from bad input, like Go's `errors.Is` and Rust's `Result<T, E>`. Also consider `finally`.

### Standard library

- [ ] `https` requests go through the system `curl` program. Go's `net/http` and Rust's `reqwest` need no outside program.
- [ ] Local time zones: dates and times are UTC only.
- [ ] SQLite and compression (`gzip`, `zip`).
- [ ] Calling Rust crates or C libraries. Without it, anything the standard library lacks cannot be done in XE.

### Tooling

- [ ] A language server: go to definition, hover types and errors in the editor. The VS Code extension only has syntax highlighting and snippets; Go has `gopls`, and Rust has `rust-analyzer`.

## Long term: gaps against Rust, Go and other modern languages (2026-12-06)

Found by comparing XE with Rust, Go, Python, Nim, Crystal, Codon and Mojo. None of this is urgent; each item needs a design before any code. Items already listed above are not repeated.

### Concurrency

The runtime is built on `Rc`, `RefCell` and `thread_local`, so this is a redesign, not a feature. Choose the model before the runtime grows (see Tooling).

- [ ] Choose a model and write it down. Options:
  - Go-style tasks and channels: `spawn f(x)` and `channel()`. Simple to use, but shared lists and maps would need `Arc` and locks, which slows every program.
  - Separate workers that share nothing and send copies of values, like JavaScript workers or Erlang processes. The single-threaded runtime stays fast, and there are no data races.
  - `parallel_map(list, f)` only, for the common case of splitting work across cores.
- [ ] Non-blocking I/O for many connections at once, for servers and many HTTP requests, like Go's goroutines and Rust's `tokio`.
- [ ] Timers and `sleep` that do not block other tasks.

### Cross-compilation and targets

- [ ] `xe compile --target <triple>`, passed through to `rustc`. Go builds for another system with `GOOS=linux GOARCH=arm64`, and Rust with `--target`.
- [ ] A table in the CLI docs of which targets work: Linux, macOS, Windows and FreeBSD on x86-64 and ARM64.
- [ ] Fully static Linux binaries (musl), so one file runs on any Linux, as Go's binaries do.
- [ ] WebAssembly output, so XE programs can run in a browser or a WASI runtime.
- [ ] Report binary size and startup time for a hello world and keep them small.

### Types

- [ ] `const` bindings. Today every binding can be reassigned.
- [ ] Generic functions and structs, such as `fun first[T](items: list[T]) -> T`, once type annotations exist. Rust and Go both have them.
- [ ] Interfaces or traits, so different structs can be passed to one function by what they can do, like Go's interfaces and Rust's traits.
- [ ] Safe `none`: the compiler should catch use of a value that might be `none`, like Rust's `Option` and Kotlin's `?` types.
- [ ] A `bytes` type. Binary data is a list of numbers today, so each byte is a full `XeValue`.

### Language

- [ ] Generators with `yield`, so large or endless sequences need no list in memory, like Python's generators and Rust's iterators.
- [ ] `defer` or `with`, so files and sockets close when a block ends, like Go's `defer` and Python's `with`.

### Standard library

- [ ] Command-line flags: an argument parser like Go's `flag` and Python's `argparse`. Today there is only `args()`.
- [ ] CSV reading and writing.
- [ ] Logging with levels.
- [ ] A cryptographic library beyond hashes: HMAC, and encryption and signatures through a vetted Rust crate, never written by hand.

### Tooling

- [ ] `xe doc`, which builds documentation from the code, like `go doc` and `cargo doc`.
- [ ] `xe bench` for timing code, like `go test -bench`.
- [ ] Debugging: map binary lines back to `.xe` lines, so `gdb` and `lldb` show XE source.
- [ ] Profiling: show which XE functions take the time.
- [ ] Editor support beyond VS Code: Vim, Neovim, Helix, Zed and JetBrains (tree-sitter grammar).
- [ ] An online playground on the website, like the Go and Rust playgrounds, to try XE without installing it.

### Ecosystem

- [ ] A package format and registry (see Tooling), with versions, a lock file and checksums.
- [ ] A stable language spec and a promise about breaking changes before 1.0, like Go's compatibility promise and Rust editions.
- [ ] Larger example programs that show XE's niche: a CLI tool, an AoC solution and a small HTTP client.
