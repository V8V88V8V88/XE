# Examples

These examples map directly to files in the repository's `examples/` directory.

## Hello World

Source: `examples/hello.xe`

```xe
print("Hello, World!")
```

## Functions and repeat

Source: `examples/functions.xe`

```xe
fun greet(name):
    print("Hello " + name)
    return 0

greet("World")

repeat 3 times:
    print("XE is cool!")
```

## While loop

Source: `examples/while_loop.xe`

```xe
count = 0

while count < 5:
    print(count)
    count = count + 1
```

## For loop

Source: `examples/for_loop.xe`

```xe
total = 0

for item in [1, 2, 3, 4]:
    total = total + item

print(total)
```

## Elif chain

Source: `examples/elif.xe`

```xe
score = 82

if score >= 90:
    print("A")
elif score >= 80:
    print("B")
else:
    print("Keep going")
```

## Lists

Source: `examples/lists.xe`

```xe
fruits = ["apple", "banana", "cherry"]
print("First fruit: " + fruits[0])
print("Second fruit: " + fruits[1])
print("List length: " + convert(length(fruits), "text"))

numbers = [10, 20, 30]
print(numbers[0] + numbers[1])
```

## Input demo

Source: `examples/input_demo.xe`

```xe
name = input("Enter your name: ")
print("Hello, " + name)

age_text = input("Enter your age: ")
age = convert(age_text, "number")
next_year = age + 1
print("Next year you will be: " + convert(next_year, "text"))
```

## Built-ins

Source: `examples/builtins.xe`

```xe
print("length of 'hello':", length("hello"))
print("length of [1, 2, 3]:", length([1, 2, 3]))
print("type of 42:", type(42))
print("type of 'hello':", type("hello"))
print("type of true:", type(true))

x = convert("100", "number")
print("converted:", x + 5)
```

## Fibonacci

Source: `examples/fib.xe`

```xe
fun fib(n):
    if n <= 1:
        return n
    return fib(n - 1) + fib(n - 2)

print(fib(10))
```

## Modules

Source folder: `examples/modules/`

Files:

- `main.xe` (entry)
- `math_utils.xe`
- `strings.xe`

`main.xe`
```xe
from math_utils import double
from strings import shout

result = double(21)
print(shout(convert(result, "text")))
```

`math_utils.xe`
```xe
fun double(n):
    return n * 2
```

`strings.xe`
```xe
fun shout(value):
    return value + "!"
```

Run it:

```bash
xe run examples/modules/main.xe
```

`math_utils_test.xe` tests the two modules. `xe test` finds every file ending in `_test.xe`:

```xe
from math_utils import double
from strings import shout

assert_equal(double(21), 42)
assert_equal(double(-3), -6)
assert_equal(double(0.5), 1.0, "double works on floats")
assert_equal(shout("hi"), "hi!")
assert(double(2) > 2, "double grows positive numbers")
```

```bash
xe test examples
```

## Float equality

Source: `examples/floats.xe`

Numbers compare exactly, the same way map keys and sets do. Compare float results with a
tolerance instead of `==`.

```xe
total = 0.1 + 0.2
print("0.1 + 0.2 =", total)
print("exactly 0.3?", total == 0.3)
print("close to 0.3?", abs(total - 0.3) < 1e-9)

prices = {0.3: "thirty cents"}
print("found as a key?", has_key(prices, total))
print("rounded key found?", has_key(prices, round(total * 100) / 100))

print("3 == 3.0?", 3 == 3.0)
```

Output:

```text
0.1 + 0.2 = 0.30000000000000004
exactly 0.3? false
close to 0.3? true
found as a key? false
rounded key found? true
3 == 3.0? true
```

## Hashing and secure tokens

Source: `examples/hashing.xe`

```xe
message = "hello, XE"
print("sha256:", sha256(message))
print("sha384:", sha384(message))
print("md5:   ", md5(message))

encoded = base64_encode(message)
print("base64:", encoded, "->", base64_decode(encoded))

bytes = to_bytes("Hi")
print("bytes", bytes, "as base64:", base64_encode(bytes))

saved = sha256("file contents v1")
print("unchanged?", sha256("file contents v1") == saved)
print("changed?", sha256("file contents v2") != saved)

token = base64_encode(random_bytes(24))
print("new token has", length(token), "characters")
pin = floor(secure_random() * 9000) + 1000
print("pin is 4 digits?", pin >= 1000 and pin <= 9999)
```

Output:

```text
sha256: 5672a5eebbe5cd6bde754f8dc2f3826c788c62b3a8f8e45021e4229844b92226
sha384: dabbb7fc767b73829afa1988300603f0dedf743f7b21610e1eb4e06ec29de5d287683b98d99b8c4abef2beebb872ae2c
md5:    27859ef31c4e578e8ba8b87f5b2c3689
base64: aGVsbG8sIFhF -> hello, XE
bytes [72, 105] as base64: SGk=
unchanged? true
changed? true
new token has 32 characters
pin is 4 digits? true
```

## A program with its tests

Source: `examples/receipt.xe`

```xe
prices = {"apple": 3, "bread": 5, "milk": 2}

fun parse_order(line):
    parts = split(trim(line))
    return [parts[0], parse_int(parts[1])]

fun total(orders):
    return sum(prices[name] * count for name, count in orders)

fun main():
    orders = [parse_order(line) for line in ["apple 4", "milk 2", "bread 1"]]
    for name, count in orders:
        print(f"{name:<6} x{count}  {prices[name] * count}")
    print("total", total(orders))

test "parse_order reads a name and a count":
    assert_equal(parse_order(" milk 3 "), ["milk", 3])

test "total multiplies by the price":
    assert_equal(total([["apple", 2], ["milk", 1]]), 8)

test "an empty order costs nothing":
    assert_equal(total([]), 0)
```

`xe run examples/receipt.xe` calls `main()`:

```text
apple  x4  12
milk   x2  4
bread  x1  5
total 21
```

`xe test examples/receipt.xe` runs each test block on its own instead:

```text
test examples/receipt.xe: parse_order reads a name and a count ... ok (0.00s)
test examples/receipt.xe: total multiplies by the price ... ok (0.00s)
test examples/receipt.xe: an empty order costs nothing ... ok (0.00s)

test result: ok. 3 passed; 0 failed
```

## More practice examples

### Factorial

```xe
fun factorial(n):
    if n <= 0:
        return 1
    return n * factorial(n - 1)

print(factorial(5))
```

### Nested if

```xe
age = 20
has_ticket = true

if age >= 18:
    if has_ticket:
        print("You can enter")
    else:
        print("Need a ticket")
else:
    print("Must be 18 or older")
```

### Sum 1 to N

```xe
fun sum_to_n(n):
    if n <= 0:
        return 0
    return n + sum_to_n(n - 1)

print(sum_to_n(10))
```

## Advanced & Practical Examples

### To-Do List Manager

Source: `examples/todo.xe`

A simple interactive task manager demonstrating list operations, loops, and user input.

```xe
tasks = []
print("--- XE To-Do List Manager ---")

running = true
while running:
    print("")
    print("You have " + convert(length(tasks), "text") + " task(s):")

    if length(tasks) == 0:
        print("(None)")
    else:
        for t in tasks:
            print("- " + t)

    print("")
    print("1. Add task")
    print("2. Clear all")
    print("3. Exit")

    write("Choose an option: ")
    choice = read_line()

    if choice == "1":
        new_task = input("What needs to be done? ")
        tasks = tasks + [new_task]
        print("Task added!")
    elif choice == "2":
        tasks = []
        print("List cleared.")
    elif choice == "3" or choice == none:
        running = false
    else:
        print("Invalid choice, try again.")

print("Goodbye!")
```

### Dark Forest Adventure

Source: `examples/adventure.xe`

A choice-based mini-game showing how to use flags and nested conditionals for game logic.
`read_line()` returns `none` at the end of input, so the game also stops when input runs out.

```xe
print("Welcome to the Dark Forest!")
print("You are a traveler searching for the Lost Gem.")

playing = true
has_coin = false

while playing:
    print("")
    print("You are at a clearing. What do you do?")
    print("1. Go North into the dense woods")
    print("2. Go South towards the whispering river")
    print("3. Check your pockets")
    print("4. Give up and go home")

    write("> ")
    choice = read_line()

    if choice == none:
        print("")
        playing = false
    elif choice == "1":
        print("A giant spider blocks your path!")
        if has_coin:
            print("You throw your shiny coin at it. The spider is confused.")
            print("You run past it and find the Lost Gem! YOU WIN!")
            playing = false
        else:
            print("You have nothing to defend yourself with. You retreat.")

    elif choice == "2":
        if has_coin:
            print("The river is beautiful, but you've already found what it hides.")
        else:
            print("You find a shiny gold coin at the riverbank!")
            has_coin = true

    elif choice == "3":
        if has_coin:
            print("You have a shiny gold coin.")
        else:
            print("Your pockets are empty.")

    elif choice == "4":
        print("The forest wins this time. Goodbye!")
        playing = false

    else:
        print("You wander in circles...")

print("--- Game Over ---")
```

### Unit Converter

Source: `examples/converter.xe`

A practical tool for temperature and distance conversions.

```xe
print("--- XE Unit Converter ---")

running = true
while running:
    print("")
    print("1. Celsius to Fahrenheit")
    print("2. Kilometers to Miles")
    print("3. Quit")

    write("Select a conversion: ")
    choice = read_line()

    if choice == none:
        print("")
        running = false
    elif choice == "1":
        c_text = input("Enter temperature in Celsius: ")
        c = convert(c_text, "number")
        f = (c * 9 / 5) + 32
        print(c_text + " C is " + convert(f, "text") + " F")

    elif choice == "2":
        km_text = input("Enter distance in Kilometers: ")
        km = convert(km_text, "number")
        mi = km * 0.621371
        print(km_text + " km is approximately " + convert(mi, "text") + " miles")

    elif choice == "3":
        running = false

    else:
        print("Invalid option.")

print("Goodbye!")
```

### Palindrome Checker

Source: `examples/palindrome.xe`

Checks if a word reads the same forwards and backwards, demonstrating string indexing and reversal logic.

```xe
print("--- Palindrome Checker ---")
word = input("Enter a word: ")

reversed_word = ""
length_word = length(word)

i = length_word - 1
while i >= 0:
    reversed_word = reversed_word + word[i]
    i = i - 1

print("Reversed: " + reversed_word)

if word == reversed_word:
    print("Yes, '" + word + "' is a palindrome!")
else:
    print("No, '" + word + "' is not a palindrome.")
```

### Student Grade System

Source: `examples/grades.xe`

Collects grades for multiple subjects, calculates the average, and determines pass/fail status.

```xe
print("--- XE Grade System ---")

student_name = input("Student Name: ")
num_subjects_text = input("Number of subjects: ")
num_subjects = convert(num_subjects_text, "number")

grades = []
total = 0

i = 0
while i < num_subjects:
    prompt = "Grade for subject " + convert(i + 1, "text") + ": "
    grade_text = input(prompt)
    grade = convert(grade_text, "number")
    grades = grades + [grade]
    total = total + grade
    i = i + 1

if num_subjects > 0:
    average = total / num_subjects
    print("")
    print("Student: " + student_name)
    print("Average: " + convert(average, "text"))

    if average >= 50:
        print("Status: PASSED")
    else:
        print("Status: FAILED")
else:
    print("No subjects entered.")
```

### Prime Numbers

Source: `examples/prime_numbers.xe`

Finds all prime numbers up to a user-specified limit using nested loops.

```xe
limit_text = input("Enter a limit to find primes: ")
limit = convert(limit_text, "number")

print("Prime numbers up to " + limit_text + ":")

n = 2
while n <= limit:
    is_prime = true
    d = 2
    while d * d <= n:
        if n % d == 0:
            is_prime = false
        d = d + 1

    if is_prime:
        print(n)

    n = n + 1
```

### Multiplication Table

Source: `examples/multiplication_table.xe`

Generates a multiplication grid of a given size.

```xe
size_text = input("Enter table size (e.g., 10): ")
size = convert(size_text, "number")

print("--- Multiplication Table ---")

y = 1
while y <= size:
    row = ""
    x = 1
    while x <= size:
        val = x * y
        row = row + convert(val, "text") + " "
        x = x + 1
    print(row)
    y = y + 1
```

## Language Features in Action

These longer examples put several language features to work together.

### Word Counter

Source: `examples/word_count.xe`

Counts words in a text: text functions (`lower`, `replace`, `split`), a map that keeps words in the order they first appeared, `in`, `+=`, slicing, and `sort`.

```xe
# Word counter: text functions, maps that keep insertion order, and sorting.

text = "The quick brown fox jumps over the lazy dog. The dog sleeps, the fox runs!"

# Normalize: lowercase and strip punctuation
clean = lower(text)
for mark in [".", ",", "!", "?"]:
    clean = replace(clean, mark, "")

words = clean.split()
counts = {}
for word in words:
    if word in counts:
        counts[word] += 1
    else:
        counts[word] = 1

print("Words:", length(words), "- unique:", length(counts))

# Words in the order they first appeared
print("First seen:", keys(counts)[:5])

# The three most common words
remaining = copy(counts)
repeat 3 times:
    best = none
    for word in remaining:
        if best == none or remaining[word] > remaining[best]:
            best = word
    print(best + ":", remaining[best])
    remove(remaining, best)

# Alphabetical list of words used once
once = []
for word in counts:
    if counts[word] == 1:
        once.append(word)
print("Used once:", join(sort(once), ", "))
```

Output:

```text
Words: 15 - unique: 10
First seen: ["the", "quick", "brown", "fox", "jumps"]
the: 4
fox: 2
dog: 2
Used once: brown, jumps, lazy, over, quick, runs, sleeps
```

### Bank Account

Source: `examples/bank_account.xe`

Structs with a list field, shared values (functions change the account passed to them), and `try` / `catch` with `error(...)` so one failed request does not stop the program.

```xe
# Bank account: structs, shared values, and error handling with try / catch.

struct Account:
    owner
    balance
    history

fun open_account(owner, amount):
    return Account(owner, amount, ["opened with " + convert(amount, "text")])

fun deposit(account, amount):
    if amount <= 0:
        error("deposit must be positive")
    account.balance += amount
    account.history.append("deposit " + convert(amount, "text"))

fun withdraw(account, amount):
    if amount > account.balance:
        error("insufficient funds: balance is " + convert(account.balance, "text"))
    account.balance -= amount
    account.history.append("withdraw " + convert(amount, "text"))

fun transfer(source, target, amount):
    withdraw(source, amount)
    deposit(target, amount)

alice = open_account("Alice", 100)
bob = open_account("Bob", 20)

transfer(alice, bob, 30)
print(alice.owner, alice.balance, "|", bob.owner, bob.balance)

# Each request either succeeds or is reported, and the program keeps going
requests = [
    {"account": bob, "action": "withdraw", "amount": 500},
    {"account": alice, "action": "deposit", "amount": -5},
    {"account": alice, "action": "withdraw", "amount": 50}
]
for request in requests:
    account = request.account
    try:
        if request.action == "deposit":
            deposit(account, request.amount)
        else:
            withdraw(account, request.amount)
        print("ok:", account.owner, "now has", account.balance)
    catch err:
        print("failed for", account.owner + ":", err)

print("Alice history:", alice.history)
```

Output:

```text
Alice 70 | Bob 50
failed for Bob: insufficient funds: balance is 50
failed for Alice: deposit must be positive
ok: Alice now has 20
Alice history: ["opened with 100", "withdraw 30", "withdraw 50"]
```

### Functional Toolkit

Source: `examples/functional.xe`

Functions as values: `map`, `filter` and `reduce` written in XE, functions that return functions (`make_multiplier`, `compose`), built-ins passed as values, and a map of lambdas.

```xe
# Functions are values: pass them around, return them, and write them inline with lambda.

fun map_list(f, items):
    out = []
    for item in items:
        out.append(f(item))
    return out

fun filter_list(keep, items):
    out = []
    for item in items:
        if keep(item):
            out.append(item)
    return out

fun reduce(f, items, start):
    total = start
    for item in items:
        total = f(total, item)
    return total

fun compose(f, g):
    return lambda x: f(g(x))

fun make_multiplier(factor):
    return lambda x: x * factor

numbers = range(1, 11)

squares = map_list(lambda n: n ** 2, numbers)
evens = filter_list(lambda n: n % 2 == 0, numbers)
total = reduce(lambda a, b: a + b, numbers, 0)
print("squares:", squares)
print("evens:", evens)
print("sum:", total, "- same as sum():", sum(numbers))

triple = make_multiplier(3)
triple_then_square = compose(lambda x: x * x, triple)
print("triple(4) =", triple(4), "- square(triple(4)) =", triple_then_square(4))

# Built-in functions are values too
words = ["xe", "lambda", "map"]
print(map_list(upper, words), map_list(length, words))

# A table of operations
operations = {
    "add": lambda a, b: a + b,
    "sub": lambda a, b: a - b,
    "pow": lambda a, b: a ** b
}
for name in operations:
    print(name, operations[name](2, 5))
```

Output:

```text
squares: [1, 4, 9, 16, 25, 36, 49, 64, 81, 100]
evens: [2, 4, 6, 8, 10]
sum: 55 - same as sum(): 55
triple(4) = 12 - square(triple(4)) = 144
["XE", "LAMBDA", "MAP"] [2, 6, 3]
add 7
sub -3
pow 32
```

### Journal

Source: `examples/journal.xe`

Reads command-line arguments with `args()` and keeps a journal in a text file with `file_exists`, `write_file`, `append_file` and `read_file`.

```xe
# Journal: files and command-line arguments.
# Usage: xe run examples/journal.xe <file> [entry...]

fun count_of(n, singular, plural):
    if n == 1:
        return "1 " + singular
    return convert(n, "text") + " " + plural

if length(args()) == 0:
    print("usage: xe run examples/journal.xe <file> [entry...]")
    exit(1)

path = args()[0]
entries = args()[1:]

if not file_exists(path):
    write_file(path, "# Journal\n")
    print("Created", path)

for entry in entries:
    append_file(path, "- " + entry + "\n")
print("Added", count_of(length(entries), "entry", "entries"))

lines = split(trim(read_file(path)), "\n")
items = lines[1:]
print("The journal has", count_of(length(items), "entry", "entries") + ":")
for i in range(length(items)):
    print(convert(i + 1, "text") + ".", items[i][2:])
```

Run it with a file name and some entries:

```bash
xe run examples/journal.xe journal.txt "learned XE" "wrote a parser"
xe run examples/journal.xe journal.txt "fixed a bug"
```

Output of the second run:

```text
Added 1 entry
The journal has 3 entries:
1. learned XE
2. wrote a parser
3. fixed a bug
```

### Game of Life

Source: `examples/game_of_life.xe`

Conway's Game of Life on a small board: nested lists, `range`, `continue`, and `%` that wraps negative numbers around (`(0 - 1) % 6` is `5`).

```xe
# Conway's Game of Life: nested lists, range, and a board that wraps around.

fun make_board(rows, cols, cells):
    board = []
    for r in range(rows):
        row = []
        for c in range(cols):
            row.append([r, c] in cells)
        board.append(row)
    return board

fun live_neighbours(board, r, c):
    rows = length(board)
    cols = length(board[0])
    count = 0
    for dr in [-1, 0, 1]:
        for dc in [-1, 0, 1]:
            if dr == 0 and dc == 0:
                continue
            # % wraps around: (0 - 1) % rows is the last row
            if board[(r + dr) % rows][(c + dc) % cols]:
                count += 1
    return count

fun step(board):
    next_board = []
    for r in range(length(board)):
        row = []
        for c in range(length(board[r])):
            n = live_neighbours(board, r, c)
            alive = board[r][c]
            row.append(n == 3 or (alive and n == 2))
        next_board.append(row)
    return next_board

fun show(board, generation):
    print("Generation", generation)
    for row in board:
        line = ""
        for cell in row:
            if cell:
                line += "#"
            else:
                line += "."
        print(line)

glider = [[0, 1], [1, 2], [2, 0], [2, 1], [2, 2]]
board = make_board(6, 6, glider)
for generation in range(4):
    show(board, generation)
    board = step(board)
```

The first two generations of the output:

```text
Generation 0
.#....
..#...
###...
......
......
......
Generation 1
......
#.#...
.##...
.#....
......
......
```

### Library

Source: `examples/library.xe`

A small library catalog: a struct with default field values and methods, f-strings, conditional expressions, keyword arguments, returning and unpacking two values, `enumerate`, `items`, and list and map comprehensions.

```xe
struct Book:
    title
    author
    year
    copies = 1
    loaned = 0

    fun available(self):
        return self.copies - self.loaned

    fun lend(self, count = 1):
        if count > self.available():
            error(f"only {self.available()} of '{self.title}' left")
        self.loaned += count
        return self

    fun describe(self):
        status = "available" if self.available() > 0 else "all loaned"
        return f"{self.title} by {self.author} ({self.year}), {status}"

fun oldest_and_newest(books):
    years = [book.year for book in books]
    return min(years), max(years)

books = [
    Book("Dune", "Frank Herbert", 1965, copies = 3),
    Book("Neuromancer", "William Gibson", 1984),
    Book("Hyperion", "Dan Simmons", 1989, copies = 2),
]

books[1].lend()
books[0].lend(count = 2)

for i, book in enumerate(books, 1):
    print(f"{i}. {book.describe()}")

oldest, newest = oldest_and_newest(books)
print(f"Years: {oldest} to {newest}")

by_author = {book.author: book.title for book in books}
for author, title in items(by_author):
    print(f"{author} wrote {title}")

in_stock = [book.title for book in books if book.available() > 0]
print("In stock:", join(in_stock, ", "))
print("Total copies:", sum(book.copies for book in books))

try:
    books[1].lend()
catch err:
    print("Could not lend:", err)
```

Output:

```text
1. Dune by Frank Herbert (1965), available
2. Neuromancer by William Gibson (1984), all loaned
3. Hyperion by Dan Simmons (1989), available
Years: 1965 to 1989
Frank Herbert wrote Dune
William Gibson wrote Neuromancer
Dan Simmons wrote Hyperion
In stock: Dune, Hyperion
Total copies: 6
Could not lend: only 0 of 'Neuromancer' left
```

### Shapes and Commands

Source: `examples/shapes_match.xe`

Enums with fields and methods, and `match` with enum variant patterns, guards, a list pattern with `*rest`, and plain variants.

```xe
enum Shape:
    Circle(radius)
    Rect(width, height)
    Point

    fun area(self):
        match self:
            case Shape.Circle(r):
                return 3.14159 * r * r
            case Shape.Rect(w, h):
                return w * h
            case _:
                return 0

    fun name(self):
        match self:
            case Shape.Rect(w, h) if w == h:
                return "square"
            case Shape.Rect(_, _):
                return "rectangle"
            case Shape.Circle(_):
                return "circle"
            case Shape.Point:
                return "point"

enum Command:
    Add(shape)
    Remove(index)
    Clear

fun run(shapes, command):
    match command:
        case Command.Add(shape):
            shapes.append(shape)
        case Command.Remove(index) if -length(shapes) <= index < length(shapes):
            pop(shapes, index)
        case Command.Remove(index):
            print(f"no shape at {index}")
        case Command.Clear:
            while length(shapes) > 0:
                pop(shapes)

shapes = []
commands = [
    Command.Add(Shape.Circle(1)),
    Command.Add(Shape.Rect(2, 3)),
    Command.Add(Shape.Rect(width = 4, height = 4)),
    Command.Add(Shape.Point),
    Command.Remove(9),
]
for command in commands:
    run(shapes, command)

for shape in shapes:
    print(f"{shape.name()}: {round(shape.area(), 2)}")

match shapes:
    case [first, *rest]:
        print(f"first is a {first.name()}, then {length(rest)} more")

counts = {}
for shape in shapes:
    kind = shape.name()
    counts[kind] = counts[kind] + 1 if kind in counts else 1
print(counts)

run(shapes, Command.Clear)
print(length(shapes), "shapes left")
```

Output:

```text
no shape at 9
circle: 3.14
rectangle: 6
square: 16
point: 0
first is a circle, then 3 more
{"circle": 1, "rectangle": 1, "square": 1, "point": 1}
0 shapes left
```


### Inventory

Source: `examples/inventory.xe`

Written types on struct fields, enum variants and functions. A value that does not fit raises a `TypeError`, and running out of stock raises an error kind of its own.

```xe
enum Change:
    Add(count: int)
    Remove(count: int)
    Rename(name: text)

struct Item:
    name: text
    price: number
    count: int = 0
    note: text or none = none

    fun value(self) -> number:
        return self.price * self.count

fun apply(item: Item, change: Change) -> text:
    match change:
        case Change.Add(count):
            item.count += count
            return f"added {count}, now {item.count}"
        case Change.Remove(count) if count > item.count:
            error(f"only {item.count} left", "StockError")
        case Change.Remove(count):
            item.count -= count
            return f"removed {count}, now {item.count}"
        case Change.Rename(name):
            old = item.name
            item.name = name
            return f"{old} is now {name}"

lamp = Item("lamp", 19.5, note="by the window")
steps = [Change.Add(10), Change.Remove(3), Change.Remove(50), Change.Rename("desk lamp")]
for step in steps:
    try:
        print(apply(lamp, step))
    catch StockError as problem:
        print("not possible:", problem)

print(f"{lamp.name}: {lamp.count} pieces worth {lamp.value()}")

for count in from_json("[12, \"twelve\", 2.5]"):
    try:
        lamp.count = count
        print("count is", lamp.count)
    catch TypeError as problem:
        print(problem)
```

Output:

```text
added 10, now 10
removed 3, now 7
not possible: only 7 left
lamp is now desk lamp
desk lamp: 7 pieces worth 136.5
count is 12
field 'count' of 'Item' must be int, got text
field 'count' of 'Item' must be int, got 2.5
```

### Maze

Source: `examples/maze.xe`

Finds the shortest way through a maze. Places are `[row, column]` lists, used directly as map keys and set items.

```xe
maze = [
    "#########",
    "#S..#...#",
    "#.#.#.#.#",
    "#.#...#.#",
    "#.#####.#",
    "#......E#",
    "#########",
]

fun find(mark):
    for row, line in enumerate(maze):
        for column, cell in enumerate(line):
            if cell == mark:
                return [row, column]

fun shortest_path(start, goal):
    came_from = {start: none}
    waiting = [start]
    for place in waiting:
        if place == goal:
            break
        row, column = place
        for next in [[row - 1, column], [row + 1, column], [row, column - 1], [row, column + 1]]:
            if maze[next[0]][next[1]] != "#" and next not in came_from:
                came_from[next] = place
                append(waiting, next)
    path = []
    place = goal
    while place != none:
        append(path, place)
        place = came_from[place]
    return path[::-1]

path = shortest_path(find("S"), find("E"))
on_path = set(path)
for row, line in enumerate(maze):
    shown = ["o" if [row, column] in on_path and cell == "." else cell for column, cell in enumerate(line)]
    print(join(shown, ""))
print("steps:", length(path) - 1)
```

Output:

```text
#########
#S..#...#
#o#.#.#.#
#o#...#.#
#o#####.#
#ooooooE#
#########
steps: 10
```

### Primes in Parallel

Source: `examples/parallel_primes.xe`

Splits a long calculation into blocks and counts the primes of several blocks at the same time with `parallel`.

```xe
fun is_prime(n: int) -> boolean:
    if n < 2:
        return false
    for d in range(2, isqrt(n) + 1):
        if n % d == 0:
            return false
    return true

fun count_primes(block):
    start, stop = block
    return length([n for n in range(start, stop) if is_prime(n)])

size = 50000
blocks = [[start, start + size] for start in range(0, 400000, size)]
counts = parallel(count_primes, blocks)

for block, count in zip(blocks, counts):
    print(f"{block[0]:>6} to {block[1]:>6} {count:>6}")
print("primes below 400000:", sum(counts))
```

The results come back in the order of the blocks:

```text
     0 to  50000   5133
 50000 to 100000   4459
100000 to 150000   4256
150000 to 200000   4136
200000 to 250000   4060
250000 to 300000   3953
300000 to 350000   3980
350000 to 400000   3883
primes below 400000: 33860
```

### Worker Pool

Source: `examples/worker_pool.xe`

Three cooks take orders from one channel and put the finished dishes into another. Closing the first channel tells them to go home.

```xe
orders = channel(4)
results = channel()

fun cook(name):
    while true:
        order = receive(orders)
        if order == none:
            return f"{name} is finished"
        dish, minutes = order
        if minutes <= 0:
            send(results, {"dish": dish, "problem": "no cooking time"})
            continue
        sleep(minutes / 100)
        send(results, {"dish": dish, "minutes": minutes})

menu = [["soup", 4], ["bread", 6], ["salad", 0], ["pasta", 5], ["cake", 9]]
cooks = [spawn(cook, name) for name in ["Ada", "Bob", "Cleo"]]
for order in menu:
    send(orders, order)
close(orders)
for line in wait(cooks):
    print(line)
close(results)

ready = []
result = receive(results)
while result != none:
    append(ready, result)
    result = receive(results)
for result in sorted(ready, key=lambda r: r["dish"]):
    if "problem" in result:
        print(result["dish"], "failed:", result["problem"])
    else:
        print(result["dish"], "took", result["minutes"], "minutes")
```

The dishes are sorted at the end, because the order in which they finish can change:

```text
Ada is finished
Bob is finished
Cleo is finished
bread took 6 minutes
cake took 9 minutes
pasta took 5 minutes
salad failed: no cooking time
soup took 4 minutes
```

## Command-line tools

These programs are meant to be run from a terminal. The ones that read flags with `flags`
list them when you add `--help`.

### Sales Report

Source: `examples/sales_report.xe`

Adds up one CSV column, grouped by another, across any number of files. Rows with a bad
number are skipped with a warning, and `--out` writes the totals as CSV instead of a table.

```xe
opts, files = flags({"by": "item", "sum": "amount", "top": 0, "out": none, "verbose": false})

if opts.verbose:
    log_level("debug")

if length(files) == 0:
    log_error("give one or more CSV files; run with --help to see the flags")
    exit(2)

totals = {}
skipped = 0
for path in files:
    if not file_exists(path):
        log_warn("skipping", path, "because it does not exist")
        continue
    rows = from_csv(read_file(path), true)
    log_debug("read", length(rows), "rows from", path)
    if length(rows) == 0:
        continue
    for column in [opts.by, opts.sum]:
        if column not in rows[0]:
            log_error(path, "has no column named", column)
            exit(2)
    for number, row in enumerate(rows, 2):
        if row[opts.sum] == none:
            log_warn(f"{path} line {number} has no {opts.sum}")
            skipped += 1
            continue
        try:
            amount = convert(row[opts.sum], "number")
        catch ValueError:
            log_warn(f"{path} line {number}: '{row[opts.sum]}' is not a number")
            skipped += 1
            continue
        group = row[opts.by]
        totals[group] = get(totals, group, 0) + amount

ranked = sorted(items(totals), key = lambda pair: 0 - pair[1])
if opts.top > 0:
    ranked = ranked[:opts.top]

if opts.out != none:
    write_file(opts.out, to_csv([[opts.by, opts.sum]] + ranked))
    log_info("wrote", length(ranked), "rows to", opts.out)
else:
    width = max([length(opts.by)] + [length(pair[0]) for pair in ranked])
    print(pad_right(opts.by, width), opts.sum)
    for pair in ranked:
        print(pad_right(pair[0], width), pair[1])

if skipped == 1:
    log_warn("skipped 1 row with a bad", opts.sum)
elif skipped > 1:
    log_warn("skipped", skipped, "rows with a bad", opts.sum)
```

With a `jan.csv` like this:

```text
date,item,region,amount
2026-12-01,tea,north,20
2026-12-01,cake,south,50
2026-12-02,tea,south,15.5
2026-12-02,"milk, oat",north,8
2026-12-03,cake,north,oops
```

`xe run examples/sales_report.xe jan.csv` prints the table to standard output and the
warnings to standard error, so `> totals.txt` keeps only the table:

```text
2026-12-18T10:15:02Z WARN  jan.csv line 6: 'oops' is not a number
item      amount
cake      50
tea       35.5
milk, oat 8
2026-12-18T10:15:02Z WARN  skipped 1 row with a bad amount
```

`--by region --top 1` gives only the region with the largest total, and a mistyped flag
such as `--topp 3` stops with exit code 2:

```text
sales_report: unknown flag '--topp'; the flags are --by, --sum, --top, --out, --verbose
Run 'sales_report --help' to see the flags.
```

### Log Summary

Source: `examples/log_summary.xe`

Counts the lines of each level in log files written by the log functions, from a chosen
level up. `--match` keeps only messages that match a regular expression, and `--show`
prints the lines themselves.

```xe
opts, files = flags({"level": "info", "match": none, "show": false})

levels = ["DEBUG", "INFO", "WARN", "ERROR"]
wanted = upper(opts.level)
if wanted not in levels:
    log_error("unknown level", opts.level, "- use debug, info, warn or error")
    exit(2)
lowest = index_of(levels, wanted)

if length(files) == 0:
    log_error("give one or more log files; run with --help to see the flags")
    exit(2)

counts = {}
first = none
last = none
for path in files:
    if not is_file(path):
        log_warn("skipping", path, "because it is not a file")
        continue
    for line in read_lines(path):
        found = regex_find(line, "^(\\S+) +(DEBUG|INFO|WARN|ERROR) +(.*)$")
        if found == none:
            continue
        stamp, level, message = found[1], found[2], found[3]
        if index_of(levels, level) < lowest:
            continue
        if opts.match != none and not regex_test(message, opts.match):
            continue
        counts[level] = get(counts, level, 0) + 1
        if first == none:
            first = stamp
        last = stamp
        if opts.show:
            print(line)

if length(counts) == 0:
    print("no matching lines")
    exit(1)

print("from", first, "to", last)
for level in levels:
    if level in counts:
        print(pad_right(level, 6), counts[level])
```

For a `server.log` with one line of each level, `xe run examples/log_summary.xe --level warn --show server.log` prints:

```text
2026-12-18T10:01:00Z WARN  slow request /api/orders took 2.3s
2026-12-18T10:02:00Z ERROR database timeout on /api/orders
from 2026-12-18T10:01:00Z to 2026-12-18T10:02:00Z
WARN   1
ERROR  1
```

### World Clock

Source: `examples/world_clock.xe`

Shows a moment at several offices and whether they are open. Without `--at` it shows the current time.

```xe
opts, _ = flags({"at": "now", "zone": "UTC"})

offices = {
    "San Francisco": "-08:00",
    "London": "+00:00",
    "Bengaluru": "+05:30",
    "Tokyo": "+09:00",
}

fun moment(text, zone):
    if text == "now":
        return time()
    parts = regex_find(text, "^(\\d+)-(\\d+)-(\\d+) (\\d+):(\\d+)$")
    if parts == none:
        log_error("write --at like \"2026-12-25 09:00\"")
        exit(2)
    year, month, day, hour, minute = [convert(part, "number") for part in parts[1:]]
    return timestamp(year, month, day, hour, minute, 0, zone)

now = moment(opts.at, opts.zone)
for city, offset in items(offices):
    hour = date(now, offset)["hour"]
    state = "open" if 9 <= hour < 17 else "closed"
    print(pad_right(city, 14), format_date(now, "%a %d %b %H:%M %z", offset), state)
```

`xe run examples/world_clock.xe --at "2026-12-25 09:00" --zone +05:30` prints:

```text
San Francisco  Thu 24 Dec 19:30 -0800 closed
London         Fri 25 Dec 03:30 +0000 closed
Bengaluru      Fri 25 Dec 09:00 +0530 open
Tokyo          Fri 25 Dec 12:30 +0900 open
```

### Site Check

Source: `examples/site_check.xe`

Asks for several web pages at the same time and exits with code 1 if one of them fails, so it can be used in scripts.

```xe
opts, urls = flags({"tasks": 10})
if length(urls) == 0:
    log_error("give one or more addresses, such as https://example.com")
    exit(2)

fun check(url):
    started = clock()
    try:
        status = http_get(url)["status"]
        return {"url": url, "ok": status < 400, "result": f"status {status}", "seconds": clock() - started}
    catch IOError as problem:
        return {"url": url, "ok": false, "result": problem, "seconds": clock() - started}

failed = 0
for site in parallel(check, urls, opts.tasks):
    if not site["ok"]:
        failed += 1
    print("ok  " if site["ok"] else "FAIL", site["url"], site["result"], f"({round(site["seconds"], 2)} s)")
print(failed, "of", length(urls), "failed")
exit(1 if failed > 0 else 0)
```

With the notes server from the next example running, `xe run examples/site_check.xe http://localhost:8080/ http://localhost:8080/nope` prints:

```text
ok   http://localhost:8080/ status 200 (0 s)
FAIL http://localhost:8080/nope status 404 (0 s)
1 of 2 failed
```

### Notes Server

Source: `examples/notes_server.xe`

A web page with a form that adds notes, and a JSON address for each note.

```xe
notes = {}
next_id = 1

fun home(request):
    items = join([f"<li>{html_escape(note)}</li>" for note in values(notes)], "")
    return {
        "status": 200,
        "headers": {"Content-Type": "text/html"},
        "body": f"<h1>Notes</h1><ul>{items}</ul><form method=post action=/add><input name=note></form>",
    }

fun add(request):
    global next_id
    notes[next_id] = trim(get(request["form"], "note", ""))
    next_id += 1
    return {"status": 303, "headers": {"Location": "/"}}

fun show(request):
    id = request["params"]["id"]
    for key, note in items(notes):
        if convert(key, "text") == id:
            return {"id": key, "note": note}
    return {"status": 404, "body": {"error": "no such note"}}

print("Open http://localhost:8080 and press Ctrl+C to stop")
http_serve(8080, {
    "GET /": home,
    "POST /add": add,
    "GET /notes/{id}": show,
})
```

Run it, open `http://localhost:8080` and add a note. The first one is then also at
`/notes/1`, as `{"id":1,"note":"buy milk"}`.
