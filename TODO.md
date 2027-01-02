# TODO

What is being worked on, what comes next, and the long-term plan. Finished work is listed in the [release notes](docs/reference/status.md).

## Next release

Version 0.4.0:

- [x] Functions written in Rust inside an XE file: `rust fun`
- [x] Libraries from crates.io, listed in `xe.toml`
- [x] Functions of C libraries that take numbers and text: `c fun`
- [x] Example files for SQLite, images and random numbers
- [x] Mistakes in Rust code shown at their line in the `.xe` file
- [x] Item types checked through nested struct fields and joined types such as `list[int] or list[text]`
- [x] New numbers on the benchmarks page

## Planned

### Standard library

- [ ] HTTPS without the system `curl`
- [ ] Solving linear equations

### Speed

- [ ] Native struct layouts

### Rust and C

- [ ] Mistakes in Rust code shown in the editor while you type
- [ ] C functions that take pointers, structs and callbacks

## Long term

- [ ] A single download that includes the Rust toolchain
- [ ] A package manager
- [ ] Cross-compilation (`xe compile --target`) and fully static Linux binaries
- [ ] WebAssembly output
- [ ] SQLite and compression in the standard library
- [ ] `xe doc` and `xe bench`
- [ ] Profiler support
- [ ] Fuzzing the compiler with random programs
- [ ] Benchmarks in CI that fail when a change makes XE slower
- [ ] Editor support beyond VS Code
- [ ] An online playground
- [ ] A stable language specification for 1.0
