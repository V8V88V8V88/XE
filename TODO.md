# TODO

What is being worked on, what comes next, and the long-term plan. Finished work is listed in the [release notes](docs/reference/status.md).

## Next release

Version 0.3.9:

- [x] Types for the items of lists, sets and maps, such as `list[int]` and `map[text, int]`
- [x] A project file, `xe.toml`, and `xe new` to start a project
- [x] A faster first build
- [x] Clearer indentation errors, including tabs mixed with spaces
- [x] Faster lists of true and false, text comparisons and maps with text keys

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
