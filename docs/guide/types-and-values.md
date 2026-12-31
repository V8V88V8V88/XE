# Types and Values

XE infers types. Numbers, text and booleans whose types are known are compiled to native Rust values (`i64` for integers, `String`, `bool`); values whose type can vary are stored dynamically and checked at runtime.

## Value kinds

| Type | Example | Notes |
| --- | --- | --- |
| `number` | `42`, `3.14` | A 64-bit integer or a 64-bit float |
| `text` | `"hello"` | Double-quoted; immutable |
| `boolean` | `true`, `false` | |
| `none` | `none` | The absence of a value |
| `list` | `[1, 2, 3]` | Ordered, mutable, zero-based |
| `map` | `{"a": 1, "b": 2}` | Key-value pairs in insertion order |
| `struct` | `Point(10, 20)` | User-defined records with named fields |
| `enum` | `Color.Red`, `Shape.Circle(2)` | One of a fixed set of variants |
| `function` | `print`, `lambda x: x + 1` | Functions are values |

Check a value's runtime type with `type(...)`:

```xe
print(type(42))
print(type("XE"))
print(type([1, 2, 3]))
print(type({"a": 1}))
print(type(none))
```

## Numbers

Whole numbers are exact 64-bit integers, and numbers with a decimal point or an exponent are floats:

```xe
print(2 ** 53 + 1)              # 9007199254740993, exactly
print(7 // 2, -7 // 2, -7 % 3)  # 3 -4 2
print(10 / 5, 7 / 2)            # 2 3.5
print(1_000_000, 0xFF, 0b101, 1e3, 2.5e-3)
```

Integer math that goes past 64 bits stops with an error instead of losing digits. For approximate math with huge numbers, use a float: `2.0 ** 100`.

## Variables

```xe
score = 10
score = score + 5
score += 5
print(score)
```

A variable's type is fixed by its first assignment: after `score = 10`, assigning text to `score` is a compile error. A name defined with [`const`](./functions-and-scope#constants) cannot be assigned again.

## Writing types

You can leave types out, and most small programs do. When you want XE to hold a value to one type, write the type after a colon:

```xe
count: int = 0
name: text = "Ada"
best: int or none = none

fun area(width: int, height: int) -> int:
    return width * height
```

Parameters, results (after `->`), variables, constants, struct fields and the fields of enum variants can all have a type, and you can mix them with names that have none.

| Type | Accepts |
| --- | --- |
| `int` | whole numbers |
| `number` or `float` | any number |
| `text` | text |
| `boolean` | `true` and `false` |
| `list`, `map`, `set` | that kind of collection, with any items |
| `list[int]`, `set[text]`, `map[text, int]` | a collection whose items have [these types](#types-for-items) |
| `function` | functions and lambdas |
| `none` | only `none` |
| `any` | everything |
| a struct or enum name | values of that struct or enum, such as `Point` or `shapes.Box` |

Join types with `or` when a value can be one of several, as in `int or none`.

### Values that may be none

XE does not let you calculate with an `int or none` before you have checked it:

```xe
fun find(names: list, wanted: text) -> int or none:
    for i, name in enumerate(names):
        if name == wanted:
            return i

place = find(["Ada", "Bob"], "Bob")
print(place + 1)
```

```text
Error in main.xe at line 7, column 7: 'place' may be none here; check it first, for example with 'if place != none:'
```

After a check, the value can be used like any other:

```xe
if place != none:
    print("number", place + 1)
```

Leaving early works too, as in `if place == none: return`, and so do `match`, `assert` and `if place:`. The last one also skips `0` and empty text. The check covers variables, parameters and function results that have a written type. Fields such as `node.next` are checked while the program runs, so put one into a typed variable first when you want the compiler to help: `next: Node or none = node.next`.

A value that cannot fit is a compile error:

```xe
print(area("3", 4))
```

```text
Error in main.xe at line 9, column 12: parameter 'width' of 'area' must be int, got text
```

When XE cannot know the type before the program runs, for example for an item of a list, it checks the value at that point and raises a `TypeError` with the same message. A whole number that came out of a calculation, such as `sqrt(16)`, counts as an `int`.

The type of a variable belongs to the whole variable, so write it where the variable is first assigned.

### Types for items

Write the type of the items in brackets after `list`, `set` or `map`. A map takes two, one for its keys and one for its values:

```xe
scores: list[int] = [90, 72, 85]
ages: map[text, int] = {"Ada": 36}
grid: list[list[int]] = [[1, 2], [3, 4]]

fun total(numbers: list[int]) -> int:
    result: int = 0
    for n in numbers:
        result += n
    return result

print(total(scores), ages["Ada"] + 1)
```

XE then knows what comes out of the list, so mistakes show up before the program runs:

```xe
scores.append("ten")
```

```text
Error in main.xe at line 14, column 15: an item of 'scores' must be int, got text
```

A list from somewhere without types, such as `from_json`, is checked item by item when it reaches a typed name. That takes time on a long list, so give the variable a type once instead of passing an untyped list to a typed function again and again. When XE already knows the type of the items, nothing is checked twice.

Two names can hold the same list. If one of them has no item type and adds something else to it, the typed one raises a `TypeError` when it reads that item.

## Numbers

Numbers support `+`, `-`, `*`, `/`, `//` (divide and round down), `%` and `**` (power):

```xe
print(7 / 2, 7 // 2, 7 % 3, 2 ** 10) # 3.5 3 1 1024
print(-7 // 2, -7 % 3)               # -4 2
```

Division and modulo by zero raise runtime errors instead of silently returning fallback values.

Math functions: `abs`, `floor`, `ceil`, `sqrt`, `round(x)`, `round(x, digits)`, `min`, `max`, `sum`, `gcd`, `lcm`, `pow`, `divmod`, `isqrt`, `log`, `exp`, `sin`, `cos`, `random()`, and the constant `pi`. `gcd` and `lcm` take whole numbers, either several of them or one list: `lcm([4, 6, 10])` is `60`. `pow(a, b, mod)` gives `a ** b % mod` without overflow, and `hex`, `oct` and `bin` write a whole number as text in base 16, 8 or 2.

### Exact fractions

Floats round: `0.1 + 0.2` is `0.30000000000000004`. When the answer has to be exact, use `fraction`:

```xe
third = fraction(1, 3)
print(third * 3)
print(fraction("0.1") + fraction("0.2"))
print(sum([fraction(1, 6), fraction(1, 3)]))
price = fraction("19.99")
print(price * 3, numerator(price), denominator(price))
```

This prints `1`, `3/10`, `1/2`, then `5997/100 1999 100`. `fraction(a, b)` is `a / b`, and `fraction(x)` turns a whole number, a float or text like `"3/4"` or `"0.25"` into a fraction. A fraction is always shown in lowest terms, and one that comes out whole, like `fraction(4, 2)`, is the whole number `2`.

`+`, `-`, `*`, `/`, `//`, `%` and `**` with a whole-number power keep fractions exact. Mixing a fraction with a float gives a float, so `third * 1.0` is `0.3333333333333333`. Comparisons are exact too: `fraction(1, 2) == 0.5` is true, but `fraction(1, 3) == 1 / 3` is false, because the float `1 / 3` is not exactly one third. `/` between two whole numbers still gives a float; fractions only come from `fraction()`.

The numerator is a 64-bit whole number and the denominator can be at most 4,294,967,295. A result outside that range raises an `OverflowError`. `to_json` does not accept fractions; convert them to text or multiply by `1.0` first.

## Text

Text values use double quotes. Escapes: `\n`, `\t`, `\r`, `\0`, `\\`, `\"`, `\'`, `\xHH` and `\uHHHH` (a character by its hex code, such as `"\u00e9"`). Any other escape is a compile error, so write `"\\d"` for a backslash followed by `d`.

```xe
name = "XE"
print("Hello " + name)
print("Count: " + 3) # + converts the other value to text
```

Text can be indexed and sliced by character, and compared alphabetically:

```xe
word = "héllo"
print(length(word), word[1], word[-1], word[1:3]) # 5 é o él
print("apple" < "banana")                        # true
```

f-strings put values into text. Any expression can go inside `{}`:

```xe
name = "Ada"
score = 41
print(f"{name} scored {score + 1} points")
```

Use <code v-pre>{{</code> and <code v-pre>}}</code> for literal braces.

Three quotes make text that spans several lines:

```xe
poem = """Roses are red,
violets are blue."""
print(poem)
```

`*` repeats text: `"ab" * 3` is `"ababab"`.

Text functions: `upper`, `lower`, `trim`, `replace(text, old, new)`, `split(text)`, `split(text, separator)`, `join(list, separator)`, `starts_with`, `ends_with`, `find(text, part)`. Text cannot be changed in place; these return new text.

## Booleans and truthiness

Any value can be used as a condition. `false`, `none`, `0`, `""`, `[]` and `{}` are false; everything else is true.

```xe
if [1, 2]:
    print("non-empty lists are truthy")
```

## none

`none` means "no value". Functions without a `return` value return it:

```xe
fun log(message):
    print(message)

result = log("hi")
print(result == none) # true
```

## Lists

```xe
items = [10, 20, 30]
print(items[0], items[-1]) # 10 30
print(items[1:])           # [20, 30]
print(items[::-1])         # [30, 20, 10]
print(index_of(items, 20)) # 1 (-1 if absent)
print(length(items))

items[1] = 99
items.append(40)           # same as append(items, 40)
last = items.pop()         # 40
items.insert(0, 5)
print(items)               # [5, 10, 99, 30]
print(99 in items)         # true
print(items.sort())        # sorts in place: [5, 10, 30, 99]
```

`sort()` also sorts lists of lists, item by item, and takes a `key` function to sort by:

```xe
pairs = [["b", 3], ["a", 9], ["c", 1]]
print(sort(pairs))                          # [["a", 9], ["b", 3], ["c", 1]]
print(sort(pairs, key = lambda p: p[1]))    # [["c", 1], ["b", 3], ["a", 9]]
```

`sorted()` returns a new sorted list and leaves the original alone. `min` and `max` also take a `key`:

```xe
words = ["pear", "fig", "banana"]
print(sorted(words), words)                 # ["banana", "fig", "pear"] ["pear", "fig", "banana"]
print(max(words, key = length))             # banana
print(min(pairs, key = lambda p: p[1]))     # ["c", 1]
```

`permutations`, `combinations` and `product` return every ordering, selection or pairing as a list of lists, in the same order as Python's `itertools`:

```xe
print(permutations([1, 2, 3], 2))   # [[1, 2], [1, 3], [2, 1], [2, 3], [3, 1], [3, 2]]
print(combinations("abc", 2))       # [["a", "b"], ["a", "c"], ["b", "c"]]
print(product([0, 1], "xy"))        # [[0, "x"], [0, "y"], [1, "x"], [1, "y"]]
```

`permutations(items)` without a length uses every item. All three stop with an error instead of building more than 10 million lists.

`*` repeats a list, which is handy for making a grid:

```xe
row = [0] * 4                             # [0, 0, 0, 0]
grid = [[0] * 4 for y in range(3)]        # 3 separate rows
```

`[[0] * 4] * 3` would hold the same row three times, so changing one row would change them all.

`any(list)` is `true` when some item is truthy, and `all(list)` when every item is (`all([])` is `true`):

```xe
print(any([x > 3 for x in [1, 5]]), all([x > 3 for x in [1, 5]]))   # true false
```

`list()` makes a new list from the items of anything you can loop over:

```xe
print(list("abc"))          # ["a", "b", "c"]
print(list(set([2, 1])))    # the set's items as a list
```

Other list functions: `remove(list, value)`, `reverse(list)`, `copy(list)`, `sum(list)` (a set works too), `min(list)`, `max(list)`, `range(...)`.

### Queues and heaps

A list works as a queue: `pop(list, 0)` and `insert(list, 0, item)` take constant time, so breadth-first search needs no special type:

```xe
queue = [start]
while queue:
    node = pop(queue, 0)
    ...
```

`heap_push(list, item)` and `heap_pop(list)` use a list as a min-heap (priority queue), like Python's `heapq`. `heap_pop` removes and returns the smallest item, and `list[0]` is the smallest without removing it. Items are compared like `sort()` compares them, so `[distance, node]` pairs come out by distance:

```xe
queue = [[0, "start"]]
heap_push(queue, [5, "b"])
heap_push(queue, [2, "a"])
print(heap_pop(queue), heap_pop(queue))   # [0, "start"] [2, "a"]
```

A sorted list is already a valid heap.

### Lists are shared

Assigning a list or passing it to a function does not copy it, as in Python:

```xe
fun add_item(list):
    list.append("new")

a = []
b = a
add_item(b)
print(a) # ["new"]
```

Use `copy(list)` when you need an independent copy. The same applies to maps and structs.

## Maps

Map keys can be numbers, text, booleans, or lists of these; `1` and `"1"` are different keys. Maps keep insertion order.

```xe
user = {
    "name": "Alice",
    "age": 30
}

print(user["name"], user.name) # text keys can also be read like fields
user["age"] += 1
user["admin"] = true

print(has_key(user, "age"), "age" in user)
print(keys(user))   # ["name", "age", "admin"]
remove(user, "admin")

for key in user:
    print(key, user[key])
```

`get(map, key, default)` reads a key, or gives `default` when the key is missing (`none` without a default). It makes counting short:

```xe
counts = {}
for word in split("a b a"):
    counts[word] = get(counts, word, 0) + 1
print(counts)   # {"a": 2, "b": 1}
```

`setdefault(map, key, default)` returns the value for `key`, storing `default` first when the key is missing. It groups items without checking for the key:

```xe
groups = {}
for word in ["apple", "avocado", "banana"]:
    append(setdefault(groups, word[0], []), word)
print(groups)
```

A list key is copied when it is stored, so changing the list afterwards does not change the key. This makes lists useful as positions on a grid:

```xe
grid = {}
grid[[2, 3]] = "#"
print(grid[[2, 3]], has_key(grid, [0, 0]))   # # false
```

## Sets

A set holds each item once and keeps insertion order. Items follow the same rules as map keys.

```xe
primes = {2, 3, 5, 3}      # {2, 3, 5}
last_digits = {n * n % 10 for n in range(10)}   # {0, 1, 4, 9, 6, 5}

seen = set()
print(add(seen, [0, 0]))   # true: it was new
print(add(seen, [0, 0]))   # false: it was already there
print([0, 0] in seen, length(seen))

letters = set("hello")     # {"h", "e", "l", "o"}
remove(letters, "h")
print(union(letters, ["x"]), intersection(letters, "low"), difference(letters, "l"))
```

An empty set is `set()`, because `{}` is an empty map. `set()` also takes a list, a map (its keys) or another set. Loop over a set with `for item in seen`.

## Structs

```xe
struct Point:
    x
    y

p = Point(10, 20)
print(p.x, p.y) # 10 20
p.x = 42
print(p)        # Point { x: 42, y: 20 }

print(Point(1, 2) == Point(1, 2)) # true: structs compare by value
```

Assigning a field that the struct does not declare is an error.

Fields can have defaults, and constructors accept field names as keyword arguments:

```xe
struct Account:
    owner
    balance = 0

a = Account("Ada")
b = Account(owner = "Bob", balance = 50)
```

Functions written inside a struct are its methods. The first parameter, usually called `self`, is the struct the method was called on:

```xe
struct Account:
    owner
    balance = 0

    fun deposit(self, amount):
        self.balance += amount
        return self

    fun describe(self):
        return f"{self.owner}: {self.balance}"

a = Account("Ada")
a.deposit(30).deposit(12)
print(a.describe()) # Ada: 42
```

## Enums

An enum is a type with a fixed set of variants. Variants can have fields:

```xe
enum Status:
    Active
    Banned(reason)

user = Status.Banned("spam")
print(user)          # Status.Banned(reason: "spam")
print(user.reason)   # spam
print(Status.Active == Status.Active) # true
```

Enum values cannot be changed. Variants without fields can be used as map keys, and an enum can have methods just like a struct. Use [`match`](/guide/control-flow#match) to handle each variant.

## Conversion rules

`convert(value, target)` supports three targets:

```xe
print(convert("42", "number"))
print(convert(123, "text"))
print(convert("", "boolean"))
```

- text to number must parse successfully; otherwise it is a runtime error
- booleans convert to `1` or `0`
- `"boolean"` uses truthiness

## Equality and comparison

- `==` and `!=` compare values deeply. Values of different kinds are never equal: `true == 1` is `false`.
- `<`, `>`, `<=` and `>=` compare two numbers or two texts. Comparing a number with text is an error.

## Printing

`print` shows text as-is, but inside lists and maps text is quoted so that `1` and `"1"` look different:

```xe
print("a", ["a", 1], {"k": "v"}) # a ["a", 1] {"k": "v"}
```

## Next steps

- Continue with [Control Flow](/guide/control-flow)
- Or jump to [Functions and Scope](/guide/functions-and-scope)
