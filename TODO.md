# TODO

What is being worked on, what comes next, and the long-term plan. Finished work is listed in the [release notes](docs/reference/status.md).

## Next release

- [x] `fun main()` as the entry point
- [x] `test "name":` blocks, run by `xe test`
- [x] Slices with a step (`items[::-1]`), `list(items)` and `index_of`
- [x] Faster top-level code
- [x] `enum` and `match`
- [x] Nested functions, closures that capture variables by reference, and `nonlocal`
- [x] `finally`
- [x] `const` bindings
- [x] One-line blocks and `;`
- [x] Multi-line text with triple quotes

## Planned

### Language

- [ ] Type annotations: `x: int = 5`, `fun area(w: int, h: int) -> int`
- [ ] Variadic arguments: `fun f(a, *rest)`
- [ ] Nested structs
- [ ] Error kinds, so `catch` can tell errors apart

### Standard library

- [ ] Math: `pow(a, b, mod)`, `log`, `exp`, `sin`, `cos`, `pi`, `hex`, `bin`, `divmod`
- [ ] `permutations`, `combinations` and `product`
- [ ] Local time zones
- [ ] HTTPS without the system `curl`
- [ ] An error when `regex_find_all` gets its arguments in the wrong order

### Speed

- [ ] Native struct layouts
- [ ] Typed lists
- [ ] Fast top-level variables that functions also use
- [ ] `for x in list` without copying the list

### Tooling

- [ ] `xe fmt`
- [ ] A language server: errors, go to definition and hover in the editor

## Long term

- [ ] Concurrency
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
