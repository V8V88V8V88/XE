<div align="center">
  <img src="./XElogo.png" alt="XE Programming Language" width="120" />
  <h1>The XE Programming Language</h1>
  <p><strong>An indentation-based language that compiles to small, fast native binaries.</strong></p>

  <p>
    <a href="https://xe-lang.vercel.app">Website</a> ·
    <a href="https://xe-lang.vercel.app/guide/getting-started.html">Getting started</a> ·
    <a href="https://xe-lang.vercel.app/reference/language.html">Language reference</a> ·
    <a href="https://xe-lang.vercel.app/guide/examples.html">Examples</a> ·
    <a href="https://github.com/v8v88v8v88/XE/releases">Releases</a>
  </p>

  <p>
    <a href="https://github.com/v8v88v8v88/XE/releases/latest"><img src="https://img.shields.io/github/v/release/v8v88v8v88/XE?style=flat-square&color=blue" alt="Latest release" /></a>
    <a href="https://github.com/v8v88v8v88/XE/actions"><img src="https://img.shields.io/github/actions/workflow/status/v8v88v8v88/XE/ci.yml?branch=main&style=flat-square" alt="CI status" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-blue?style=flat-square" alt="License" /></a>
  </p>
</div>

## What is XE?

XE is a programming language that pairs simple, English-like syntax (similar to Python) with the speed of native code. It compiles your code into an executable that you can run or share like any other program, with nothing else to install.

When you build a program, XE translates it to Rust, and the Rust compiler builds that into a standalone executable, optimizing it with LLVM. Values whose type XE can work out, such as whole numbers and text, become native Rust types, which is where most of the speed comes from.

| Area | How XE handles it |
| :--- | :--- |
| **Execution** | Compiled ahead of time to a native executable, with no interpreter or virtual machine. |
| **Typing** | Types are inferred, and you can write them where you want them checked: `fun area(w: int, h: int) -> int`. A variable keeps the type it starts with, and giving it a different type later is a compile error. Parameters without a type and list items can hold anything and are checked at run time. |
| **Memory** | Managed automatically by reference counting. There is no garbage collector to pause the program: memory is freed as soon as the last reference to it goes away. |
| **Safety** | Mistakes like an out-of-range index or an integer overflow stop the program with an error that names the line. The code XE generates is safe Rust, apart from the C functions and `unsafe` Rust you add yourself. |
| **Build time** | A small program builds in a second or two, because each build runs `rustc`. `xe run` caches builds, so an unchanged file starts right away the next time. |
| **Tooling** | One `xe` command builds, runs, tests and updates. The VS Code extension adds highlighting, auto-indent and snippets. |
| **Platforms** | Linux (x86-64, ARM64 and RISC-V), macOS (Intel and Apple Silicon), Windows (x86-64, and Windows 11 on ARM) and FreeBSD (x86-64). |

```python
enum Shape:
    Circle(radius)
    Rect(width, height)

fun area(shape):
    match shape:
        case Shape.Circle(r):
            return pi * r ** 2
        case Shape.Rect(w, h):
            return w * h

fun main():
    shapes = [Shape.Circle(1.5), Shape.Rect(3, 4), Shape.Rect(10, 2)]
    areas = [area(s) for s in shapes]

    for i, a in enumerate(areas):
        label = "fits" if 0 < a <= 12 else "too big"
        print(f"shape {i}: {round(a, 2)} ({label})")

main()
```

```text
shape 0: 7.07 (fits)
shape 1: 12 (fits)
shape 2: 20 (too big)
```

> [!NOTE]
> XE is in pre-alpha. You can use it for learning and small programs, but the language may still change between releases. Breaking changes are listed in the [release notes](https://xe-lang.vercel.app/reference/status.html).

## Key Features

- **Familiar language features.** Structs with methods, enums and `match`, closures, `try`/`catch`/`finally`, slicing, unpacking, and default and keyword arguments.
- **Exact integers.** Whole numbers are 64-bit, and `2 ** 53 + 1` stays exact. Numbers with a decimal point are 64-bit floats.
- **Standard library included.** Text, lists, maps, sets, math, files, JSON, CSV, HTTP, regex, hashing, logging, command-line flags and subprocesses, all without imports.
- **Modules.** `import geometry` or `from helpers import format_name`, linked into one binary.
- **Tasks and channels.** `parallel(f, items)` uses every core, and tasks never share data by accident.
- **Rust and C when you need them.** Write a function in Rust inside an XE file, use libraries from crates.io, or call a C library. [See how](https://xe-lang.vercel.app/guide/rust-and-c.html).
- **A debugger.** Breakpoints, stepping and variables, in VS Code or with `xe debug`.
- **Tests next to the code.** Write `test "name":` blocks in any file and run them with `xe test`.

## Install

Linux, macOS and FreeBSD:

```bash
curl -fsSL https://xe-lang.vercel.app/install.sh | bash
```

Windows, in PowerShell:

```powershell
irm https://xe-lang.vercel.app/install.ps1 | iex
```

Or download `xe.exe` from the [latest release](https://github.com/v8v88v8v88/XE/releases/latest) and double-click it.

XE uses the Rust toolchain to build programs. Run `xe setup` after installing: it checks for [Rust](https://rustup.rs/) 1.100 or newer and offers to install or update it. Releases are signed with minisign. `xe update` checks the signature before installing, and so does the Linux and macOS install script when minisign is installed. The Windows script checks the download's checksum.

To build XE from source:

```bash
git clone https://github.com/V8V88V8V88/XE.git
cd XE
cargo build --release
./target/release/xe install
```

## Usage

```bash
xe run hello.xe
xe compile hello.xe -o hello
xe test
```

| Command | What it does |
| :--- | :--- |
| `xe run <file>` | Compile and run a program. Builds are cached. |
| `xe compile <file> -o <out>` | Build an optimized native executable. |
| `xe compile <file>` | Print the generated Rust code. |
| `xe debug <file>` | Run a program step by step and look at its variables. |
| `xe test [path]` | Run the test blocks and `*_test.xe` files under a path. |
| `xe fmt [path]` | Fix indentation, trailing spaces and blank lines in `.xe` files. `--check` only lists them. |
| `xe update` | Install the latest release. |

## Documentation

- [Getting started](https://xe-lang.vercel.app/guide/getting-started.html): install XE and run your first program
- [Language basics](https://xe-lang.vercel.app/guide/language-basics.html): variables, types and operators
- [Control flow](https://xe-lang.vercel.app/guide/control-flow.html): `if`, loops, `match` and errors
- [Functions and scope](https://xe-lang.vercel.app/guide/functions-and-scope.html): closures, `global`, lambdas and `main`
- [Language reference](https://xe-lang.vercel.app/reference/language.html): every type, operator and statement
- [Standard library](https://xe-lang.vercel.app/reference/standard-library.html): every built-in function
- [CLI reference](https://xe-lang.vercel.app/reference/cli.html): every `xe` command and option
- [Editor support](https://xe-lang.vercel.app/guide/editor-support.html): the VS Code extension
- [Benchmarks](https://xe-lang.vercel.app/guide/benchmarks.html): XE and Python timed on the same programs
- [Release notes](https://xe-lang.vercel.app/reference/status.html): what changed in each version

## Contributing

Bug reports and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to send a change, including the rules for using AI tools. Planned work is tracked in [TODO.md](TODO.md).

To report a security problem, follow [SECURITY.md](SECURITY.md) instead of opening a public issue.

## Support XE

XE is built and maintained by one person. If it is useful to you, you can support the work through [GitHub Sponsors](https://github.com/sponsors/v8v88v8v88) or [Ko-fi](https://ko-fi.com/v8v88v8v88).

## License

The compiler is licensed under [GPL-3.0-or-later](LICENSE). Programs you build with XE are yours to license however you like: the [XE Runtime Library Exception](RUNTIME-EXCEPTION) covers the runtime code that gets compiled into them.
