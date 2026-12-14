<div align="center">
  <img src="./XElogo.png" alt="XE Programming Language" width="120" />
  <h1>The XE Programming Language</h1>
  <p><strong>A fast, indentation-based programming language compiling to standalone native machine code via Rust.</strong></p>

  <p>
    <a href="https://xe-lang.vercel.app">Website</a> •
    <a href="https://xe-lang.vercel.app/docs">Documentation</a> •
    <a href="https://xe-lang.vercel.app/docs/guide/getting-started">Getting Started</a> •
    <a href="https://github.com/v8v88v8v88/XE/releases">Changelog</a> •
    <a href="https://github.com/v8v88v8v88/XE/issues">Issues</a>
  </p>

  <p>
    <a href="https://github.com/v8v88v8v88/XE/releases/latest"><img src="https://img.shields.io/github/v/release/v8v88v8v88/XE?style=flat-square&color=blue" alt="Latest Release" /></a>
    <a href="https://github.com/v8v88v8v88/XE/actions"><img src="https://img.shields.io/github/actions/workflow/status/v8v88v8v88/XE/ci.yml?branch=main&style=flat-square" alt="CI Status" /></a>
    <a href="https://github.com/v8v88v8v88/XE/blob/main/LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-blue?style=flat-square" alt="License" /></a>
    <a href="https://xe-lang.vercel.app"><img src="https://img.shields.io/badge/docs-xe--lang.vercel.app-green?style=flat-square" alt="Documentation" /></a>
  </p>
</div>

---

## What is XE?

**XE** is an expressive, indentation-based programming language built for developers who want the clean readability of Python with the execution speed and standalone binary output of native code. 

XE compiles source files to Rust and builds them with `rustc` and LLVM into standalone native executables.

```xe
# Quick look at XE syntax
fun fibonacci(n):
    if n <= 1:
        return n
    return fibonacci(n - 1) + fibonacci(n - 2)

fun main():
    limit = 10
    print("Fibonacci sequence up to", limit)
    
    for i in range(limit + 1):
        print(f"fib({i}) = {fibonacci(i)}")

main()
```

---

## Key Features

- **Native Performance**: Compiles to native machine code via Rust; no interpreter.
- **Pythonic Syntax and Semantics**: Indentation-based blocks, Python-style scoping, shared lists and maps, f-strings, comprehensions, unpacking, conditional expressions, default and keyword arguments, `try`/`catch`/`finally`, `lambda` and nested functions with closures, `enum` and `match`, `const`, slicing and `+=`.
- **Structs with Methods**: Records with default field values and methods; method calls on known structs compile to direct native calls.
- **Exact Integers**: Whole numbers are 64-bit integers, so `2 ** 53 + 1` is exact and overflow is an error rather than a wrong answer; numbers with a decimal point are 64-bit floats.
- **Type Inference**: Numbers, text and booleans with known types, including function parameters and return values, compile to native `i64`, `String` and `bool`.
- **Multi-File Modules**: Namespaced imports (`import geometry`, `geometry.area(...)`) and `from helpers import format_name`.
- **Batteries Included**: Built-ins for text and formatting, lists, maps, sets, math, files and directories, JSON, HTTP and TCP, regular expressions, subprocesses, environment variables and time, with no imports needed.
- **Built-in Tests**: `test "name":` blocks live next to the code they test, and `xe test` runs each on its own. `fun main()` is the entry point, so importing a file never runs its program.
- **Rich Diagnostics**: Compiler and runtime errors show the file, line and source line.
- **Built-in CLI**: One tool for running (with a build cache), compiling, installing and self-updating.

---

## Installation

### Quick Install (Linux / macOS / FreeBSD)

```bash
curl -fsSL https://xe-lang.vercel.app/install.sh | bash
```

To install to a custom directory:
```bash
XE_INSTALL_DIR="$HOME/bin" curl -fsSL https://xe-lang.vercel.app/install.sh | bash
```

### Build from Source

**Prerequisites:** [Rust toolchain](https://rustup.rs/) (`rustc` & `cargo` 1.100+).

```bash
git clone https://github.com/V8V88V8V88/XE.git
cd XE
cargo build --release

# Install binary to ~/.local/bin
./target/release/xe install
```

---

## Quick Start

| Command | Description |
| :--- | :--- |
| `xe run <file.xe>` | Compile and execute an XE program immediately |
| `xe compile <file.xe> -o <binary>` | Build an optimized standalone native binary |
| `xe compile <file.xe>` | Emit generated Rust source code to `stdout` |
| `xe test [path]` | Run the `test "name":` blocks and `*_test.xe` files under a path |
| `xe update` | Check for and install the latest compiler release |
| `xe --version` | Display compiler version |

```bash
# Run a single file
xe run examples/hello.xe

# Compile to an optimized binary
xe compile examples/adventure.xe -o adventure
./adventure

# Run a multi-module program
xe run examples/modules/main.xe
```

---

## Architecture & Pipeline

```mermaid
graph LR
    Source[".xe Source"] --> Lexer["Lexer\n(Tokens)"]
    Lexer --> Parser["Parser\n(AST)"]
    Parser --> Semantic["Semantic Analyzer\n(Type & Scope Checking)"]
    Semantic --> IR["Typed IR\n(Hybrid Inference)"]
    IR --> Codegen["Rust Code Generator"]
    Codegen --> Rustc["rustc Backend\n(Native Machine Code)"]
    Rustc --> Binary["Standalone Binary"]
```

1. **Lexer (`lexer.rs`)**: Scans tokens, indentation levels, and source spans.
2. **Parser (`parser.rs`)**: Validates grammar and builds the Abstract Syntax Tree (AST).
3. **Compiler Linker (`compiler.rs`)**: Resolves module dependency graphs and resolves names across modules.
4. **Semantic Analyzer (`semantic.rs`)**: Checks names, scopes and types, and infers native types for function parameters and return values.
5. **Codegen (`codegen.rs`)**: Generates Rust code on top of the runtime in `runtime/prelude.rs`. Built-in functions are defined once in `builtins.rs`.
6. **Backend (`rustc`)**: Compiles generated Rust directly to native platform binaries.

---

## Language Overview

### Variables & Data Types
```xe
name = "XE"           # Text (String)
count = 42            # Number (64-bit integer)
version = 0.1         # Number (64-bit float)
is_fast = true        # Boolean (bool)
items = [1, 2, 3, 4]  # List (shared, like Python)
user = {"name": "Ada"} # Map
seen = set([[0, 0]])  # Set (lists can be set items and map keys)
nothing = none        # None
```

### Control Flow
```xe
score = 85
count = 3

# If / Elif / Else
if score >= 90:
    print("Grade: A")
elif score >= 80:
    print("Grade: B")
else:
    print("Grade: C")

# For Loops (Lists & Strings)
for item in [10, 20, 30]:
    print(item)

for ch in "XE":
    print(ch)

# While & Repeat Loops
while count > 0:
    count = count - 1

repeat 5 times:
    print("Hello!")
```

### Functions & Modules
```xe
# File: math_utils.xe
fun square(x):
    return x * x

# File: main.xe
from math_utils import square

print("5 squared is", square(5))
```

### Structs, f-strings & Comprehensions
```xe
struct Point:
    x
    y = 0

    fun scaled(self, k = 2):
        return Point(self.x * k, self.y * k)

p = Point(3, y = 4).scaled()
print(f"p = ({p.x}, {p.y})")

squares = [n * n for n in range(5) if n > 0]
low, high = min(squares), max(squares)
print("big" if high > 10 else "small", low, high)

for i, word in enumerate(["xe", "lang"]):
    print(i, word.upper())
```

---

## Performance Benchmark

A reproducible benchmark comparing XE with CPython on a recursive Fibonacci workload:

```bash
python3 examples/benchmark.py
```

On a recursive `fib(32)`, XE runs about 18 times faster than CPython 3.11 (0.021 s vs 0.38 s on the author's machine), because the inferred native types turn it into plain `i64` Rust code.

---

## Testing

```bash
# Run the full automated test suite
cargo test

# Run linter checks
cargo clippy --all-targets --all-features
```

To view or build the documentation locally:
```bash
cd docs
npm install
npm run docs:dev
```

---

## Roadmap

- [x] Multi-file module dependency resolver & linker
- [x] Type inference with native types for parameters and return values
- [x] Python-style scoping, `global`, and shared values
- [x] Compiler and runtime errors with source locations
- [x] First-class functions and lambda expressions
- [x] Standard library: text, lists, maps, math, files, arguments
- [x] User-defined structs / records
- [x] `try` / `catch` error handling
- [x] f-strings, comprehensions, unpacking, default and keyword arguments
- [x] Struct methods
- [x] Sorting by key, and comparing lists item by item
- [x] Sets, and lists as map keys
- [x] 64-bit integers: exact whole numbers, and fast `%` and `//`
- [x] Number literals: `1e5`, `0x1F`, `0b101`, `1_000_000`
- [x] Repeating lists and text: `[0] * n`, `"ab" * 3`
- [x] `get` with a default, `any`/`all`, `gcd`/`lcm`
- [x] `sorted`, and `min`/`max` with a key
- [x] Heap (priority queue), and lists that pop from the front in constant time
- [x] Fast text: `s[i]` and `length(s)` in constant time, short text stored without allocation
- [x] `md5`, `sha256` and `base64`, and secure random numbers
- [x] `assert` and `xe test`
- [x] `main()` as the entry point, and `test "name":` blocks
- [x] Slices with a step (`items[::-1]`), `list(items)` and `index_of`
- [x] Top-level code as fast as code in functions
- [x] `enum` and `match`, `finally`, `const`, nested functions and closures
- [ ] Type annotations
- [ ] Native layouts for structs and typed lists
- [ ] Standard library: trigonometry and logarithms, `permutations`/`combinations`
- [ ] `xe fmt`
- [ ] Package manager
- [ ] Concurrency (threads or tasks)
- [ ] Language Server Protocol (LSP) and VS Code Extension

[View the full TODO list →](TODO.md)

---

## License

The XE compiler is licensed under the **GPL-3.0-or-later** license. See the [LICENSE](LICENSE) file for details.

Programs you compile with XE are yours: the [XE Runtime Library Exception](RUNTIME-EXCEPTION) lets you distribute them under any license you choose, even though they contain parts of the XE runtime.
