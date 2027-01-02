# Keyword Reference

Keywords are reserved words that have a special meaning in XE. They cannot be used as variable names or function names.

## All Reserved Keywords

| Keyword | Category | Purpose |
| --- | --- | --- |
| `fun` | Declarations | Define a new function |
| `fn` | Declarations | Short alias for `fun` |
| `function` | Declarations | Alias for `fun` (legacy support) |
| `struct` | Declarations | Define a new composite data structure |
| `const` | Declarations | Define a module-level constant |
| `enum` | Declarations | Define a type with a fixed set of variants (only at the start of a definition) |
| `if` | Control Flow | Start a conditional block |
| `elif` | Control Flow | Add a conditional branch to an `if` statement |
| `else` | Control Flow | Fallback branch for an `if` statement |
| `while` | Loops | Start a conditional loop |
| `for` | Loops | Iterate over a list, text, or map |
| `in` | Loops | Used in the `for` loop syntax |
| `repeat` | Loops | Start a fixed-count loop |
| `times` | Loops | Used in the `repeat` loop syntax |
| `break` | Loops | Exit the current loop immediately |
| `continue` | Loops | Skip to the next iteration of the loop |
| `pass` | Control Flow | A statement that does nothing, for empty blocks |
| `try` | Errors | Run a block and handle runtime errors in it |
| `catch` | Errors | The block that runs when a `try` block fails |
| `finally` | Errors | The block that always runs when a `try` statement ends |
| `match` | Control Flow | Compare a value against patterns (only at the start of a `match` statement) |
| `case` | Control Flow | One pattern and its block inside `match` |
| `and` | Logic | Logical AND operator |
| `or` | Logic | Logical OR operator |
| `not` | Logic | Logical NOT operator (also part of `not in`) |
| `true` | Literals | Boolean true value |
| `false` | Literals | Boolean false value |
| `none` | Literals | The absence of a value |
| `return` | Functions | Return a value from a function |
| `global` | Functions | Let a function assign to a module-level variable |
| `nonlocal` | Functions | Let a nested function assign to a variable of the function around it |
| `lambda` | Functions | Create an anonymous function: `lambda x: x * 2` |
| `import` | Modules | Import an entire module |
| `from` | Modules | Import specific names from a module |
| `as` | Modules | Rename an import: `import helpers as h` |

## Details by Category

### Declarations

- **`fun`**, **`fn`**: Define functions. Example: `fun add(a, b):` or `fn add(a, b):`.
- **`function`**: A legacy alias for `fun`.
- **`struct`**: Defines user-defined composite data types with named fields. Example:
  ```xe
  struct Point:
      x
      y
  ```
- **`const`**: Defines a module-level constant that cannot be assigned again. Example: `const MAX = 10`.
- **`enum`**: Defines a type with a fixed set of variants, which can have fields. Example:
  ```xe
  enum Shape:
      Circle(radius)
      Empty
  ```
- **`global`**: Inside a function, marks names as module-level variables so assignments update them instead of creating locals. Example: `global count`. See [Functions and Scope](/guide/functions-and-scope).
- **`nonlocal`**: Inside a nested function, marks names as variables of an enclosing function so assignments update them instead of creating locals. Example: `nonlocal count`. See [Nested functions and closures](/guide/functions-and-scope#nested-functions-and-closures).

### Control Flow

- **`if`**, **`elif`**, **`else`**: Used to build decision logic. XE requires a colon `:` after the condition and an indented block for the body.
- **`pass`**: Does nothing; use it where a block is required but there is nothing to do.
- **`finally`**: A block after `try` / `catch` that always runs, for clean-up.
- **`try`**, **`catch`**: Handle runtime errors. Example:
  ```xe
  try:
      n = convert("abc", "number")
  catch err:
      print("failed:", err)
  ```

- **`match`**, **`case`**: Compare a value against patterns. Example:
  ```xe
  match value:
      case 0:
          print("zero")
      case _:
          print("other")
  ```

### Loops

- **`while`**: Repeats a block as long as a condition is true.
- **`for ... in ...`**: Iterates through every element in a list, every character in a text value, or every key in a map.
- **`repeat ... times`**: A high-level loop for repeating an action a specific number of times.
- **`break`**: Stops the execution of the innermost loop.
- **`continue`**: Skips the current iteration and goes to the next check/value in the loop.

### Logical Operators

- **`and`**: Returns true if both operands are true.
- **`or`**: Returns true if at least one operand is true.
- **`not`**: Inverts the truthiness of a value. `x not in items` checks that `x` is absent.

### Module System

- **`import`**: Loads another `.xe` file as a module; its members are used as `module.name`.
- **`from`**: Pulls specific functions, structs or variables out of a module into the current namespace.
- **`as`**: Gives an imported module or name a different local name.

## Test Blocks

`test` followed by a text literal starts a test block:

```xe
test "two plus two":
    assert_equal(2 + 2, 4)
```

`test` is not reserved: anywhere else it is an ordinary name, so `test = 5` still works. See [Entry point and tests](/reference/language#entry-point-and-tests).

## Rust and C Functions

`rust` and `c` in front of `fun` start a function written in [Rust or from a C library](/guide/rust-and-c), and `rust:` on its own line starts a block of Rust code. Anywhere else both are ordinary names.

## Reserved Word Rule

If you try to use a keyword as a name, XE will report a syntax error during the parsing phase. `enum`, `match`, `case`, `test`, `rust` and `c` are exceptions: they only act as keywords where a definition, `match` statement, test block or block of Rust code starts, so they still work as ordinary names.

```xe
# This will fail
if = 10 
```

Error: `expected expression at line 2, column 4`
