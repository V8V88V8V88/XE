# Syntax and Blocks

This chapter explains the surface structure of XE programs: statements, blocks, indentation, and a few rules that make code parse correctly.

## Statements end at the newline

XE is line-oriented. In most cases, one statement lives on one line.

```xe
x = 10
print(x)
```

The parser treats the newline as the end of the statement unless it is still inside parentheses or brackets.

Use `;` to put several simple statements on one line:

```xe
a = 1; b = 2; print(a + b)
```

## Blocks use indentation

XE does not use braces. A block starts after a block header and is defined by indentation.

```xe
if true:
    print("inside the block")

print("outside the block")
```

The indented line belongs to the `if` block. The final line does not.

## Why XE still uses `:`

Indentation tells XE where the block starts and ends.

The colon tells XE that the block header is complete and a block is about to begin.

```xe
while count < 5:
    count = count + 1
```

This makes block-introducing statements easier to read and simpler to parse consistently.

## Spaces vs tabs

XE expects indentation to be consistent. You can use spaces or tabs, but the lines of a block have to start with the same ones. Mixing them is an `invalid indentation` error, and `xe fmt` fixes it by writing four spaces for every tab.

Best practice:

- use spaces
- keep one indentation width everywhere in the file
- do not mix indentation styles inside the same block structure

## Block-introducing forms

These statements start a block:

- `if condition:`
- `elif condition:`
- `else:`
- `repeat count times:`
- `while condition:`
- `for name in iterable:`
- `fun name(args):`
- `struct Name:`
- `try:` / `catch name:` / `finally:`

Use `pass` for a block that does nothing.

## One-line blocks

When a block is short, its statements can follow the colon on the same line:

```xe
if score >= 50: print("pass")
else: print("fail")

fun square(x): return x * x

while n > 0: n -= 1
```

Only simple statements (assignments, calls, `return`, `pass`, `break`, ...) can go on the header line, separated by `;` if there are several. Statements that start their own block, such as `if`, `for` or `fun`, must start on a new line.

## Comments

XE uses `#` for single-line comments.

```xe
# This line is ignored
count = 3  # this trailing text is also ignored
```

There is no multi-line comment syntax right now.

## Parentheses and brackets

Parentheses are used for function calls and grouping:

```xe
print((10 + 20) * 2)
```

Brackets are used for lists and indexing:

```xe
items = [10, 20, 30]
print(items[1])
```

## Imports

```xe
import helpers                  # use helpers.square(3)
import helpers as h             # use h.square(3)
from helpers import square      # use square(3)
from helpers import square as sq
```

Imports are top-level statements. They must appear before executable top-level code in the file.

## Next steps

- Continue with [Types and Values](/guide/types-and-values)
- Then read [Control Flow](/guide/control-flow)
