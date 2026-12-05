# CLI Reference

## Commands

```text
xe compile <file.xe>
xe compile <file.xe> -o <output>
xe install [--to <directory>]
xe run <file.xe> [arguments...]
xe test [path]
xe update
xe help
```

## `compile`

- Without `-o`, prints generated Rust code to standard output
- With `-o`, writes temporary Rust code in a private temporary directory and then invokes `rustc` to create a native executable
- `compile -o` produces a binary, not a saved `.rs` source file
- Extra arguments are rejected instead of being ignored

## `run`

- Compiles the XE file and runs it immediately
- Arguments after the file name are passed to the program (read them with `args()`)
- The program's exit code becomes `xe run`'s exit code
- Compiled programs are cached, so running unchanged code again skips `rustc`. The cache lives in `$XE_CACHE_DIR`, or `~/.cache/xe` (`%LOCALAPPDATA%\xe\cache` on Windows), and keeps the 50 most recent builds

## `test`

- Runs every file whose name ends in `_test.xe` under `path` (default: the current directory), or a single test file
- Skips hidden directories, `target` and `node_modules`
- Each file runs as its own program from its own directory, so it can read fixtures next to it with relative paths
- A file passes when it exits with code 0. Use `assert(condition, message)` and `assert_equal(actual, expected)`, which stop the file with a runtime error on failure
- Output of passing files is hidden; a failing file's output and error are shown
- Exits with code 1 if any file fails

For example, `math_test.xe`:

```xe
assert_equal(gcd(12, 18), 6)
assert(sorted([3, 1, 2]) == [1, 2, 3], "sorted() orders numbers")
```

## Rust toolchain

`run`, `test` and `compile -o` need `rustc`. If it is missing, XE asks before installing it with rustup; in a non-interactive shell it prints instructions instead. Set `XE_INSTALL_RUST=1` to allow the installation without asking.

## `install`

- Copies the current XE binary into a local bin directory
- Default install target is `~/.local/bin`
- `--to <directory>` lets you choose a custom install directory
- If the directory is not on your `PATH`, XE asks before adding it to your shell profile (or your user `PATH` on Windows); in a non-interactive shell it only prints instructions

## `update`

- Downloads and installs the latest XE release from GitHub
- Installs only a release whose `sha256sums.txt` carries XE's release signature and whose archive matches it

## `help`

Shows command usage.
