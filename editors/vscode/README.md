# XE for Visual Studio Code

Editor support for the [XE programming language](https://xe-lang.vercel.app): an indentation-based language that compiles to native binaries through Rust.

## Features

- With XE 0.3.7 or newer, through `xe lsp`: errors and warnings while you type, quick fixes, hover with types, type hints, completion with auto-import, parameter hints, go to definition, find references, rename, outline, formatting and a button to run tests
- With XE 0.3.8 or newer: a debugger with breakpoints, stepping, variables and values on hover. Press <kbd>F5</kbd> in an `.xe` file
- A ▶ button that runs the file
- Syntax highlighting for keywords, built-in functions, strings, numbers, operators, function and struct definitions
- Comment toggling with `#`
- Auto-indent after `:` and outdent after `return`, `break`, `continue` and `pass`
- Indentation-based code folding
- Snippets: `fun`, `struct`, `if`, `ifelse`, `for`, `forr`, `while`, `repeat`, `try`, `main`

```xe
struct Point:
    x
    y

fun distance(a, b):
    return sqrt((a.x - b.x) ** 2 + (a.y - b.y) ** 2)

print("Distance:", distance(Point(0, 0), Point(3, 4)))
```

## Getting XE

```bash
curl -fsSL https://xe-lang.vercel.app/install.sh | bash
xe run hello.xe
```

See the [documentation](https://xe-lang.vercel.app/guide/getting-started.html) to learn the language.

## Issues

Report problems at [github.com/V8V88V8V88/XE/issues](https://github.com/V8V88V8V88/XE/issues).
