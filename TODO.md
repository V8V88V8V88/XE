# TODO

What is being worked on, what comes next, and the long-term plan. Finished work is listed in the [release notes](docs/reference/status.md).

## Next release

- [x] `xe update` keeps working when a GitHub server is unreachable
- [x] `for x in list` without copying the list
- [x] Error kinds, so `catch` can tell errors apart
- [ ] Exact fractions

## Planned

### Language

- [ ] Type annotations: `x: int = 5`, `fun area(w: int, h: int) -> int`
- [ ] Nested structs

### Standard library

- [ ] Local time zones
- [ ] HTTPS without the system `curl`
- [ ] Solving linear equations
- [ ] An HTTP server module with request parsing and routing

### Speed

- [ ] Native struct layouts
- [ ] Typed lists
- [ ] Fast top-level variables that functions also use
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
