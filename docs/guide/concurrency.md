# Concurrency

A task is a function that runs at the same time as the rest of your program, on another processor core when one is free. Use tasks to finish heavy work sooner, or to wait for several slow things, such as downloads, at once.

## Run a function on many items

`parallel(f, items)` calls `f` on every item and gives back the results in the same order as the items:

```xe
fun count_primes(limit):
    found = 0
    for n in range(2, limit):
        if all([n % d != 0 for d in range(2, isqrt(n) + 1)]):
            found += 1
    return found

print(parallel(count_primes, [1000, 2000, 3000, 4000]))
```

```text
[168, 303, 430, 550]
```

It uses as many tasks as the computer has cores. A third argument sets the number yourself, which is useful when the work is mostly waiting: `parallel(http_get, urls, 20)`.

If one call fails, the calls that have not started yet are skipped and `parallel` raises the error.

## Start a task and wait for it

`spawn(f, ...)` starts `f` with the given arguments and returns at once. `wait(task)` waits until the task is done and gives back its result:

```xe
fun area(width, height):
    return width * height

task = spawn(area, 3, 4)
print("the task is running")
print(wait(task))
```

```text
the task is running
12
```

`wait` also takes a list of tasks and returns the list of their results. Each task can be waited for once.

An error inside a task is raised by `wait`, with its kind and line, so `try` / `catch` works around it. If nobody waits for a failed task, the error is shown when the rest of the program has finished.

The program ends when every task is done. Call `exit()` to stop sooner.

## Tasks work on copies

A task gets its own copy of its arguments and of the variables at the top of the file. Changing them inside a task does not change them anywhere else, so two tasks cannot damage each other's data:

```xe
total = 0
scores = [1, 2, 3]

fun change(items):
    global total
    total = 100
    append(items, 4)
    return items

print(wait(spawn(change, scores)))
print(total, scores)
```

```text
[1, 2, 3, 4]
0 [1, 2, 3]
```

Use the result of the task, or a channel, to get information out of it. In `parallel`, one task handles several items, so do not count on what a top-level variable holds from one item to the next. Each item is copied on its own, so a list that is both an item and a top-level variable becomes two separate lists.

Copying a very large list takes time. When a task needs only a part of it, pass that part.

## Channels

A channel carries values between tasks. `send(channel, value)` puts a copy of a value in, and `receive(channel)` takes the oldest one out, waiting if there is none yet. After `close(channel)`, `receive` hands out what is left and then returns `none`.

```xe
jobs = channel()
results = channel()

fun worker():
    while true:
        job = receive(jobs)
        if job == none:
            return
        send(results, job * job)

workers = [spawn(worker) for _ in range(3)]
for n in range(1, 6):
    send(jobs, n)
close(jobs)
wait(workers)

print(sorted([receive(results) for _ in range(5)]))
```

```text
[1, 4, 9, 16, 25]
```

`channel(10)` makes a channel that holds at most 10 values. `send` waits while it is full, which keeps a fast sender from filling the memory.

If every task is waiting and nothing can wake them up, XE raises a `DeadlockError` instead of hanging.

## Serving several clients

Connections and listeners can be used from any task, so a server can handle each client in its own:

```xe
server = tcp_listen(8080)

fun answer(client):
    try:
        line = tcp_receive_line(client)
        tcp_send(client, f"you said: {line}\n")
    catch problem:
        log_warn(problem)
    finally:
        tcp_close(client)

fun serve():
    while true:
        answer(tcp_accept(server))

for _ in range(20):
    spawn(serve)
```

Twenty tasks take turns accepting clients, so up to 20 are served at once and the rest wait in line. An error would end the task it happens in, so `answer` handles its own.

## Good to know

- Each task is an operating system thread. Hundreds are fine; for thousands of small jobs, use `parallel`.
- Functions, lambdas, structs and functions that remember variables can all be sent to a task. To call a method in one, use a lambda: `parallel(lambda n: point.moved(n), steps)`.
- Lines printed by different tasks never mix within a line, but their order can change from run to run.
