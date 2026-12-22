# Control Flow

Control flow is where XE starts to feel like a small usable language instead of only a syntax demo. This chapter covers branching, looping, and loop control.

## `if`, `elif`, and `else`

XE conditionals look like this:

```xe
score = 82

if score >= 90:
    print("A")
elif score >= 80:
    print("B")
else:
    print("Keep going")
```

Rules:

- conditions use truthiness: `false`, `none`, `0`, `""`, `[]` and `{}` are false, everything else is true
- each branch is an indented block
- `elif` chains are supported
- `else` is optional

## `repeat N times`

Use `repeat` for a fixed-count loop:

```xe
repeat 3 times:
    print("XE")
```

The count must be a non-negative integer at runtime.

These fail:

- negative counts
- decimal counts such as `2.5`
- non-number counts

## `while`

Use `while` when the number of iterations depends on a condition:

```xe
count = 0

while count < 3:
    print(count)
    count = count + 1
```

The condition is checked before each iteration.

## `for ... in ...`

XE allows `for` loops over:

- lists
- text values, one character at a time
- maps, which visit their keys in insertion order
- `range(...)`, which counts numbers

Count with `range`:

```xe
for i in range(5):
    print(i) # 0 to 4

for i in range(10, 0, -2):
    print(i) # 10, 8, 6, 4, 2
```

Example over a list:

```xe
total = 0

for item in [1, 2, 3, 4]:
    total = total + item

print(total)
```

Example over text:

```xe
for ch in "XE":
    print(ch)
```

For text, each iteration variable receives a one-character text value.

A loop over a list reads it as it goes, without copying it. Items appended inside the loop are visited too, as in Python, so `for x in items: items.append(x)` never ends.

A loop can unpack each item into several variables. `items`, `enumerate` and `zip` produce pairs that work well with this:

```xe
ages = {"Ada": 36, "Bob": 25}
for name, age in items(ages):
    print(name, age)

for i, fruit in enumerate(["apple", "pear"], 1):
    print(i, fruit)

for name, score in zip(["Ada", "Bob"], [90, 85]):
    print(name, score)
```

Square brackets or parentheses unpack an item that is itself a list. This works in loops, comprehensions and assignments:

```xe
points = [[1, 2], [3, 4]]
for i, [r, c] in enumerate(points):
    print(i, r, c)

areas = [r * c for i, (r, c) in enumerate(points)]
a, [b, c] = 1, [2, 3]
```

Names unpacked this way inside a loop keep their values after the loop, like other variables assigned in its body.

## Conditional expressions

`a if condition else b` picks one of two values:

```xe
label = "adult" if age >= 18 else "minor"
```

## Comprehensions

A comprehension builds a list, map or set from a loop in one expression:

```xe
squares = [n * n for n in range(5)]            # [0, 1, 4, 9, 16]
evens = [n for n in range(10) if n % 2 == 0]
lengths = {word: length(word) for word in ["hi", "there"]}
sizes = {length(word) for word in ["hi", "yo", "there"]}   # {2, 5}
total = sum(n for n in range(101))             # 5050
```

The loop variables of a comprehension are only visible inside it.

## `match`

`match` picks the first `case` whose pattern fits the value:

```xe
command = ["move", 3, 4]

match command:
    case ["quit"]:
        print("bye")
    case ["move", x, y]:
        print(f"moving to {x}, {y}")
    case [name, *args] if length(args) > 2:
        print(f"{name} has too many arguments")
    case _:
        print("unknown command")
```

Patterns can be literals (`0`, `"hi"`, `none`), `_` for anything, a name that captures the value, dotted names like `Color.Red`, enum variants and structs with field patterns (`Shape.Circle(r)`, `Point(x, 0)`), lists (`[first, *rest]`) and alternatives (`1 | 2 | 3`). A `case` can add a guard with `if`; the pattern's captures are assigned before the guard runs, so they keep their values even when the guard is false. When no case matches, nothing else happens.

Matching on an enum reads naturally:

```xe
enum Shape:
    Circle(radius)
    Rect(width, height)

fun area(shape):
    match shape:
        case Shape.Circle(r):
            return 3.14159 * r * r
        case Shape.Rect(w, h):
            return w * h
```

## `break`

`break` exits the nearest loop immediately.

```xe
count = 0

while true:
    count = count + 1
    if count == 3:
        break

print(count)
```

`break` outside a loop is a compiler error.

## `continue`

`continue` skips the rest of the current iteration and starts the next one.

```xe
count = 0
total = 0

while count < 5:
    count = count + 1
    if count == 3:
        continue
    total = total + count

print(total)
```

`continue` outside a loop is also a compiler error.

## `pass`

A block cannot be empty; write `pass` where there is nothing to do:

```xe
for item in [1, 2, 3]:
    pass
```

## `try` and `catch`

`try` runs a block, and if a runtime error happens inside it, runs the `catch` block instead of stopping the program. The name after `catch` (optional) receives the error message:

```xe
fun safe_divide(a, b):
    try:
        return a / b
    catch err:
        print("could not divide:", err)
        return 0

print(safe_divide(1, 0))
```

Raise your own errors with `error("message")`. To handle only one kind of error, name it: `catch KeyError as err:`. A `try` can have several of these. See [error kinds](runtime-and-errors.md#error-kinds).

## `finally`

A `finally` block always runs when the `try` statement ends, whether the body finished, an error was caught, an error was not caught, or `return`, `break` or `continue` left the block. Use it for clean-up:

```xe
fun process(items):
    print("start")
    try:
        for item in items:
            if item < 0:
                return "negative found"
        return "all good"
    finally:
        print("finished")
```

`catch` is optional when there is a `finally` block; an error that is not caught keeps going after `finally` runs.

## Scope inside control-flow blocks

Blocks do not create a new scope, as in Python. A name assigned inside an `if`, loop or `try` block is visible after it:

```xe
score = 70
if score >= 50:
    result = "pass"
else:
    result = "fail"
print(result)
```

Inside a function, a variable must be assigned on every path before it is read; otherwise compiling fails with "might not be assigned yet". A `for` loop's own variable belongs to the loop.

## Short-circuit behavior

Logical `and` and `or` use short-circuit evaluation:

- `left and right` only evaluates `right` if `left` is truthy
- `left or right` only evaluates `right` if `left` is falsey

This matters when the right-hand side contains function calls or conversions that may fail.

## Next steps

- Continue with [Functions and Scope](/guide/functions-and-scope)
- Then read [Runtime Behavior and Errors](/guide/runtime-and-errors)
