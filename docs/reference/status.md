# Project Status

XE is in **pre-alpha** (v0.3.9). While the compiler is stable enough for experimentation and learning, it is not yet intended for production use.

## Current Capabilities

The compiler provides a complete pipeline from `.xe` source to a native binary, using the Rust toolchain as its backend.

*   **Native Execution**: XE translates source code into Rust, which is then compiled into a standalone executable. Programs run directly on host hardware without the overhead of an interpreter.
*   **Indentation-Based Syntax**: Uses Python-style indentation for block structure, focusing on readability and a compact code footprint.
*   **Type Inference**: Numbers, text and booleans with known types, including function parameters and return values, compile to native Rust values (64-bit integers, floats, text and `bool`). Values whose type can vary are stored dynamically and checked at runtime.
*   **Module System**: Projects can be organized across multiple files using `import` and `from ... import`. The compiler resolves the dependency graph and links all modules into a single binary.
*   **Scoped State**: Functions can read their parameters, local variables, and module-level globals, and assign to globals declared with `global`.
*   **Standard Control Flow**: `if/elif/else`, `while`, `for` (over lists, text, maps and `range`), `repeat N times`, and `try/catch` error handling.
*   **Functions as Values**: Functions can be passed around and returned, and `lambda` creates anonymous functions.
*   **Developer Interface**: The `xe` CLI manages the full workflow: `xe run` for rapid testing, `xe compile` for optimized builds, and `xe install` to manage the environment.

## New in v0.3.9

*   **Types for items**: `scores: list[int]`, `names: set[text]` and `ages: map[text, int]` say what a list, set or map holds. XE then knows what comes out of it, so it can show more mistakes before the program runs. Loops over a typed list can also run faster. See [types for items](../guide/types-and-values.md#types-for-items).
*   **Projects**: `xe new hello` makes a folder with an `xe.toml` and a first program. Inside it, `xe run`, `xe test` and `xe compile` work without a file name. See the [`new` command](cli.md#new).
*   **Faster first build**: XE now leaves out most of the built-in functions a program does not use. A small program builds about 20% faster than in v0.3.8.
*   **Faster lists of booleans**: a long list of `true` and `false`, such as `[true] * n`, now takes one byte per item. A prime sieve over 10 million numbers runs almost 3 times faster than in v0.3.8.
*   **Faster text**: comparing two texts with `==` is about twice as fast in a simple loop, and maps with text keys are up to 1.5 times faster.
*   **Clearer indentation errors**: the message says what is wrong with the line and how to fix it, also when a block is written with `{`.
*   **Change: tabs mixed with spaces**: a block that uses tabs on one line and spaces on another is now an error. `xe fmt` repairs the file.

## New in v0.3.8

Merry XEMas! 🎄

*   **A debugger**: click next to a line in VS Code and press <kbd>F5</kbd> to pause there, look at the variables and go on one line at a time. `xe debug` does the same in the terminal. When the main program fails, the debugger stops at the line that failed with every variable still there. See [debugging](../guide/debugging.md).
*   **Tasks and channels**: `parallel(f, items)` runs a function on many items at once and uses every processor core. `spawn` and `wait` start a single task and get its result, and channels pass values between tasks. Each task works on its own copy of the data, so tasks cannot change each other's variables. A program whose tasks all wait for each other stops with a `DeadlockError` instead of hanging. See [concurrency](../guide/concurrency.md).
*   **HTTP server**: `http_serve(8080, {"GET /hello/{name}": greet})` answers web requests. Functions get the path, query, headers, form fields and body, and return text, a list or map to send as JSON, or a map with a `status` to set the headers or send a file. `html_escape` makes text safe to put into a page. See [HTTP server](standard-library.md#http-server).
*   **Type annotations**: `x: int = 5` and `fun area(w: int, h: int) -> int` say what a variable, parameter, result or struct field must be. They are optional. Mistakes the compiler can see are shown before the program runs, and the rest stop it with a `TypeError`. A value that may be `none`, such as `int or none`, has to be checked before it is used. See [writing types](../guide/types-and-values.md#writing-types).
*   **Faster lists and structs**: a list of numbers now stores plain numbers. Loops that work on lists run up to 3 times faster than in v0.3.7, and a list of a million numbers takes 10 MB of memory instead of 60 MB. Struct fields are read and changed without copying them, which makes code that uses them up to 3 times faster. Loops that only calculate with whole numbers can run 4 to 5 times faster. See the [benchmarks](../guide/benchmarks.md).
*   **Faster list keys**: maps and sets with keys such as `[x, y]`, common in grid puzzles, are about 3 times faster.
*   **Local time**: `date`, `format_date` and `timestamp` take a time zone as their last argument: `"local"`, `"UTC"` or an offset such as `"+05:30"`. `%z` prints the offset. See [time and dates](standard-library.md#time-and-dates).
*   **More platforms**: XE now has builds for Linux on ARM64, such as a Raspberry Pi or an ARM server, and on 64-bit RISC-V. The Windows version is now tested on Windows 11 on ARM too, where it runs through emulation.
*   **Shorter download names**: release files are now called `xe-x86_64-linux.tar.gz`, `xe-x86_64-windows.zip` and `xe-x86_64-freebsd.tar.gz`. `xe update` in older versions finds them too.
*   **Fix: `//` with decimals**: when a division came out just below a whole number, `//` could round it up, so `7 // 0.1` gave 70. It is 69 now, because `0.1` is stored as slightly more than one tenth.
*   **Fix: stopping `xe run`**: on Linux, macOS and FreeBSD, stopping `xe run` from another program now stops the XE program too. Before, a server could keep running and hold its port.
*   **New names**: `spawn`, `wait`, `parallel`, `channel`, `send`, `receive`, `close`, `http_serve` and `html_escape` are now built-in functions. A program that defines a function or variable with one of these names keeps working and uses its own.

## New in v0.3.7

*   **A language server**: `xe lsp` lets editors underline mistakes as you edit, most of them at once, before you save or run anything, and warn about unused variables and imports. Hover shows types, and you get completion that fills in parameters and adds imports, parameter hints, go to definition, find references, rename across files, quick fixes for misspelled names and missing imports, type hints, an outline, workspace symbol search and formatting with `xe fmt`. The VS Code extension uses it and adds a button to run a file's tests, and Neovim needs a few lines of setup. See [editor support](../guide/editor-support.md).
*   **Every mistake at once**: `xe run`, `xe compile` and `xe test` used to stop at the first mistake in a program. Now they show up to 10 together, and a misspelled name is shown once with the other lines it is on. A syntax error or a missing import is still shown on its own. See [compiler errors](../guide/runtime-and-errors.md#compiler-errors).
*   **Faster struct fields**: reading or changing a field, as in `p.x = p.x + 1`, goes straight to its place in the struct instead of searching for it by name, and creating a struct no longer copies its field names.
*   **Set literals and comprehensions**: `{1, 2, 3}` makes a set, and `{n * n for n in numbers}` builds one from a loop. `{}` is still an empty map, so an empty set is `set()`. See [sets](../guide/types-and-values.md#sets).
*   **Easier Windows install**: download `xe.exe` and double-click it, or paste one line into PowerShell. Both put XE on your `PATH`, and `xe setup` installs a version of Rust that needs no Visual C++. See [installing on Windows](../guide/getting-started.md#windows-install).

## New in v0.3.6

*   **Command-line flags**: `opts, files = flags({"count": 1, "verbose": false})` reads `--count 3` and `--verbose` from the command line, and gives back the other arguments in order. The type of each default decides how its flag is read, and `--help` lists every flag. See [command-line flags](standard-library.md#command-line-flags).
*   **CSV**: `from_csv(text)` reads CSV into lists of text, and `from_csv(text, true)` gives each row as a map keyed by the header. `to_csv(rows)` writes lists or maps back, quoting fields only where needed. See [CSV](standard-library.md#csv).
*   **Nested structs**: A struct can be defined inside another struct and used as `Invoice.Item(...)`, or inside a function that needs a type of its own. They compile to ordinary structs, so they cost nothing at runtime. See [nested structs](language.md#nested-structs).
*   **Logging**: `log_info`, `log_warn`, `log_error` and `log_debug` write timestamped lines to standard error, `log_level` hides the quieter ones, and `log_to` sends them to a file. See [logging](standard-library.md#logging).
*   **Faster top-level variables**: a number, text or boolean variable at the top of a file now keeps its type when functions read or change it, so a loop that updates a counter through `global` runs several times faster than before. Variables inside functions are still the fastest place to keep a value that changes often.
*   **Examples and benchmarks**: two command-line tools, a CSV sales report and a log summary, show flags, CSV and logging working together. See [examples](../guide/examples.md#command-line-tools). A new [benchmarks](../guide/benchmarks.md) page times XE and Python on the same programs, with a script to run them yourself.
*   **Editor support**: the VS Code extension now highlights every built-in function, including the new ones and the fraction functions from v0.3.5.
*   **Faster list indexing**: reading or changing a list item by number, as in `marks[j] = false`, skips the general lookup and goes straight to the item. A prime sieve over 10 million numbers runs more than twice as fast as in v0.3.5.

## New in v0.3.5

*   **Exact fractions**: `fraction(1, 3)` is exactly one third, so `fraction(1, 3) * 3 == 1`. Fractions stay exact through `+`, `-`, `*`, `/`, `//`, `%` and `**`, compare exactly with other numbers, and work as map keys. `numerator` and `denominator` give their parts. See [exact fractions](../guide/types-and-values.md#exact-fractions).
*   **Error kinds**: Every runtime error now has a kind, such as `KeyError`, `ValueError` or `IOError`. `catch KeyError as err:` handles only that kind, and a `try` can have several `catch` blocks. `error(message, kind)` raises your own kind of error. See [error kinds](../guide/runtime-and-errors.md#error-kinds). Change: a name after `catch` that starts with a capital letter is now an error kind, so write `catch err:` or `catch Error as err:` to get the message.
*   **Faster `for` loops over lists**: A `for` loop over a list or text no longer copies it first. A loop that stops early over a long list is much faster. Change: like Python, a loop now sees items appended to the list while it runs, and removing an item skips the one after it.

### Fixed in v0.3.5

*   `xe update` no longer stops for 30 seconds and fails when one of GitHub's download servers cannot be reached from your network. It now gives each server a few seconds and moves on to the next, says when it is downloading the signature, and tells you to check your connection if every server fails.
*   The install script now points to `xe setup` after installing, and says so when it cannot find `rustc` on your PATH.

## New in v0.3.4

*   **`xe setup`**: Checks that the Rust toolchain is ready before your first build. When Rust is missing, it installs it with rustup, and when it is older than 1.100, it offers `rustup update stable`. It then builds a small test program, so a missing C linker is reported together with the command that installs one. `-y` answers yes to every question.
*   **Clearer `xe update` output**: `xe update` now shows the current and latest version, and says when the release signature and checksum have been verified. Before, it printed status lines from the update library that talked about "exe" files on every platform.
*   **Booleans in arithmetic**: `true` counts as 1 and `false` as 0 in `+`, `-`, `*`, `/`, `//`, `%` and `**`, and in `sum()`. `count += x == 0` adds one for each match, and `sum(n > 2 for n in items)` counts the items above 2. Joined with text, a boolean is still written as `true` or `false`.
*   **`xe fmt`**: Formats `.xe` files: 4-space indentation, no trailing spaces, at most two blank lines in a row. Comments and strings are kept as written. `xe fmt --check` lists the files that need it, for CI.
*   **Any number of arguments**: `fun total(*numbers)` and `fun greet(greeting, *names)` collect extra arguments into a list.
*   **Nested unpacking**: `for i, [r, c] in enumerate(points)`, `[r * c for i, (r, c) in pairs]` and `a, [b, c] = 1, [2, 3]` unpack items that are themselves lists, to any depth.
*   **`permutations`, `combinations` and `product`**: Every ordering, selection or pairing of items as a list of lists, in the same order as Python's `itertools`. They stop with an error instead of building more than 10 million lists. Programs that already use these names keep working.
*   **Change: a test block has to finish to pass**: `xe test` used to count a test block as passed if the program exited with status 0, even when an `exit(0)` at the top level ended the program before the block ran. Now the block has to run to its end. A block that exits early fails with a note saying so.
*   **Change: enums and structs from different modules stay apart**: Two modules that each define `enum E` with a variant `A` used to produce values that were equal and shared one map key. Now `a.E.A == b.E.A` is false, and the two are separate keys. The same goes for structs with the same name, and for `match` patterns.

### Fixed in v0.3.4

*   A nested function that calls itself by name no longer leaks memory each time the function around it runs.
*   `main()` now runs after the top-level code unless it actually ran. Before, `if false: main()`, or a loop variable named `main`, kept it from running.
*   A `global` declared inside a test block no longer breaks an import of the same name under `xe run`.
*   `xe setup` explains when the Rust compiler that runs first is not managed by rustup, so `rustup update` cannot update it.
*   `enum`, `match` and `test` blocks after `:` or `;` on one line are now rejected, as other blocks are.
*   `nonlocal` no longer accepts a loop variable after its loop has ended.
*   The error for a regex argument that looks like a pattern now says how to pass literal text.
*   Error messages show undefined names exactly as they were written.

## New in v0.3.3

*   **Breaking: lambdas use variables by reference**: A lambda now sees later changes to the variables it uses, as in Python. Before, it kept a copy of their values from when it was created. Each iteration of a `for` loop still gets its own loop variable, so lambdas made in a loop keep that iteration's value.
*   **Breaking: new reserved words**: `const`, `finally` and `nonlocal` are now keywords, so they can no longer be used as variable or function names. `enum`, `match`, `case` and `test` stay ordinary names.
*   **Nested Functions and Closures**: Functions can be defined inside functions. Nested functions and lambdas use the variables around them by reference, and `nonlocal` lets them assign those variables.
*   **`main()` Entry Point**: When the file given to `xe run` or `xe compile` defines `fun main()`, it is called after the file's top-level code. Importing a file never calls its `main()`, so a solution can be imported by its tests without reading its input or printing its answers. A file that already calls `main()` itself runs it only once.
*   **Test Blocks**: `test "name":` followed by an indented block is a test, so code and its tests can live in one file. `xe test` finds test blocks in every `.xe` file and runs each block on its own, so one failure does not hide the others; `xe run` and `xe compile` leave them out. `test` stays an ordinary name everywhere else.
*   **Slices with a Step**: `items[::2]`, `items[::-1]` and `"hello"[::-1]`, with Python's rules for negative steps.
*   **Faster Top-Level Code**: A top-level variable that no function uses is now a native local, so a loop at the top level of a script runs as fast as the same loop in a function. Adding `i % 7` to a total 30 million times went from 0.17 s to 0.05 s. Variables that functions read or assign are stored as before.
*   **Multi-Line Text**: Text in triple quotes (`"""..."""`) can span lines, and so can triple-quoted f-strings.
*   **`finally`**: A `finally:` block runs however a `try` ends, including on `return`, `break`, `continue` and uncaught errors. `catch` is optional when `finally` is present.
*   **Constants**: `const MAX = 10` at the top level of a module; assigning to it again anywhere is a compile error.
*   **One-Line Blocks**: `if x > 0: print(x)`, `fun square(x): return x * x`, and `;` to separate statements on one line.
*   **Enums**: `enum Shape:` with plain variants (`Color.Red`) and variants with fields (`Shape.Circle(radius)`), methods and keyword construction. Plain variants can be map keys and set items.
*   **Pattern Matching**: `match` / `case` with literal, capture, wildcard, dotted-value, enum variant, struct and list patterns (`[first, *rest]`), alternatives (`1 | 2`) and `if` guards. `match`, `case` and `enum` stay ordinary names everywhere else.
*   **List Built-ins**: `list(items)` makes a list from a list, set, text or map, and `index_of(list, item)` returns the position of an item, or -1.
*   **Chained Comparisons**: `0 <= r < n` checks both bounds, evaluating `r` once and stopping at the first comparison that is false. `<`, `>`, `<=` and `>=` chain; `==`, `!=`, `in` and `not in` do not.
*   **Bitwise Operators**: `&`, `|`, `^`, `<<`, `>>` and `~` on whole numbers, and `&=`, `|=`, `^=`, `<<=` and `>>=`. A `<<` that overflows 64 bits is an error instead of a wrong answer.
*   **Math Built-ins**: `pow(a, b, mod)`, `divmod`, `isqrt`, `hex`, `oct`, `bin`, `log`, `exp`, `sin`, `cos` and the constant `pi`. Programs that already use these names for their own variables, functions, parameters or fields keep working.
*   **Map and Set Built-ins**: `setdefault(map, key, default)`, and `sum()` of a set.
*   **Regex Argument Order**: A regex call whose first argument is a literal that is clearly a pattern (with `\\d`, `\\w`, `\\s`, `(?i)`, `.*`, `[a-z]+` and the like), as in `regex_find_all("\\d+", line)`, is now a compile error that shows the right order.

## New in v0.3.2

*   **Breaking: exact float equality**: `==` and `!=` compare numbers exactly, the same way map keys and sets do, so `0.1 + 0.2 == 0.3` is now `false` (as in Python, Go and Rust) and different large floats are no longer called equal. Compare float results with `abs(a - b) < 1e-9`.
*   **Tests**: `xe test` runs every `*_test.xe` file, and `assert` and `assert_equal` stop a program with a clear message when a check fails.
*   **Hashing and Encoding**: `sha256`, `sha384`, `md5`, `base64_encode` and `base64_decode`, for text or lists of bytes.
*   **Secure Random**: `secure_random()` and `random_bytes(n)` read the operating system's secure random source. `random()` stays a fast generator for games and simulations, and is now seeded from the operating system too.
*   **Signed Releases**: Releases are signed with minisign. `xe update` installs only a release whose signature and checksum match, and the install script checks the checksum, and the signature when minisign is installed.
*   **Safer Builds and Requests**: Build and run directories and the build cache are private to the current user, `https` requests through `curl` need TLS 1.2 or newer, and the docs warn about command injection with `shell()`.

## New in v0.3.1

*   **Exact Integers**: Whole numbers are 64-bit integers, so `2 ** 53 + 1` is exact and overflow is an error instead of a wrong answer. Integer parameters and results compile to native `i64`, and `%` and `//` on integers no longer go through floats. Number literals can be written as `1e5`, `0x1F`, `0b101` and `1_000_000`.
*   **Sets and Grid Keys**: `set()`, `add`, `union`, `intersection` and `difference`, and lists as map keys and set items, so `seen[[x, y]] = true` works. Maps and sets hash with a seeded fast hash that switches to SipHash when keys collide on purpose.
*   **Sorting**: `sort()` compares lists item by item and takes a key (`sort(items, key = lambda p: p[1])`); `sorted()` returns a new list; `min()` and `max()` take a key too, and `max("abc")` is `"c"`.
*   **Heap and Queues**: `heap_push` and `heap_pop` use a list as a priority queue, and `pop(list, 0)` takes constant time, so BFS and Dijkstra need no extra types. 200,000 `pop(q, 0)` calls went from 28 s to under 0.1 s.
*   **Fast Text**: `s[i]`, slices and `length(s)` take constant time, even for non-ASCII text. Indexing every character of a 200,000-character text went from 0.86 s (5.4 s with one non-ASCII character) to 0.08 s. Short text is stored without allocation, and passing text around no longer copies it.
*   **More Built-ins**: `[0] * n` and `"ab" * 3`, `get(map, key, default)`, `any`, `all`, `gcd` and `lcm`.
*   **Rust 1.100**: Building XE needs Rust 1.100 or newer.

## New in v0.3.0

*   **f-strings**: `f"Hello {name}, total {a + b}"` builds text from expressions, and `f"{price:,.2f}"` formats values with Python-style format specifications.
*   **Standard Library**: Environment variables, subprocesses (`run`, `shell`), time and UTC dates, directories and binary files, path helpers, JSON (`to_json`, `from_json`), HTTP and HTTPS requests, TCP sockets, regular expressions, `format`, `ord`/`chr`, padding, `stderr` output and end-of-input detection with `read_line`. A program only includes the parts of the runtime it uses. See the [Standard Library](/reference/standard-library).
*   **String Escapes**: `\xHH`, `\uHHHH`, `\0` and `\'` work in text, and an unknown escape such as `\q` is a compile error instead of being silently changed.
*   **Struct Methods**: Functions defined inside a `struct` are methods (`p.move(1)`). Calls on values known to be structs compile to direct native calls. Struct fields can have default values.
*   **Default and Keyword Arguments**: `fun greet(name, greeting = "Hello")` and `greet(greeting = "Hi", name = "Ada")`, for functions, methods, struct constructors and function values.
*   **Unpacking**: `a, b = b, a`, `return x, y`, `for key, value in items(m):`, and the new `items`, `enumerate` and `zip` built-ins.
*   **Conditional Expressions**: `"adult" if age >= 18 else "minor"`.
*   **Comprehensions**: `[x * x for x in xs if x > 0]`, `{k: v for k, v in items(m)}` and `sum(x for x in xs)`.

## New in v0.2.1

*   **Faster Text and Maps**: Building text with `s = s + x` appends in place, indexing and slicing ASCII text no longer copies it, and `remove()` on a map no longer slows down with its size. Each of these went from seconds to under 0.1 s on 40,000 to 200,000 items.
*   **Longer Expressions**: Flat expressions such as long `+` chains and method chains are no longer rejected as "nested too deeply", and nesting can go up to 1000 levels.
*   **Fixes**: Number literals too large for a number are a compile error instead of a Rust error; a `\` before a line break in text is reported as an unterminated string; `input()` keeps leading and trailing spaces and only removes the line break; `xe run` only clears its own files from the cache directory.
*   **Rust 2024**: XE and the programs it generates use the Rust 2024 edition.
*   **VS Code Extension**: The XE Lang extension adds syntax highlighting and snippets for `.xe` files.
*   **More Fixes**: Imports through symlinked files work, comparing lists or maps that contain themselves no longer overflows the stack, and deeply nested expressions give a clear error instead of crashing.
*   **Website**: Redesigned home page and docs, with XE syntax highlighting, a FAQ page, and Editor Support and Contributing pages.

## New in v0.2.0

*   **Python-style Values and Scope**: Lists, maps and structs are shared references; variables assigned inside `if`/loop blocks stay visible after them; reading a variable that might not be assigned is a compile error.
*   **Faster Programs**: Variable reads no longer copy lists, function parameters and return values get native types when calls agree, and `for i in range(n)` is a native loop. Summing a 20,000-item list by index went from 7.6 s to under 0.01 s, and `fib(32)` from 0.17 s to 0.013 s.
*   **New Syntax**: `none`, `pass`, `try`/`catch`, `lambda`, `+=` and friends, `**`, `//`, `in` / `not in`, slicing (`items[1:3]`), negative indexes, method-call syntax (`items.append(4)`), and `import module as name`.
*   **Namespaced Imports**: `import m` binds `m`; use `m.name`. (`from m import name` is unchanged.)
*   **Built-ins**: `range`, text functions (`upper`, `lower`, `trim`, `replace`, `find`, ...), math functions (`abs`, `round`, `sqrt`, `min`, `max`, `sum`, ...), `sort`, `reverse`, `insert`, `remove`, `copy`, `random`, `args`, `exit`, file I/O and `error`.
*   **Better Maps**: Keys can be numbers, text or booleans, and maps keep insertion order.
*   **Clearer Errors**: Runtime errors show the file, line and source line; syntax errors show the source line; internal names no longer appear in messages. `not` now binds like in Python (`not a == b`), conditions accept any value, and comparisons work on text.
*   **CLI**: `xe run` caches compiled programs (a repeat run takes milliseconds) and passes extra arguments to the program. XE now asks before installing Rust or editing your shell profile.

## New in v0.1.5

*   **`global` Keyword**: Functions can assign to module-level variables with `global name`. Reading a name before assigning it in the same function is now a clear compile error.
*   **Reliable Globals**: Functions always see the current value of globals, and changes made inside functions (including `append`) are kept.
*   **`none` Return Value**: Functions that return no value now give `none` instead of `0`.
*   **Nested Assignment**: `grid[0][1] = 5`, `p.pos.x = 1` and `append(grid[0], x)` update the original data.
*   **Fewer Rust Errors**: Several cases where valid XE code produced Rust compile errors are fixed, such as reassigning parameters and variables named like Rust keywords.
*   **Text & Number Fixes**: `length()` counts characters instead of bytes, and very large numbers print correctly.
*   **FreeBSD Builds**: Prebuilt FreeBSD binaries and installer support. Building XE no longer needs OpenSSL.

## New in v0.1.4

*   **List Equality & Robust Comparisons**: Full deep comparison support for lists (`==` / `!=`) via `xe_eq`.
*   **String & List Indexing**: Correct typed unwrapping for indexed expressions (`.as_string()`, `.as_f64()`, etc.).
*   **Nested List Iteration**: Full support for iterating over 2D and nested lists in `for` loops.
*   **Graceful Bounds Checking**: Native list indexing bounds check reporting clean runtime errors instead of panics.
*   **AST Scoping & Variable Shadowing**: Robust multi-depth scope management ensuring local loop variables and function parameters shadow module-level symbols properly.
*   **Safe Intermediate Compilation**: Temporary files in `compile -o` are safely generated in OS temp directories.

## Current Limitations

The following areas are currently under development or not yet implemented:

*   **Nested Definitions**: Enums must be defined at the top level of a module, and a struct defined inside a function cannot use that function's variables.
*   **Standard Library**: Dates can be in UTC, the local time zone or a fixed offset, but not in named zones such as `Europe/Paris`. `https` requests need the system `curl` program, and there is no SQLite or compression yet. Hashing is limited to SHA-256, SHA-384 and MD5, with no encryption or signatures.
