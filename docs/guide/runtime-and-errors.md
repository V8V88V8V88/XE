# Runtime Behavior and Errors

XE is intentionally strict about invalid operations. Earlier versions used silent fallbacks in a few places, but the current language runtime stops with explicit errors instead.

## Two error categories

You will usually see one of two kinds of failures:

1. compiler errors
2. runtime errors

Compiler errors happen before code generation succeeds.

Runtime errors happen when the compiled program runs and reaches an invalid operation.

## Compiler errors

Compiler errors include:

- undefined variables
- undefined functions
- wrong argument counts
- missing modules
- missing imported names
- circular imports
- invalid indentation
- `break` outside loops
- `continue` outside loops
- `return` outside functions
- reading a local variable that might not be assigned yet
- type mismatches the compiler can prove, such as `5 + "a" * 2`

The compiler prints:

- the file, line and column
- the source line
- a caret pointing at the location

Example shape:

```text
Error in /path/to/app.xe at line 1, column 7: undefined variable 'name'
print(name)
      ^
```

When a program has several mistakes, `xe run`, `xe compile` and `xe test` show up to 10 of
them at once, so you can fix them together. A name that is wrong in several places is shown
once, with the other lines listed below it:

```text
Error in /path/to/app.xe at line 1, column 7: undefined variable 'cuont'
print(cuont)
      ^
Also on lines 4 and 9

Error in /path/to/app.xe at line 6, column 7: operator '-' is not defined for text and number
print("a" - 1)
      ^

2 errors found
```

Some mistakes have to be fixed before the compiler can look any further, such as a syntax
error or an import that can't be found. Those are shown on their own.

## Runtime errors

Runtime errors currently cover cases like:

- division by zero
- modulo by zero
- invalid `convert(...)` operations
- invalid `length(...)` usage
- invalid index access
- invalid `repeat` counts
- iterating with `for` over unsupported values
- comparing values that cannot be ordered, such as a number and text
- reading a module-level variable before it has been assigned
- calling `error("message")`

Example:

```xe
print(convert("abc", "number"))
```

That stops with a runtime error instead of silently producing `0`. The message says where it happened:

```text
Runtime error in /path/to/app.xe at line 1: cannot convert text 'abc' to number
    print(convert("abc", "number"))
```

## Handling errors with `try` / `catch`

```xe
fun parse_number(text):
    try:
        return convert(text, "number")
    catch err:
        print("not a number:", err)
        return 0

print(parse_number("42"), parse_number("abc"))
```

The name after `catch` is optional and receives the error message as text. `return`, `break` and `continue` work inside both blocks.

Add a `finally:` block for code that must run however the `try` ends. If an error is not caught, it is reported with its original line after the `finally` block has run.

## Error kinds

Every runtime error has a kind. Name a kind after `catch` to handle only that kind of error, and add `as name` to get the message. A `try` can have several `catch` blocks. They are checked in order, and the first one that matches runs:

```xe
fun price_of(prices, item):
    try:
        return prices[item] / prices["units"]
    catch KeyError as err:
        print("missing:", err)
    catch ZeroDivisionError:
        print("no units")
    return 0

prices = {"apple": 3, "units": 0}
print(price_of(prices, "pear"))
print(price_of(prices, "apple"))
```

If no `catch` matches, the error goes on to the next `try` around it, or stops the program. A `catch` with no kind catches everything, so it has to be the last one.

| Kind | Raised when |
| --- | --- |
| `ValueError` | a value has the right type but cannot be used, like `convert("abc", "number")` or `sqrt(-1)` |
| `TypeError` | a value has the wrong type, like `sorted([1, "a"])`, or a function gets the wrong arguments |
| `IndexError` | a list index is out of range, or `pop()` is called on an empty list |
| `KeyError` | a map has no such key, or `remove()` cannot find an item in a set |
| `AttributeError` | a struct has no such field |
| `ZeroDivisionError` | dividing by zero, or taking a remainder by zero |
| `OverflowError` | a whole number does not fit in 64 bits, or a result is too large |
| `IOError` | reading or writing files, running programs, or networking fails |
| `AssertionError` | `assert` fails |
| `NameError` | a variable is read before it is assigned |
| `Error` | matches every kind |

`error()` takes an optional kind as its second argument, so your own errors can be caught by kind too. A kind is a name that starts with a capital letter:

```xe
fun find_user(id):
    error(f"no user {id}", "NotFound")

try:
    find_user(7)
catch NotFound as err:
    print(err)
```

## Indexing rules

Index access works on lists and text, and on maps by key:

```xe
items = [10, 20]
print(items[1], items[-1])
print("XE"[0])
```

Rules:

- the index must be a whole number
- negative indexes count from the end: `items[-1]` is the last item
- out-of-bounds access is a runtime error; slices such as `items[1:10]` are clamped instead

## Conversion rules and failure cases

`convert(...)` is intentionally narrow.

Examples that work:

```xe
print(convert("42", "number"))
print(convert(1, "boolean"))
print(convert(true, "text"))
```

Examples that fail:

```xe
print(convert("abc", "number"))
print(convert([1, 2], "number"))
```

## Current limitations worth knowing

- no `async` functions; networking calls block the [task](/guide/concurrency) that makes them until they finish
- enums must be defined at the top level of a module

Knowing these limits makes it easier to write correct XE programs and to explain the language honestly.

## Debugging advice

When something goes wrong:

1. run it with the [debugger](/guide/debugging), which pauses at the line that failed and shows the variables
2. reduce the program to the smallest failing example
3. check scope first: a name assigned anywhere in a function is local to it unless declared `global` (or `nonlocal` in a nested function)
4. check whether a conversion or index access is failing at runtime

## Next steps

- Revisit [Language Basics](/guide/language-basics) for a quicker overview
- Use [Examples](/guide/examples) for runnable programs
