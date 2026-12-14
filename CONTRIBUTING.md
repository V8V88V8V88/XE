# Contributing to XE

Bug reports, examples, documentation fixes and compiler changes are welcome. This page explains how to report a problem and how to send a change.

## Reporting a bug

Open an issue on [GitHub](https://github.com/V8V88V8V88/XE/issues) and include:

- the smallest `.xe` program that shows the problem
- what you expected, and what happened instead, with the full error message
- the output of `xe --version` and your operating system

Security problems are the exception. Please report those privately, as described in [SECURITY.md](SECURITY.md).

## Building and testing

You need [Rust](https://rustup.rs/) 1.100 or newer.

```bash
git clone https://github.com/V8V88V8V88/XE.git
cd XE
cargo build --release
./target/release/xe run examples/hello.xe
```

Before you open a pull request, run the tests and the linter:

```bash
cargo test
cargo clippy --all-targets
```

CI runs the same build and tests on every pull request. The [contributing guide](https://xe-lang.vercel.app/guide/contributing.html) on the website explains how the compiler is laid out, file by file.

## Sending a pull request

- Keep each pull request to one change. A bug fix and a new feature are easier to review apart.
- For a larger change, such as new syntax or a new built-in, open an issue first so we can agree on the design before you write the code.
- Add a test for every fix or feature. Tests live in `tests/unit/`.
- If the change is visible to people writing XE, update the docs in `docs/` as well.
- Match the style of the code around your change.

## Using AI tools

You can use AI tools for any part of a contribution, and you don't need to mark a pull request, commit or issue as AI-assisted.

You are responsible for everything you submit, however it was written. Before you open a pull request, read every line of it yourself and run the tests. You should be able to explain why each change is there. Once it is open, the change is yours: you answer the review comments and fix the problems in it, as you would for code you typed by hand.

A pull request that looks unreviewed, for example code that does not build or a description that does not match the change, may be closed without a full review.

## License

XE is licensed under [GPL-3.0-or-later](LICENSE). By sending a contribution, you agree that it is released under the same license.
