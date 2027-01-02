# CLI Reference

## Commands

```text
xe new <name>
xe compile <file.xe>
xe compile <file.xe> -o <output>
xe install [--to <directory>]
xe run <file.xe> [arguments...]
xe run
xe debug [-b <line>]... <file.xe> [arguments...]
xe setup [-y]
xe test [path]
xe fmt [--check] [paths...]
xe fmt -
xe lsp
xe debug-adapter
xe update
xe help
```

## `new`

`xe new hello` makes a folder `hello` with two files: `main.xe`, a small program with a test, and `xe.toml`, which says what the project is called and where it starts.

```toml
[project]
name = "hello"
version = "0.1.0"
xe = "0.3.9"
```

| Setting | Meaning |
| --- | --- |
| `name` | The name of the project: letters, digits, `-` and `_` |
| `version` | The version of your program (optional) |
| `main` | The file to run, `main.xe` if left out |
| `xe` | The oldest XE version the project works with (optional) |

Two more sections list [libraries](/guide/rust-and-c#libraries-from-crates-io) for Rust and C functions:

| Section | Meaning |
| --- | --- |
| `[rust]` | Libraries from crates.io with their versions, such as `regex = "1"`. XE writes the exact versions it used to `xe.lock` |
| `[c]` | `libraries`, a list of C libraries to link, and `folders`, where to look for them |

Inside the project, `xe run` and `xe compile -o hello` need no file name. They look for `xe.toml` in the current folder and the ones above it. From elsewhere, name the folder: `xe run hello --count 3`. `xe compile` and `xe debug` take a folder too. A single file needs no `xe.toml`. `xe run file.xe` looks for one only to find the libraries of a program with Rust or C functions.

## `compile`

- Without `-o`, prints generated Rust code to standard output
- With `-o`, writes temporary Rust code in a private temporary directory and then invokes `rustc` to create a native executable
- `compile -o` produces a binary, not a saved `.rs` source file
- Extra arguments are rejected instead of being ignored

## `run`

- Compiles the XE file and runs it immediately
- Arguments after the file name are passed to the program (read them with `args()`, or with `flags()` for options like `--count 3`)
- The program's exit code becomes `xe run`'s exit code
- Compiled programs are cached, so running unchanged code again skips `rustc`. The cache lives in `$XE_CACHE_DIR`, or `~/.cache/xe` (`%LOCALAPPDATA%\xe\cache` on Windows), and keeps the 50 most recent builds, and the compiled libraries of the last 4 projects that use `[rust]`

## `debug`

- Runs the program step by step and shows its variables. [Debugging](/guide/debugging) lists the commands
- Pauses on the first line of the file that runs, or runs on until the first breakpoint when there is a `-b <line>` or `-b <file.xe>:<line>`
- Pauses at the line that failed when an error is not caught
- The debugger writes to standard error, so the program's own output stays separate

## `test`

- Runs the `test "name":` blocks of every `.xe` file under `path` (default: the project you are in, or the current directory outside a project), and every file whose name ends in `_test.xe`; `path` can also be a single file
- Skips hidden directories, `target` and `node_modules`. Files with neither test blocks nor a `_test.xe` name are never run
- Each test block runs on its own, after the file's top-level code, so one failing block does not hide the others. `main()` is not called, and test blocks in imported modules do not run
- A `_test.xe` file without test blocks runs as one program and passes when it exits with code 0
- Each file is compiled once and runs from its own directory, so it can read fixtures next to it with relative paths
- Use `assert(condition, message)` and `assert_equal(actual, expected)`, which stop the test with a runtime error on failure
- Output of passing tests is hidden; a failing test's output and error are shown
- Exits with code 1 if any test fails

For example, `day6.xe` keeps its solution, its library code and its tests in one file:

```xe
fun total(text):
    return sum(parse_int(x) for x in split(text, ","))

fun main():
    print(total(read_file("input.txt")))

test "total adds the numbers":
    assert_equal(total("1,2,3"), 6)

test "total of one number":
    assert(total("7") == 7, "a single number is its own total")
```

```text
$ xe test day6.xe
test day6.xe: total adds the numbers ... ok (0.00s)
test day6.xe: total of one number ... ok (0.00s)

test result: ok. 2 passed; 0 failed
```

`xe run day6.xe` calls `main()` and leaves the test blocks out.

## `fmt`

- Formats every `.xe` file under the given files or folders, or under the current folder when none are given, and rewrites the files that change
- Each block is indented with 4 spaces, and tabs become spaces. Lines inside brackets move along with their statement, and comments line up with the code around them
- Spaces at the ends of lines are removed, runs of more than two blank lines become two, and the file ends with a single newline
- Text inside strings, including multi-line strings, is never changed, and neither is the Rust code of a `rust fun`
- `--check` lists the files that would change and exits with status 1 if there are any, without writing anything. Use it in CI
- `xe fmt -` reads a program from standard input and prints the formatted program, for editors
- A file that does not lex is reported and left alone. Before writing a file, `xe fmt` checks that the program still reads the same; if it does not, the file is left alone

## `lsp`

- Starts the XE language server, which editors use to underline mistakes while you type. You don't run it yourself: the editor starts it and talks to it over standard input and output
- Checks every open file as you edit it, without saving and without building anything, including the files it imports and its `test` blocks
- A mistake in an imported file is shown in that file. Like `xe run` and `xe compile`, it keeps going after the first mistake and reports most of the mistakes in a file. A syntax error still stops it
- Warns about local variables that are never read and imports that are never used
- Also answers the editor's requests for hover, completion, parameter hints, go to definition, references, rename, quick fixes, type hints, the outline, workspace symbols and formatting
- See [editor support](../guide/editor-support.md) for VS Code, Neovim and other editors

## `debug-adapter`

- Starts the debugger for editors that speak the Debug Adapter Protocol. The editor starts it, like `xe lsp`

## Rust toolchain

`run`, `test` and `compile -o` need `rustc`, and projects with Rust libraries also need `cargo`, which comes with it. If it is missing, XE asks before installing it with rustup; in a non-interactive shell it prints instructions instead. Set `XE_INSTALL_RUST=1` to allow the installation without asking. To check the toolchain before your first build, run `xe setup`.

## `setup`

- Finds `rustc` and prints its version
- Offers to install Rust with rustup when it is missing, and to run `rustup update stable` when it is older than 1.100
- Builds and runs a small test program, so a missing linker shows up before your first build
- `-y` (or `XE_INSTALL_RUST=1`) answers yes to every question

## `install`

- Copies the current XE binary into a local bin directory
- Default install target is `~/.local/bin`
- `--to <directory>` lets you choose a custom install directory
- If the directory is not on your `PATH`, XE asks before adding it to your shell profile (or your user `PATH` on Windows); in a non-interactive shell it only prints instructions
- `-y` adds the directory without asking
- On Windows, double-clicking `xe.exe` does the same as `xe install -y` followed by `xe setup`

## `update`

- Downloads and installs the latest XE release from GitHub
- Installs only a release whose `sha256sums.txt` carries XE's release signature and whose archive matches it

## `help`

Shows command usage.
