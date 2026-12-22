# TODO

What is being worked on, what comes next, and the long-term plan. Finished work is listed in the [release notes](docs/reference/status.md).

## Next release

- [x] Language server: errors while you type
- [x] Language server: hover, go to definition and completion
- [x] Show every mistake in a program at once
- [x] Faster struct fields
- [x] Set literals and set comprehensions: `{1, 2}`, `{n * n for n in numbers}`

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

- [ ] A debugger: pause a program on a line of your `.xe` file, step through it and look at the variables

### Testing

- [ ] Golden-file tests: one `.xe` file per test with its expected output or error next to it
- [ ] A command that updates the expected output files when the output changes on purpose
- [ ] Differential tests that run the same program in XE and Python and compare the output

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
- [ ] Fuzzing the compiler with random programs
- [ ] Benchmarks in CI that fail when a change makes XE slower
- [ ] Editor support beyond VS Code
- [ ] An online playground
- [ ] A stable language specification for 1.0
