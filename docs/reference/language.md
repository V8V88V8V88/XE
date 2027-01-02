# Language Reference

For a complete list of reserved words, see the [Keyword Reference](/guide/keywords).

## Data types

| Type | Example | Notes |
| --- | --- | --- |
| `number` | `42`, `0xFF`, `3.14`, `1e5` | A 64-bit integer or a 64-bit float; see [Numbers](#numbers) |
| `text` | `"hello"` | Immutable text; indexing and `length` count characters |
| `boolean` | `true`, `false` | |
| `none` | `none` | The absence of a value |
| `list` | `[1, 2, 3]` | Ordered, mutable, zero-based; negative indexes count from the end |
| `map` | `{"a": 1, 2: "b"}` | Keys are numbers, text, booleans or lists of these; keeps insertion order |
| `set` | `set([1, 2])` | Each item once, keeps insertion order; items follow the map key rules |
| `struct` | `Point(1, 2)` | User-defined records with named fields |
| `enum` | `Color.Red`, `Shape.Circle(2)` | One of a fixed set of variants, optionally with fields |
| `function` | `double`, `lambda x: x * 2` | Functions are values |

### Numbers

A number is either a 64-bit integer or a 64-bit float, and `type()` calls both
`"number"`.

- A literal without `.` or an exponent is an integer: `42`, `-7`, `1_000_000`, `0xFF`,
  `0o17`, `0b101`. A literal with one is a float: `3.14`, `2.0`, `1e5`, `2.5e-3`.
  Underscores may separate digits.
- Integer math is exact: `2 ** 53 + 1` is `9007199254740993`. A result that does not
  fit in 64 bits is a runtime error, and an integer literal that does not fit is a
  compile error.
  Use a float for approximate math with huge numbers: `2.0 ** 100`.
- `+`, `-`, `*`, `//`, `%` and `**` on integers give integers (a negative exponent gives
  a float). `/` gives an integer when the division is exact (`10 / 5` is `2`) and a float
  otherwise (`7 / 2` is `3.5`). Anything involving a float gives a float.
- `length`, `count`, `find`, `ord`, `parse_int`, `range`, `floor`, `ceil` and `round(x)`
  give integers; `round(x, digits)`, `sqrt`, `time`, `clock` and `random` give floats.
- A whole float and the equal integer are the same map key: `m[3]` and `m[3.0]` are one
  entry.

### Shared values

Lists, maps, sets, structs and functions are **shared references**, as in Python. Assigning
one or passing it to a function does not copy it:

```xe
fun fill(items):
    append(items, 99)

a = [1]
b = a
fill(b)
print(a) # [1, 99]
```

Use `copy(value)` for a shallow copy.

### Types and performance

XE infers types. Numbers, text and booleans whose types are known are compiled to
native Rust values (`i64` for integers, `String`, `bool`), including function parameters and return
values when every call agrees on the type. Values whose type can vary are stored
dynamically and checked at runtime.

A variable's type is fixed by its first assignment. Assigning a value of a different
known type later is a compile error; values of unknown type are checked when they are
assigned.

### Type annotations

```xe
total: int = 0
const LIMIT: number = 2.5

struct Point:
    x: number
    y: number = 0

enum Shape:
    Circle(radius: number)

fun find(items: list, wanted: text) -> int or none:
    for i, item in enumerate(items):
        if item == wanted:
            return i
```

- The types are `int`, `number` (also written `float`), `text`, `boolean`, `list`, `map`,
  `set`, `function`, `none`, `any`, and the name of any struct or enum, including
  `module.Name` and `Outer.Inner`. `or` joins several types.
- `list[T]`, `set[T]` and `map[K, V]` give the types of the items, keys and values. They can be
  nested and joined, as in `map[text, list[int or none]]`. Plain `list` accepts any items.
- Items are checked when a collection reaches a typed name, unless its item types are already
  known, and each time an item is stored through a typed name or read from one.
- A value whose type is known and does not fit is a compile error. Any other value is
  checked when it is assigned, passed or returned, and raises a `TypeError`.
- `int` accepts a whole number held as a float, such as `4.0`, and stores it as an integer.
  Booleans are not numbers here.
- A variable, parameter or function result with a type such as `int or none` has to be checked
  for `none` before it is used in a calculation, indexed, called, looped over, or passed on where
  `none` is not allowed. Using it unchecked is a compile error. `== none`, `!= none`, truthiness,
  `type(x) == ...`, `match` and `assert` count as checks. Struct fields are not covered.
- A typed field is checked when the struct is created and every time the field is assigned.
- A function whose result type does not include `none` raises a `TypeError` if it ends
  without returning a value.
- A variable has one type everywhere in its scope. The type goes with its first assignment, and a
  type needs a value: `x: int` on its own is an error.
- `*rest` parameters, lambda parameters and loop variables cannot have a type.

## Operators

| Precedence (low to high) | Operators |
| --- | --- |
| 0 | `a if condition else b` |
| 1 | `or` |
| 2 | `and` |
| 3 | `not` |
| 4 | `==` `!=` `<` `>` `<=` `>=` `in` `not in` |
| 5 | `\|` |
| 6 | `^` |
| 7 | `&` |
| 8 | `<<` `>>` |
| 9 | `+` `-` |
| 10 | `*` `/` `//` `%` |
| 11 | unary `-` and `~` |
| 12 | `**` (right-associative) |

As in Python, `not a == b` means `not (a == b)` and `-2 ** 2` is `-4`.

- `+` adds numbers, joins text, and concatenates lists. Text joined with any other value converts that value to text.
- `*` multiplies numbers, and repeats a list or text: `[0] * 3` is `[0, 0, 0]` and `"ab" * 2` is `"abab"`. The count must be a whole number from 0 up. A repeated list holds the same items, so `[[0] * w] * h` makes `h` references to one row; build a grid with `[[0] * w for y in range(h)]`.
- `/` divides, giving an integer only when two integers divide exactly; `//` divides and rounds down; `%` takes the sign of the divisor, so `-7 % 3` is `2`.
- `<`, `>`, `<=`, `>=` compare two numbers, two texts (alphabetically) or two lists (item by item; a shorter list that matches the start of a longer one comes first).
- `<`, `>`, `<=` and `>=` can be chained: `0 <= r < n` means `0 <= r and r < n`, except that `r` is evaluated only once, and the chain stops at the first comparison that is false. `==`, `!=`, `in` and `not in` do not chain, and parentheses end a chain: `(a < b) < c` compares a boolean with `c`.
- `&`, `|`, `^`, `<<`, `>>` and `~` work on whole numbers as 64-bit two's-complement integers: `6 & 3` is `2`, `1 << 4` is `16` and `~5` is `-6`. `>>` keeps the sign, so `-16 >> 2` is `-4`. A negative shift count, a fraction, or a `<<` result that does not fit in 64 bits is an error. `&=`, `|=`, `^=`, `<<=` and `>>=` update a variable in place.
- `==` compares values deeply. Numbers compare exactly, the same way map keys and sets do, so `3 == 3.0` is `true` but `0.1 + 0.2 == 0.3` is `false`, as in Python, Go and Rust. To compare results of float arithmetic, check the difference: `abs(a - b) < 1e-9`.
- `in` checks list membership, substrings in text, items in sets, and keys in maps and structs.
- `and`, `or` and `not` accept any value and use its truthiness.
- `a if condition else b` evaluates `condition` and then only one of `a` and `b`.

### Truthiness

`false`, `none`, `0`, `""`, `[]` and `{}` are false. Every other value is true. Conditions
in `if`, `elif` and `while` accept any value.

`const NAME = value` defines a module-level constant. It can only be used at the top
level of a module, and any later assignment to the name is a compile error, including
from other modules (`geo.PI = 3`). A constant cannot be rebound, but a constant list or
map can still be changed in place (`TAGS.append("x")`).

### Assignment

```xe
x = 1
x += 2   # also -=, *=, /=, //=, %=, **=
items[0] = 5
items[-1] += 1
point.x = 3
```

Several targets can be assigned at once. The right side is evaluated first, so this swaps:

```xe
a, b = 1, 2
a, b = b, a
grid[0], point.x = 5, 6
```

A comma-separated list of values (`1, 2`, or `(1, 2)` in parentheses) is a list.
Unpacking works on any list, text or map whose length matches the number of
targets; otherwise it is a runtime error (`too many values to unpack (expected 2, got 3)`).

## Text and f-strings

An `f` before a string makes an f-string. Expressions in `{}` are evaluated and
converted to text; <code v-pre>{{</code> and <code v-pre>}}</code> are literal braces:

```xe
name = "Ada"
print(f"Hello {name}, you have {length(name) * 2} points {{bonus}}")
```

A `:` after the expression starts a format specification, which works exactly
like `format(value, "spec")` (Python's mini-language: fill, alignment, sign, width,
`,` or `_` grouping, precision and type):

```xe
price = 1234.5
print(f"{price:,.2f} | {42:>6} | {0.25:.0%} | {255:#x}")   # 1,234.50 |     42 | 25% | 0xff
```

The specification is literal text; `{x:{width}}` is not supported.

Three quotes start text that can span lines. Line breaks are kept, `"` needs no escape,
and a `\` at the end of a line joins it to the next one:

```xe
message = """Dear Ada,
  thanks for the "great" talk.
Regards"""
```

f-strings can be triple-quoted too (`f"""..."""`); each expression in `{}` must be on one line.

## Indexing and slicing

```xe
items = [10, 20, 30, 40]
print(items[0], items[-1])   # 10 40
print(items[1:3], items[:2]) # [20, 30] [10, 20]
print("hello"[1:-1])         # ell
print(items[::2], items[::-1]) # [10, 30] [40, 30, 20, 10]
print("hello"[::-1])         # olleh
```

Slices return new lists or texts. Slice bounds outside the sequence are clamped; index
access outside it is a runtime error. A third number is the step: `items[start:end:step]`
takes every `step`-th item, and a negative step walks backwards. A step of 0 is a runtime
error.

## Control flow

- `if` / `elif` / `else`
- `while condition:`
- `for name in iterable:` over lists, text (characters), maps (keys), sets and structs (field names)
- `for a, b in iterable:` unpacks each item, e.g. `for key, value in items(m):`
- `for i in range(n):` (also `range(start, stop)` and `range(start, stop, step)`)
- `repeat N times:`
- `break`, `continue`, `pass`
- `try:` / `catch name:` / `catch Kind as name:` / `finally:` (see [Errors](#errors))
- A block can also be simple statements on the same line as its header: `if x > 0: print(x)`.
- `;` separates simple statements on one line: `a = 1; b = 2`.
- `match value:` with `case pattern:` blocks (see [Match](#match))

## Comprehensions

```xe
squares = [x * x for x in range(5)]
evens = [x for x in numbers if x % 2 == 0]
pairs = [(i, j) for i in range(3) for j in range(i)]
lookup = {name: length(name) for name in names}
initials = {name[0] for name in names}
total = sum(x * x for x in range(10))
```

Comprehensions can have several `for` and `if` clauses. Their loop variables belong to
the comprehension and do not change variables with the same name outside it.

## Functions

```xe
fun area(width, height):
    return width * height
```

- A function without a `return` value returns `none`.
- `return a, b` returns the list `[a, b]`, which can be unpacked with `x, y = f()`.
- `fun`, `fn` and `function` are interchangeable.
- Functions can also be defined inside other functions (see
  [Nested functions and closures](#nested-functions-and-closures)), and structs inside
  functions or other structs (see [Nested structs](#nested-structs)).
- Functions are values: they can be stored in variables, passed to other functions and
  returned from them.

```xe
fun apply(f, items):
    out = []
    for item in items:
        append(out, f(item))
    return out

print(apply(upper, ["a", "b"]))        # ["A", "B"]
print(apply(lambda x: x * 10, [1, 2])) # [10, 20]
```

### Default and keyword arguments

Parameters can have default values, and arguments can be passed by name:

```xe
fun greet(name, greeting = "Hello", punct = "!"):
    return f"{greeting}, {name}{punct}"

print(greet("Ada"))                 # Hello, Ada!
print(greet("Ada", punct = "?"))    # Hello, Ada?
print(greet(greeting = "Hi", name = "Bob"))
```

- Parameters with defaults come after the ones without.
- A default is evaluated each time it is used, in the module's scope, so `fun f(items = [])`
  gets a new list on every call.
- Keyword arguments come after positional ones, and arguments are evaluated in the order
  they are written.
- Built-in functions and lambdas take positional arguments only.

`lambda params: expression` creates an anonymous function. Like nested functions, a
lambda uses the variables around it by reference (see below).

### Nested functions and closures

A function defined inside another function is a local variable of the outer function.
It can be called, returned and passed around, and it can call itself:

```xe
fun make_counter():
    count = 0
    fun increment(step = 1):
        nonlocal count
        count += step
        return count
    return increment

counter = make_counter()
counter()
print(counter(10)) # 11
```

- Nested functions and lambdas use the variables of the enclosing functions by reference:
  if a variable changes after the function is created, the function sees the new value,
  and functions created by the same call share the variable.
- To assign a variable of an enclosing function, declare it with `nonlocal name`.
  Without `nonlocal`, assigning a name makes it local to the nested function.
- `for` loop and comprehension variables are fresh in every iteration, so
  `[lambda: i for i in range(3)]` gives functions that return 0, 1 and 2.
- A default value of a nested function is evaluated in the enclosing function each time
  it is used.
- Reading a variable from a closure before the enclosing function has assigned it is a
  runtime error.

### Method-call syntax

`value.name(args)` calls the struct method `name` when `value` is a struct that has one
(see [Structs](#structs)). Otherwise it calls `name(value, args)` when `name` is a
function, so these are equivalent:

```xe
print(upper("hi"), "hi".upper())
append(items, 4)
items.append(4)
```

If `name` is not a function but a field holding one, the field is called instead.

### Scope

Scope follows Python:

- A name assigned anywhere in a function is local to that whole function, including
  names first assigned inside `if`, `while` or `try` blocks.
- Reading a local before it has been assigned on every path is a compile error.
- Functions can read module-level variables. To assign one, declare it with `global name`.
- Nested functions can read the variables of enclosing functions. To assign one, declare
  it with `nonlocal name`.
- Names assigned at the top level of a module, including inside blocks, are module-level
  variables. A `for` loop variable belongs to its loop.
- Local variables, functions and imports can shadow built-in functions.

## Structs

```xe
struct Point:
    x
    y

p = Point(1, 2)
p.x += 10
print(p)       # Point { x: 11, y: 2 }
```

Fields can have default values, and constructors accept keyword arguments:

```xe
struct Config:
    name
    retries = 3
    verbose = false

c = Config("api", verbose = true)
```

Functions defined inside a struct are methods. The first parameter receives the
struct (call it `self`):

```xe
struct Point:
    x
    y

    fun norm2(self):
        return self.x * self.x + self.y * self.y

    fun move(self, dx, dy = 0):
        self.x += dx
        self.y += dy
        return self

p = Point(3, 4)
print(p.norm2())           # 25
print(p.move(1).norm2())   # 32
```

When the compiler knows a value is a struct, calling its method is a direct native call.
Otherwise the method is looked up when the program runs. Method names must differ from
field names.

### Nested structs

A struct can be defined inside another struct. Use it through the outer struct's name:

```xe
struct Invoice:
    struct Item:
        name
        price
        count = 1

    items = []

    fun total(self):
        return sum([item.price * item.count for item in self.items])

bill = Invoice()
append(bill.items, Invoice.Item("tea", 20, 2))
append(bill.items, Invoice.Item("cake", 50))
print(bill.total())
```

This prints `90`. `Invoice.Item` works in `match` patterns and through imports too, as in
`shop.Invoice.Item(...)`. The inner struct is a separate type: it does not see the outer
struct's fields, and its name must differ from the outer struct's fields and methods.

A struct can also be defined inside a function, where only that function and the functions
inside it can use it:

```xe
fun totals(rows):
    struct Total:
        name
        amount = 0

    result = {}
    for row in rows:
        if row[0] not in result:
            result[row[0]] = Total(row[0])
        result[row[0]].amount += row[1]
    return result
```

Such a struct cannot use the function's variables or parameters. Pass the value in as a
field or a method argument instead. Its name cannot also be used for a variable in the
same function.

Both kinds compile to ordinary structs, so they are as fast as structs defined at the top
level. Enums can only be defined at the top level of a module.

## Enums

An enum lists the variants a value can be. A variant can carry fields:

```xe
enum Color:
    Red
    Green
    Blue

enum Shape:
    Circle(radius)
    Rect(width, height)
    Empty

    fun area(self):
        match self:
            case Shape.Circle(r):
                return 3.14159 * r * r
            case Shape.Rect(w, h):
                return w * h
            case _:
                return 0

light = Color.Red
c = Shape.Circle(2)
r = Shape.Rect(width = 2, height = 3)
print(light, c, c.radius, r.area())   # Color.Red Shape.Circle(radius: 2) 2 6
```

- A variant without parentheses is a value (`Color.Red`); a variant with fields is a
  constructor that takes positional or keyword arguments (`Shape.Circle(2)`).
- Enum values print as `Color.Red` and `Shape.Circle(radius: 2)`, and `type()` returns `"enum"`.
- `==` compares the variant and its fields. Variants without fields can be map keys.
- Fields are read with `value.field`. Enum values cannot be changed.
- Functions inside the enum body are methods, as in structs.
- Using a variant the enum does not declare, such as `Color.Purple`, is a compile error.

## Match

`match` compares a value against patterns. The first `case` whose pattern matches runs;
if no case matches, nothing happens.

```xe
fun describe(value):
    match value:
        case 0:
            return "zero"
        case 1 | 2 | 3:
            return "small"
        case n if type(n) == "number" and n > 100:
            return f"big ({n})"
        case Shape.Circle(r):
            return f"circle of radius {r}"
        case Point(x, 0):
            return f"on the x axis at {x}"
        case [first, *rest]:
            return f"list starting with {first}"
        case _:
            return "something else"
```

| Pattern | Matches |
| --- | --- |
| `0`, `-1`, `"hi"`, `true`, `none` | A value equal to the literal |
| `_` | Anything |
| `name` | Anything, and assigns it to `name` |
| `Color.Red`, `config.LIMIT` | A value equal to the dotted name |
| `Shape.Rect(w, 0)`, `Shape.Rect(height = h)` | An enum variant whose fields match |
| `Point(x, y)`, `Point(y = 0)` | A struct whose fields match (positional fields in declaration order) |
| `[]`, `[a, b]`, `[first, *rest]`, `[*_, last]` | A list of that length; `*name` collects the remaining items |
| `1 \| 2 \| 3` | Any of the alternatives (each must assign the same names) |

- `case pattern if condition:` only runs when the condition is also true.
- Names assigned by a pattern are ordinary variables, so they are still set after the `match`.
- `match` and `case` are only keywords at the start of a `match` statement, so they can
  still be used as variable names.

## Modules and imports

XE modules are other `.xe` files, resolved relative to the importing file
(`import a.b` loads `a/b.xe` or `a/b/index.xe`).

```xe
import geometry              # use geometry.area(...) and geometry.unit
import shapes.circle as c    # use c.area(...)
from geometry import area, unit as one
```

- `import m` binds the name `m`; members are used as `m.name` and can be assigned with `m.x = ...`.
- `from m import name` binds individual functions, structs or variables.
- Imports must appear at the top level, before executable statements.
- A module's top-level code runs once, before the code of the module that imports it.

## Rust and C functions

```xe
rust:
    const STEP: i64 = 10;

rust fun stepped(n: int, times_ten: boolean = true) -> int:
    if times_ten { n * STEP } else { n }

c fun abs(n: int) -> int
```

- `rust fun` has an XE first line and a Rust body. Every parameter needs a type: `int`, `float`,
  `number`, `text`, `boolean`, `any`, `list`, `map`, `set`, or those joined with `or`. A `*`
  parameter is not allowed.
- The body ends at the first line that is not indented. It can use `?`; an error or a panic raises
  an `Error` in XE. An early `return` needs `Ok(...)`.
- A `rust:` block holds Rust code for the whole file, such as `use` lines and helper functions.
- `c fun` declares a function of a C library with C types and has no body.
- All three are allowed only at the top level of a file. `rust` and `c` are keywords only there, so
  they still work as names.
- Libraries are listed in the `[rust]` and `[c]` sections of `xe.toml`.

See [Rust and C](/guide/rust-and-c) for the types and for how to use libraries.

## Entry point and tests

If the file given to `xe run` or `xe compile` defines `fun main()`, it is called after the
file's top-level code. Importing the file never calls it, so a module can hold a whole
program and still be imported by another file or by its tests.

```xe
limit = 10

fun main():
    for i in range(limit):
        print(i)
```

- A file that calls `main()` itself, anywhere in its top-level code, runs it only that once.
- `main` cannot have parameters without default values; use `args()` for command-line arguments.
- Keep side effects such as `print` and `read_file` in `main()`, and constants at the top level.

`test "name":` followed by an indented block is a test. `xe test` runs each test on its own
after the file's top-level code (see [`xe test`](/reference/cli#test)); `xe run` and
`xe compile` leave tests out of the program.

```xe
fun double(x):
    return x * 2

test "double works on negative numbers":
    assert_equal(double(-3), -6)
```

- Tests are allowed only at the top level of a file, and two tests in one file cannot share a name.
- A test can read the file's top-level variables; variables it assigns are its own.
- `test` is a keyword only when a text literal follows it, so `test` still works as a name.

## Built-in functions

The core built-ins are below. Console, system, file, text, JSON, network and regular-expression
functions are listed in the [Standard Library](/reference/standard-library).

| Function | Purpose |
| --- | --- |
| `print(...)` | Print values separated by spaces |
| `input(prompt)` | Read a line of text (surrounding whitespace removed) |
| `length(value)` | Characters in text, items in a list or set, entries in a map |
| `type(value)` | Type name as text: `"number"`, `"list"`, ... |
| `convert(value, "number" \| "text" \| "boolean")` | Convert between types |
| `range(stop)`, `range(start, stop, step)` | List of numbers |
| `append(list, item)` | Add to the end; returns the list |
| `insert(list, index, item)` | Insert before `index` |
| `pop(list)`, `pop(list, index)` | Remove and return an item; removing from either end takes constant time |
| `remove(map, key)` / `remove(set, item)` / `remove(list, value)` | Remove a key or item, or the first matching value |
| `sort(list)`, `sort(list, key = f)` | Sort in place, by `f(item)` if a key is given; return the list |
| `sorted(items)`, `sorted(items, key = f)` | A new sorted list of the items of a list, set, text or map (its keys) |
| `reverse(list)` | Reverse in place; return the list |
| `list()`, `list(items)` | A new list, empty or with the items of a list, set, text (its characters) or map (its keys) |
| `index_of(list, item)`, `index_of(text, part)` | Position of the first equal item, or of `part` in text; -1 if absent |
| `heap_push(list, item)`, `heap_pop(list)` | Use a list as a min-heap: add an item, or remove and return the smallest |
| `copy(value)` | Shallow copy of a list, map, set or struct |
| `keys(map)`, `values(map)`, `has_key(map, key)` | Map access |
| `get(map, key)`, `get(map, key, default)` | The value for `key`, or `default` (`none` if not given) when it is missing |
| `setdefault(map, key, default)` | The value for `key`; when it is missing, `default` is stored first and returned |
| `set()`, `set(items)` | A new set, empty or with the items of a list, text, map (its keys) or set. `{1, 2}` also makes a set; `{}` is an empty map |
| `add(set, item)` | Add an item; `true` when it was not already there |
| `union(a, b)`, `intersection(a, b)`, `difference(a, b)` | A new set from two sets, lists or texts |
| `items(map)` | `[key, value]` pairs of a map or struct |
| `enumerate(items)`, `enumerate(items, start)` | `[index, item]` pairs |
| `zip(a, b, ...)` | Lists of items at the same position, up to the shortest input |
| `contains(collection, item)` | Same as `item in collection` |
| `split(text)`, `split(text, separator)`, `join(list, separator)` | Text splitting and joining |
| `upper`, `lower`, `trim`, `replace(text, old, new)` | Text transforms |
| `starts_with`, `ends_with`, `find(text, part)` | Text search (`find` returns -1 if absent) |
| `abs`, `floor`, `ceil`, `sqrt`, `round(x)`, `round(x, digits)` | Math (`round` rounds halves away from zero) |
| `min(...)`, `max(...)`, `sum(items)` | `min`/`max` take several values, or one list, set, text or map; `key = f` compares by `f(item)` and returns the first best item |
| `gcd(...)`, `lcm(...)` | Greatest common divisor and least common multiple of whole numbers, given separately or as one list; `gcd([])` is `0` and `lcm([])` is `1` |
| `pow(a, b)`, `pow(a, b, mod)` | `a ** b`; with `mod`, `a ** b % mod` computed without overflow, for whole numbers |
| `divmod(a, b)` | `[a // b, a % b]` |
| `permutations(items)`, `permutations(items, r)` | Every ordering of the items, or of `r` of them, as a list of lists |
| `combinations(items, r)` | Every selection of `r` items, keeping their order |
| `product(a, b, ...)` | Every list made of one item from each input |
| `isqrt(n)` | The whole square root of a whole number from 0 up, rounded down and exact for every 64-bit integer |
| `fraction(x)`, `fraction(a, b)` | An exact fraction from a number or text like `"3/4"` or `"0.25"`, or `a / b` exactly |
| `numerator(x)`, `denominator(x)` | The top and bottom of a fraction in lowest terms; a whole number `n` is `n / 1` |
| `hex(n)`, `oct(n)`, `bin(n)` | Text of a whole number in base 16, 8 or 2: `hex(255)` is `"0xff"` and `bin(-5)` is `"-0b101"` |
| `log(x)`, `log(x, base)`, `exp(x)`, `sin(x)`, `cos(x)`, `pi` | Natural or base-`base` logarithm, `e ** x`, sine and cosine in radians, and the constant π; `pi` can still be used as a variable name |
| `any(items)`, `all(items)` | Whether some item, or every item, of a list, set, text or map is truthy |
| `random()` | Pseudo-random number in [0, 1); for passwords, tokens or keys use `secure_random()` |
| `args()` | Command-line arguments as a list of text |
| `flags(defaults)` | Command-line flags as a map, and the other arguments as a list; see [command-line flags](standard-library.md#command-line-flags) |
| `exit()`, `exit(code)` | Stop the program |
| `read_file(path)`, `write_file(path, text)`, `append_file(path, text)`, `file_exists(path)` | Files |
| `error(message, kind?)` | Raise a runtime error, optionally of a kind such as `"NotFound"` |
| `assert(condition)`, `assert(condition, message)` | Raise a runtime error unless `condition` is truthy |
| `assert_equal(actual, expected)`, `assert_equal(actual, expected, message)` | Raise a runtime error showing both values unless they are equal |

## Errors

Compiler errors show the file, line and column, the source line, and a caret.

Runtime errors stop the program and report where they happened:

```text
Runtime error in /path/to/app.xe at line 3: list index 10 out of bounds (length 3)
    print(items[10])
```

`try` / `catch` handles runtime errors. The optional name after `catch` receives the
error message as text:

```xe
try:
    value = convert(text, "number")
catch err:
    print("not a number:", err)
    value = 0
```

A name after `catch` that starts with a capital letter is an error kind, such as `KeyError` or
`ValueError`. That block runs only for errors of that kind, and `as name` receives the message.
A `try` can have several `catch` blocks, checked in order. A `catch` with no kind must come last.
`error(message, kind)` raises an error of your own kind. The kinds are listed in
[error kinds](../guide/runtime-and-errors.md#error-kinds).

```xe
try:
    value = prices[item]
catch KeyError as err:
    print("missing:", err)
catch Error:
    print("something else went wrong")
```

A `finally:` block runs after the `try` (and `catch`) blocks however they end: normally,
with an error, or through `return`, `break` or `continue`. An error that is not caught
continues after the `finally` block. A `try` needs a `catch`, a `finally`, or both.

```xe
fun read_config(path):
    try:
        return read_file(path)
    finally:
        print("done reading", path)
```

## Formatting

- XE uses indentation-based blocks; use spaces for indentation.
- `#` starts a comment.
- Inside a list or map, text is shown quoted: `print(["a", 1])` prints `["a", 1]`.
