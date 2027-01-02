# Rust and C

An XE program can hold functions written in Rust, use libraries from [crates.io](https://crates.io), and call functions of C libraries. The rest of the program calls them like any other XE function.

You need this only when XE has no built-in function for the job, or when a loop has to be as fast as possible. You do have to know a little Rust.

## A function in Rust

Put `rust` in front of `fun`. The first line is XE, and the indented lines below it are Rust:

```xe
rust fun count_letters(input: text) -> int:
    let mut count = 0;
    for letter in input.chars() {
        if letter.is_alphabetic() {
            count += 1;
        }
    }
    count

print(count_letters("XE 0.4, 2027"))
```

```text
2
```

Every parameter needs a type, and so does the result if there is one. As usual in Rust, the last line without a `;` is the result. The Rust code ends where the indentation ends, and `xe fmt` leaves it as you wrote it.

A short function fits on one line: `rust fun double(n: int) -> int: n * 2`.

A `rust fun` has to be at the top level of a file. It can have default values, be imported by other files, be passed to other functions and run in a [task](./concurrency).

## Types

XE converts the values on the way in and out:

| XE | Rust |
| :--- | :--- |
| `int` | `i64` |
| `float`, `number` | `f64` |
| `text` | `String` |
| `boolean` | `bool` |
| `list[T]` | `Vec<T>` |
| `map[K, V]` | `BTreeMap<K, V>` |
| `set[T]` | `BTreeSet<T>` |
| `T or none` | `Option<T>` |
| `any`, or several types | `Value` |
| no result | `()` |

`BTreeMap` and `BTreeSet` keep their keys sorted, so a map that comes back from Rust is in the order of its keys.

`Value` is an enum for values that can be anything: `None`, `Boolean`, `Int`, `Float`, `Text`, `List`, `Map` and `Set`. A plain `list` is a `Vec<Value>`. `Value::from(x)` makes one from a number, text, boolean, `Vec` or `Option`.

```xe
rust fun describe(value: any) -> text:
    match value {
        Value::Int(number) => format!("the number {number}"),
        Value::List(items) => format!("{} items", items.len()),
        other => format!("{other:?}"),
    }

print(describe(3), describe(["a", "b"]))
```

```text
the number 3 2 items
```

The function works on its own copy, so changing a list in Rust does not change the list in XE. Return the new one instead. Structs, enums and functions cannot be passed.

## Errors

`?` works in every `rust fun`. An error becomes an XE error that `try` can catch:

```xe
rust fun parsed(input: text) -> int:
    input.trim().parse::<i64>()?

try:
    print(parsed("12 apples"))
catch problem:
    print("not a number:", problem)
```

```text
not a number: invalid digit found in string
```

To stop with your own message, write `return Err("the list is empty".into());`. Because of `?`, leaving the function early needs `Ok` around the value: `return Ok(0);`. A panic, such as an index out of range, becomes an XE error too.

::: tip
XE stops when a whole number gets too big, but Rust code in an optimized program wraps around to a negative number instead. Where that can happen, use `checked_add` and `checked_mul`: `n.checked_add(1).ok_or("too big")?`.
:::

When the Rust compiler finds a mistake, the message shows the line in your `.xe` file:

```text
Error in the Rust code:
error[E0308]: mismatched types
 --> main.xe:3:5
  |
3 |     n + 1
  |     ^^^^^ expected `String`, found `i64`
```

These mistakes show up when you build the program. The editor does not check the Rust lines while you type.

## Shared Rust code

A `rust:` block holds Rust code that is not a function for XE: `use` lines, constants, helper functions and types. Every `rust fun` in the same file can use it.

```xe
rust:
    use std::sync::atomic::{AtomicI64, Ordering};

    static NEXT: AtomicI64 = AtomicI64::new(1);

rust fun next_id() -> int:
    NEXT.fetch_add(1, Ordering::Relaxed)

print(next_id(), next_id(), next_id())
```

```text
1 2 3
```

A `rust fun` can also call another one from the same file. The call gives a `Result`, so add a `?`: `next_id()?`.

## Libraries from crates.io

Libraries need a project with an `xe.toml`, which [`xe new`](/reference/cli#new) makes. List them under `[rust]`:

```toml
[project]
name = "finder"

[rust]
regex = "1"
rand = "0.10"
```

Then use them in any `rust fun` of the project:

```xe
rust fun find_all(pattern: text, input: text) -> list[text]:
    let pattern = regex::Regex::new(&pattern)?;
    pattern.find_iter(&input).map(|found| found.as_str().to_string()).collect()

rust fun random_between(low: int, high: int) -> int:
    rand::random_range(low..=high)

print(find_all("[0-9]+", "a1 b22"))
```

Some libraries have features to turn on or off:

```toml
[rust]
image = { version = "0.25", default-features = false, features = ["png"] }
```

- The first build downloads and compiles the libraries, so it needs an internet connection and can take from a few seconds to a minute or two. Later builds only compile your own code.
- XE writes the exact versions to `xe.lock`. Keep that file with your project, in Git for example, so that everyone builds with the same versions. Delete it to get the newest versions that `xe.toml` allows.
- A library can run its own code while it is being built, and it has the same rights as your program when it runs. Use libraries you trust.

The folder [`examples/libraries`](https://github.com/V8V88V8V88/XE/tree/main/examples/libraries) has three files you can copy into a project: `randoms.xe` for random numbers, `images.xe` to resize pictures and `sqlite.xe` for SQLite databases. Each one needs its library in `[rust]`, so copy that line from the example's `xe.toml` too. With `sqlite.xe` and the `rusqlite` line in the project, the program itself is plain XE:

```xe
import sqlite

db = sqlite.open("books.db")
sqlite.run(db, "create table if not exists books (title text, year int)")
sqlite.run(db, "insert into books values (?, ?)", ["Dune", 1965])
for row in sqlite.query(db, "select * from books where year > ?", [1900]):
    print(row["title"], row["year"])
sqlite.close(db)
```

## C functions

`c fun` names a function of a C library. It has no body:

```xe
c fun abs(n: int) -> int
c fun strlen(s: text) -> size

print(abs(-5), strlen("hello"))
```

```text
5 5
```

The types are C types, so copy them from the header file:

| In `c fun` | In C | In XE |
| :--- | :--- | :--- |
| `int`, `uint`, `short`, `ushort`, `long`, `ulong`, `longlong` | `int`, `unsigned int`, ... | `int` |
| `size` | `size_t` | `int` |
| `int8` to `int64`, `uint8` to `uint64` | `int8_t`, ... | `int` |
| `float`, `double` | `float`, `double` | `float` |
| `boolean` | `bool` | `boolean` |
| `text` | `const char *` | `text` |
| `text or none` | `const char *` that can be `NULL` | `text or none` |

A number that does not fit in the C type is an error, as is text with a zero byte inside.

Functions of the C library itself work right away. For others, name the library in `xe.toml`, and its folder if the system does not know it:

```toml
[c]
libraries = ["tiny"]
folders = ["lib"]
```

Pointers, structs and callbacks do not work with `c fun`. Write a `rust fun` for those, and call the C function from there.

::: warning
XE cannot check a `c fun` against the library. A wrong type, or a function that writes into the text it gets, can crash the program or damage its memory. The same goes for `unsafe` code in a `rust fun`. Everything else in XE stays protected from such mistakes.
:::
