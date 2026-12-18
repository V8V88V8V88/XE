# TODO

What is being worked on, what comes next, and the long-term plan. Finished work is listed in the [release notes](docs/reference/status.md).

## Next release

- [x] Command-line flags
- [x] CSV
- [ ] Nested structs
- [ ] Logging
- [ ] Fast top-level variables that functions also use
- [ ] A benchmarks page on the website, with several programs, repeated runs and a script to reproduce them
- [ ] Two or three real command-line tools written in XE, as examples

## Planned

### Language

- [ ] Type annotations: `x: int = 5`, `fun area(w: int, h: int) -> int`

### Standard library

- [ ] Local time zones
- [ ] HTTPS without the system `curl`
- [ ] Solving linear equations
- [ ] An HTTP server module with request parsing and routing

### Speed

- [ ] Native struct layouts
- [ ] Typed lists
- [ ] Faster list keys in maps and sets

### Tooling

- [ ] A language server: errors, go to definition and hover in the editor

### Docs

- [ ] A diagram of the compiler stages on the contributing page

## Long term

- [ ] Concurrency
- [ ] A single download that includes the Rust toolchain
- [ ] A package manager
- [ ] Cross-compilation (`xe compile --target`) and fully static Linux binaries
- [ ] WebAssembly output
- [ ] Calling Rust and C libraries
- [ ] SQLite and compression
- [ ] `xe doc` and `xe bench`
- [ ] Debugger and profiler support
- [ ] Editor support beyond VS Code
- [ ] An online playground
- [ ] A stable language specification for 1.0
