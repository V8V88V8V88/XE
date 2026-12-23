# Functions and Scope

Functions are one of the most important parts of XE because they show how the language handles parameters, returns, recursion, and name lookup.

## Defining a function

Use the `fun` keyword:

```xe
fun add(a, b):
    return a + b
```

Call it like this:

```xe
print(add(3, 5))
```

## Parameters

Parameters are local names inside the function body.

```xe
fun greet(name):
    print("Hello " + name)
    return 0
```

XE checks argument count during semantic analysis, so calling a function with the wrong number of arguments is a compiler error.

A parameter can say which type it accepts, and `->` gives the type of the result:

```xe
fun repeated(word: text, count: int) -> text:
    return word * count
```

Passing something else is an error that names the parameter. See [writing types](./types-and-values#writing-types).

## Default and keyword arguments

A parameter can have a default value. Callers can leave it out or pass any argument by name:

```xe
fun connect(host, port = 80, secure = false):
    return f"{host}:{port} secure={secure}"

print(connect("example.com"))
print(connect("example.com", secure = true))
print(connect(port = 8080, host = "localhost"))
```

Parameters with defaults must come after the ones without, and keyword arguments must come after positional ones. A default is evaluated every time it is needed, so `fun add(item, items = [])` starts with a fresh list on each call.

## Any number of arguments

Put `*` before the last parameter and it collects any extra arguments into a list:

```xe
fun total(*numbers):
    result = 0
    for n in numbers:
        result += n
    return result

fun greet(greeting, *names):
    for name in names:
        print(greeting, name)

print(total(1, 2, 3))
greet("Hello", "Ada", "Bob")
```

`total()` gets an empty list. The other parameters are filled first, so `fun f(a, b = 2, *rest)` called as `f(1, 5, 6, 7)` gets `a = 1`, `b = 5` and `rest = [6, 7]`. The `*` parameter has to be the last one and cannot be passed by name. This works the same for methods, nested functions and functions passed around as values.

## Return values

Use `return` to send a value back to the caller.

```xe
fun square(n):
    return n * n
```

To return several values, separate them with commas. The caller gets a list and can unpack it:

```xe
fun min_max(items):
    return min(items), max(items)

low, high = min_max([4, 9, 1])
```

Current rules:

- `return` is only valid inside functions
- if a function reaches the end without returning a value, or uses a bare `return`, the call evaluates to `none`

```xe
fun greet():
    print("hi")

x = greet()
print(x) # none
```

## Scope model

Functions can access:

- their parameters
- values created inside the function body
- built-in functions
- other user-defined functions
- imported user-defined functions
- **global module-level variables**

Example of global access:

```xe
x = 10

fun show():
    print(x)

show()
```

Functions read the current value of a global, including changes made by top-level loops and by other functions. Lists, maps and structs are shared, so mutating one (with `append`, `items[0] = ...`, `p.x = ...`) changes it everywhere it is used, whether it is a global or was passed in as an argument.

```xe
items = []

fun add(x):
    append(items, x)

add(1)
print(items) # [1]
```

## Local variables and `global`

XE follows Python's rule: a name that is **assigned** anywhere inside a function is local to that whole function.

- the first assignment creates it, even inside an `if`, `while` or `try` block
- later assignments reuse that same variable
- a local may have the same name as a global; the global is left untouched

```xe
fun describe(n):
    if n > 0:
        label = "positive"
    else:
        label = "not positive"
    return label
```

A local must be assigned on every path before it is read. This is checked when compiling:

```xe
fun first_even(items):
    for item in items:
        if item % 2 == 0:
            found = item
    return found # Error: variable 'found' might not be assigned yet
```

Give the variable a starting value (`found = none`) before the loop to fix it.

```xe
fun counter():
    total = 0
    total = total + 1
    return total
```

To assign to a module-level variable from inside a function, declare it with `global`:

```xe
count = 0

fun increment():
    global count
    count = count + 1

increment()
print(count) # 1
```

Reading a name before assigning it in the same function is a compile error, because the name is local there:

```xe
count = 0

fun increment():
    count = count + 1 # Error: local variable 'count' is used before it is assigned
```

`global` can also create a module-level variable from inside a function. Using a global before any assignment to it has run is a runtime error.

## Recursion

Functions can call themselves:

```xe
fun fib(n):
    if n <= 1:
        return n
    return fib(n - 1) + fib(n - 2)
```

Functions can be called before they are defined in the file.

## Functions are values

A function can be stored in a variable, passed to another function, or returned:

```xe
fun double(x):
    return x * 2

fun apply(f, items):
    out = []
    for item in items:
        out.append(f(item))
    return out

print(apply(double, [1, 2, 3])) # [2, 4, 6]
print(apply(upper, ["a", "b"])) # built-in functions work too
```

## Lambdas

`lambda params: expression` creates a small anonymous function:

```xe
print(apply(lambda x: x + 100, [1, 2])) # [101, 102]

fun make_adder(n):
    return lambda x: x + n

add5 = make_adder(5)
print(add5(10)) # 15
```

A lambda can use variables from around it. It uses the variables themselves, not copies of their values, so it sees later changes.

## Nested functions and closures

Functions can be defined inside other functions. A nested function can use the variables of the function around it, even after that function has returned:

```xe
fun make_greeter(greeting):
    fun greet(name):
        return f"{greeting}, {name}!"
    return greet

hello = make_greeter("Hello")
print(hello("Ada")) # Hello, Ada!
```

To change a variable of the enclosing function, declare it with `nonlocal`:

```xe
fun make_counter():
    count = 0
    fun increment():
        nonlocal count
        count += 1
        return count
    return increment

counter = make_counter()
counter()
print(counter()) # 2
```

Without `nonlocal`, assigning a name inside the nested function creates a new local variable there, just like assigning a module-level name inside a function without `global`.

Each iteration of a `for` loop gets its own loop variable, so closures created in a loop remember the value from their iteration:

```xe
actions = []
for i in range(3):
    actions.append(lambda: i * 10)
print([action() for action in actions]) # [0, 10, 20]
```

A function can also define a struct that only it uses. That struct cannot use the
function's variables; see [Nested structs](/reference/language#nested-structs).

## Method-call syntax

Structs can define methods (see [Structs](/guide/types-and-values#structs)). For any other value, `value.name(args)` is another way to write `name(value, args)`:

```xe
items = [3, 1, 2]
items.append(0)
print(items.sort(), "hi".upper())
```

## The `main` function

When the file you run defines `main()`, XE calls it after the file's top-level code:

```xe
greeting = "Hello"

fun main():
    print(greeting, "from main")
```

Importing a file never calls its `main()`, so another file, or a test, can use its functions without running the program. If the file already calls `main()` itself, it runs only once.

## Constants

`const` defines a module-level name that can never be assigned again:

```xe
const MAX_USERS = 100

fun can_join(count):
    return count < MAX_USERS
```

`const` is only allowed at the top level of a module. Assigning to the name anywhere afterwards, including inside a function or from another module, is a compile error. A function parameter with the same name hides the constant inside that function. A constant list or map can still be changed in place; only the name is fixed.

There is no function contract syntax such as `requires` or `ensures`; use `assert(condition, message)` to check conditions at runtime.

## Next steps

- Continue with [Runtime Behavior and Errors](/guide/runtime-and-errors)
- Or inspect the runnable [Examples](/guide/examples)
