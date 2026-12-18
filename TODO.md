# TODO

What is being worked on, what comes next, and the long-term plan. Finished work is listed in the [release notes](docs/reference/status.md).

## Next release

- [x] `xe setup`, which installs the Rust toolchain when it is missing
- [x] Clearer `xe update` output
- [x] Booleans in arithmetic: `count += x == 0`
- [x] `permutations`, `combinations` and `product`
- [x] Nested unpacking: `for i, [r, c] in enumerate(points)`
- [x] Variadic arguments: `fun f(a, *rest)`
- [x] `xe fmt`

## Planned

### Language

- [ ] Type annotations: `x: int = 5`, `fun area(w: int, h: int) -> int`
- [ ] Nested structs
- [ ] Error kinds, so `catch` can tell errors apart

### Standard library

- [ ] Local time zones
- [ ] HTTPS without the system `curl`
- [ ] Exact fractions
- [ ] Solving linear equations
- [ ] An HTTP server module with request parsing and routing

### Speed

- [ ] Native struct layouts
- [ ] Typed lists
- [ ] Fast top-level variables that functions also use
- [ ] `for x in list` without copying the list
- [ ] Faster list keys in maps and sets

### Tooling

- [ ] A language server: errors, go to definition and hover in the editor

### Docs

- [ ] A benchmarks page on the website, with several programs, repeated runs and a script to reproduce them
- [ ] A diagram of the compiler stages on the contributing page

## Long term

- [ ] Concurrency
- [ ] A single download that includes the Rust toolchain
- [ ] A package manager
- [ ] Cross-compilation (`xe compile --target`) and fully static Linux binaries
- [ ] WebAssembly output
- [ ] Calling Rust and C libraries
- [ ] SQLite, compression, CSV, command-line flags and logging
- [ ] `xe doc` and `xe bench`
- [ ] Debugger and profiler support
- [ ] Editor support beyond VS Code
- [ ] An online playground
- [ ] A stable language specification for 1.0
