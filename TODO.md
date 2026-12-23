# TODO

What is being worked on, what comes next, and the long-term plan. Finished work is listed in the [release notes](docs/reference/status.md).

## Next release

- [ ] Type annotations: `x: int = 5`, `fun area(w: int, h: int) -> int`
- [x] Lists of numbers that store plain numbers
- [x] Faster structs: field names are stored once per struct, not in every value
- [ ] Faster list keys in maps and sets
- [ ] An HTTP server module with request parsing and routing
- [ ] Local time zones
- [ ] A debugger: pause a program on a line of your `.xe` file, step through it and look at the variables
- [ ] Concurrency
- [x] Golden-file tests: one `.xe` file per test with its expected output or error next to it, and a command that updates the expected files when the output changes on purpose
- [x] Differential tests that run the same program in XE and Python and compare the output

## Planned

### Standard library

- [ ] HTTPS without the system `curl`
- [ ] Solving linear equations

### Speed

- [ ] Native struct layouts

## Long term

- [ ] A single download that includes the Rust toolchain
- [ ] A package manager
- [ ] Cross-compilation (`xe compile --target`) and fully static Linux binaries
- [ ] WebAssembly output
- [ ] Calling Rust and C libraries
- [ ] SQLite and compression
- [ ] `xe doc` and `xe bench`
- [ ] Profiler support
- [ ] Fuzzing the compiler with random programs
- [ ] Benchmarks in CI that fail when a change makes XE slower
- [ ] Editor support beyond VS Code
- [ ] An online playground
- [ ] A stable language specification for 1.0
