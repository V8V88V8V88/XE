# Contributing

XE is open source under GPL-3.0-or-later. Bug reports, examples, documentation fixes and compiler changes are all welcome.

## Reporting issues

Open an issue on [GitHub](https://github.com/V8V88V8V88/XE/issues). For compiler bugs, include:

- the smallest `.xe` program that shows the problem
- what you expected and what happened (copy the full error message)
- the output of `xe --version` and your operating system

## Building from source

You need the [Rust toolchain](https://rustup.rs/) (`rustc` and `cargo`).

```bash
git clone https://github.com/V8V88V8V88/XE.git
cd XE
cargo build --release

# Try it
./target/release/xe run examples/hello.xe
```

## Running the tests

```bash
cargo test
```

Each program in `tests/golden` has a `.out` file next to it with the output or error it should give. When you change one on purpose, write the new files with this command and check the difference in git:

```bash
UPDATE_GOLDEN=1 cargo test --test golden
```

Another test makes up random expressions, runs them in XE and in Python and compares the answers. It needs `python3` and is skipped without it.

CI runs `cargo build --locked` and `cargo test --locked` on every push and pull request.

## How the compiler is laid out

An `.xe` file goes through these stages, each in its own file under `src/`:

<CompilerStages />

| Stage | File | What it does |
| :--- | :--- | :--- |
| Lexing | `lexer.rs` | Turns source text into tokens, including indentation |
| Parsing | `parser.rs`, `ast.rs` | Builds the syntax tree |
| Nesting | `nesting.rs` | Moves nested structs to the top level and gives them unique names |
| Checking | `semantic.rs`, `semantic/items.rs` | Resolves names and scopes, infers types |
| Code generation | `codegen.rs` | Emits Rust source |
| Rust and C | `foreign.rs`, `libraries.rs` | Places `rust fun` and `c fun` code in the generated program, and builds programs that use libraries with `cargo` |
| Runtime | `runtime/`, `pruning.rs` | Helper code for generated programs, without most of the functions a program does not need |
| Driver | `compiler.rs`, `project.rs`, `main.rs` | Module loading, `xe.toml`, `rustc` invocation and the `xe` CLI |

Built-in functions are defined in `builtins.rs`, and error types and messages in `error.rs`.

To see the Rust that XE generates for a program, run `xe compile` without `-o`:

```bash
xe compile examples/fib.xe
```

## Working on the docs

This site is built with [VitePress](https://vitepress.dev) from the `docs/` folder:

```bash
cd docs
npm install
npm run docs:dev
```

Every page also has an **Edit this page on GitHub** link at the bottom.
