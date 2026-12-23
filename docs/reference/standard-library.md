# Standard Library

These functions are built in, like `print` and `length`: there is nothing to import. A
compiled program only includes the parts of the runtime it uses, so a program that never
touches JSON or the network does not get bigger or slower to build.

Like other built-ins, they can be called with method syntax (`line.regex_find("\\d+")`)
and used as values (`f = to_json`). They take positional arguments only. Every failure is
a runtime error that `try` / `catch` can handle.

## Console

| Function | Purpose |
| --- | --- |
| `write(...)` | Print values separated by spaces, without a line break |
| `eprint(...)` | Print a line to standard error |
| `read_line()` | Next line of standard input without its line break, or `none` at the end of input |
| `read_all()` | All remaining standard input as text |

```xe
total = 0
line = read_line()
while line != none:
    total += convert(line, "number")
    line = read_line()
print(total)
```

`input()` returns `""` at the end of input, so use `read_line()` when you need to tell a
blank line from the end.

## System

| Function | Purpose |
| --- | --- |
| `env()` | Map of all environment variables |
| `env(name)`, `env(name, default)` | One variable, or `none` (or `default`) when it is not set |
| `run(program, args, input)` | Run a program directly, without a shell |
| `shell(command, input)` | Run a command line through `sh -c` (`cmd /C` on Windows) |
| `cwd()` | Current directory |
| `platform()` | `"linux"`, `"macos"`, `"windows"`, `"freebsd"`, ... |

`run` and `shell` wait for the program and return `{"code": ..., "output": ..., "error": ...}`:
the exit code (`-1` if it was killed by a signal), and what it wrote to standard output and
standard error. A non-zero exit code is not an error; a program that cannot be started is.
When `input` is given it is sent to the program's standard input. Otherwise the program
shares XE's standard input, so read it either in XE or in the program, not both: input
that `read_line` or `input` has already buffered is not passed on.

Prefer `run` whenever any part of the command comes from outside the program, such as user
input, a file or a web response. `shell` hands the whole text to the shell, so a value like
`"x; rm -rf ~"` runs as a second command. `run` passes each argument as it is. Put `"--"`
before a value from outside the program too, so a value like `"--help"` is not read as an
option.

Safe, because `name` stays one argument:

```xe
name = input()
run("grep", ["--", name, "notes.txt"])
```

Unsafe, because the shell reads `name` as code:

```xe
shell(f"grep {name} notes.txt")
```

```xe
result = run("git", ["status", "--short"])
if result["code"] != 0:
    eprint(result["error"])
    exit(1)
print(result["output"])
```

## Command-line flags

| Function | Purpose |
| --- | --- |
| `flags(defaults)` | The flags given on the command line as a map, and the other arguments as a list |
| `flags(defaults, words)` | The same, read from a list of text instead of the command line |

The map passed to `flags` names every flag the program takes, and the type of each default
sets how that flag is read:

| Default | Command line | Value |
| --- | --- | --- |
| `false` or `true` | `--verbose`, `--verbose=false` | A boolean |
| A number | `--count 3`, `--count=3` | A number |
| Text | `--name Ann`, `--name=Ann` | Text |
| `none` | `--out report.txt` | Text, or `none` when the flag is not given |
| A list | `--tag a --tag b` | Every value given, in place of the default list |

```xe
opts, files = flags({"lines": 10, "number": false})
for path in files:
    count = 0
    for line in read_lines(path)[:opts.lines]:
        count += 1
        if opts.number:
            print(count, line)
        else:
            print(line)
```

`xe run head.xe --lines 5 --number notes.txt todo.txt` prints the first five lines of
each file with line numbers. `xe run head.xe --help` prints:

```text
Usage: head [flags] [arguments]

Flags:
  --lines <number>  default: 10
  --number
```

- A flag can start with `--` or `-`. An underscore in a name also matches a dash, so
  `"dry_run"` is set by `--dry-run`.
- Arguments that are not flags, such as file names, come back in the second list, in
  order. Everything after `--` is kept there too, so `-- --count` keeps `"--count"` as an
  argument, and a negative number like `-5` stays an argument.
- `--help` or `-h` prints every flag with its default and exits, unless the program has
  its own `help` or `h` flag.
- An unknown flag, a missing value, or text where a number belongs stops the program with
  exit code 2 and a short message for the person running it, such as
  `head: unknown flag '--line'; the flags are --lines, --number`, followed by a pointer to
  `--help`. For an unknown flag the message lists the flags the program takes.
- When `flags` reads a list you pass it, the same mistakes raise a `ValueError` instead,
  so the program can catch them.

## Logging

| Function | Purpose |
| --- | --- |
| `log_debug(...)`, `log_info(...)`, `log_warn(...)`, `log_error(...)` | Write a log line with the time and level |
| `log_level(name)` | Hide lines below `"debug"`, `"info"`, `"warn"` or `"error"`; the default is `"info"` |
| `log_to(path)`, `log_to(none)` | Append log lines to a file, or go back to standard error |

The log functions take values like `print` and write one line to standard error, so logs
stay apart from a program's normal output:

```xe
log_info("loaded", 42, "rows")
log_warn("disk is", 91, "percent full")
log_debug("not shown, because the level is info")
```

```text
2026-12-18T17:20:03Z INFO  loaded 42 rows
2026-12-18T17:20:03Z WARN  disk is 91 percent full
```

The time is UTC, to the second. A useful pattern is `log_level(env("LOG_LEVEL", "info"))`,
which lets whoever runs the program choose how much to see. `log_to` creates the file if
it does not exist, and failing to open or write it raises an `IOError`.

## Time and dates

| Function | Purpose |
| --- | --- |
| `time()` | Seconds since 1970-01-01 UTC, with fractions |
| `clock()` | Seconds from a clock that never goes backwards, for measuring durations |
| `sleep(seconds)` | Pause the program |
| `date()`, `date(timestamp, zone)` | Parts of a moment as a map |
| `format_date(timestamp, format, zone)` | Format a moment as text |
| `timestamp(year, month, day, hour, minute, second, zone)` | Seconds since 1970 for a date (the time parts are optional) |

`zone` is `"local"` for the time zone of the computer, `"UTC"`, or an offset such as
`"+05:30"`. Without it, dates are in **UTC**. `date` returns
`{"year", "month", "day", "hour", "minute", "second", "weekday", "yearday"}`, where
`weekday` is `0` for Monday through `6` for Sunday.

`format_date` understands `%Y %y %m %d %e %H %M %S %j %a %A %b %B %F %T %z %s %%`:

```xe
start = clock()
print(format_date(time(), "%A %d %B %Y, %H:%M", "local"))
print(format_date(time(), "%F %T %z", "+05:30"))
print(format_date(timestamp(2000, 2, 29), "%F"))   # 2000-02-29
print(f"took {clock() - start:.3f} s")
```

`"local"` follows daylight saving time. When clocks go back, an hour happens twice and
`timestamp` picks the first one; when they go forward, a time that is skipped moves ahead by
the same amount.

## Files and directories

`read_file`, `write_file`, `append_file` and `file_exists` work on text files; see the
[Language Reference](/reference/language#built-in-functions).

| Function | Purpose |
| --- | --- |
| `read_lines(path)` | Lines of a text file, without line breaks |
| `read_bytes(path)` | Contents as a list of numbers from 0 to 255 |
| `write_bytes(path, bytes)`, `append_bytes(path, bytes)` | Write a list of numbers from 0 to 255 |
| `list_dir(path)` | Names of the entries in a directory, sorted |
| `make_dir(path)` | Create a directory and any missing parents |
| `remove_file(path)` | Delete a file |
| `remove_dir(path)`, `remove_dir(path, true)` | Delete an empty directory, or a directory and everything in it |
| `rename(from, to)` | Move or rename a file or directory |
| `copy_file(from, to)` | Copy a file |
| `is_file(path)`, `is_dir(path)` | `false` when the path does not exist |
| `file_size(path)` | Size in bytes |
| `file_modified(path)` | Last modification time, in seconds since 1970 |
| `temp_dir()` | The system's temporary directory |

### Paths

| Function | Example | Result |
| --- | --- | --- |
| `path_join(a, b, ...)` | `path_join("logs", "app.txt")` | `logs/app.txt` (`logs\app.txt` on Windows) |
| `path_name(path)` | `path_name("a/b/c.txt")` | `c.txt` |
| `path_parent(path)` | `path_parent("a/b/c.txt")` | `a/b` |
| `path_stem(path)` | `path_stem("a/b/c.txt")` | `c` |
| `path_extension(path)` | `path_extension("a/b/c.txt")` | `txt` |
| `absolute_path(path)` | `absolute_path("c.txt")` | the path from the current directory |

```xe
for name in list_dir("."):
    if path_extension(name) == "log" and file_size(name) > 1000000:
        rename(name, path_join("archive", name))
```

## Text

| Function | Purpose |
| --- | --- |
| `format(value, spec)` | Format a value with a Python-style format specification |
| `pad_left(text, width, fill)`, `pad_right(text, width, fill)` | Pad to `width` characters (`fill` defaults to a space) |
| `trim_start(text)`, `trim_end(text)` | Remove leading or trailing whitespace |
| `ord(character)`, `chr(code)` | Character to Unicode code point and back |
| `is_digit`, `is_alpha`, `is_space` | `true` when the text is not empty and every character matches |
| `count(text, part)`, `count(list, item)` | Occurrences of a text or of a list item |
| `parse_int(text, base)` | Whole number in base 2 to 36 (`base` defaults to 10; `0x`, `0o`, `0b` prefixes allowed) |
| `to_bytes(text)`, `from_bytes(bytes)` | Text to UTF-8 bytes and back |

`format` follows Python's format-specification mini-language,
`[[fill]align][sign][#][0][width][grouping][.precision][type]`, and is what f-strings use
for `{value:spec}`:

```xe
print(format(1234.5, ",.2f"))          # 1,234.50
print(format(42, "08b"), format(255, "#x"))   # 00101010 0xff
print(format("name", "*^10"))          # ***name***
print(f"{0.256:.1%} | {7:>4} |")       # 25.6% |    7 |
print(parse_int("ff", 16), chr(9731))  # 255 ☃
```

## JSON

| Function | Purpose |
| --- | --- |
| `to_json(value)`, `to_json(value, indent)` | Convert to JSON text, compact or indented |
| `from_json(text)` | Parse JSON text |

Lists become arrays, maps and structs become objects (keeping their order), `none` is
`null`. Number and boolean map keys are written as text, and a map that has both `1` and
`"1"` as keys is an error. The result can be at most 1 GB. Parsing is strict: errors give
the line and column, as in `invalid JSON at line 2, column 7: expected ',' or '}'`.

```xe
config = from_json(read_file("config.json"))
config["runs"] = config["runs"] + 1
write_file("config.json", to_json(config, 2))
```

## CSV

| Function | Purpose |
| --- | --- |
| `from_csv(text)` | Parse CSV text into a list of rows, each a list of text |
| `from_csv(text, true)` | Use the first row as the header, and give each other row as a map |
| `to_csv(rows)` | Write a list of lists, or a list of maps, as CSV text |

Fields stay text, so convert numbers with `convert(field, "number")`. Quoted fields can
hold commas, quotes written as `""`, and line breaks. Blank lines are skipped, and both
`\n` and `\r\n` line endings work. With a header, a short row gets `none` for its
missing fields, and a row with more fields than the header is an error.

`to_csv` quotes a field only when it needs it. A list of maps gets a header row from the
keys of the first map, and a later map with a key the first one lacks is an error. `none`
is written as an empty field.

```xe
total = 0
for sale in from_csv(read_file("sales.csv"), true):
    total += convert(sale.amount, "number")
print(total)

write_file("report.csv", to_csv([{"item": "tea", "count": 3}, {"item": "milk, oat", "count": 1}]))
```

`report.csv` then holds:

```text
item,count
tea,3
"milk, oat",1
```

## Hashing, base64 and secure random

| Function | Purpose |
| --- | --- |
| `sha256(data)`, `sha384(data)` | SHA-2 digest as lowercase hex |
| `md5(data)` | MD5 digest as lowercase hex |
| `base64_encode(data)` | Standard base64 with `=` padding |
| `base64_decode(text)` | Decode base64 into text; padding and whitespace are optional |
| `secure_random()` | Number in [0, 1) from the operating system's secure random source |
| `random_bytes(n)` | List of `n` secure random bytes (up to 1048576) |

`data` is text (hashed as UTF-8) or a list of bytes from `0` to `255`, such as the result
of `to_bytes`. `md5` is broken for security: use it only for puzzles and old formats.
`sha256` and `sha384` detect a change only when you compare against a digest from a source
you trust. A plain digest does not prove who wrote a message, because anyone who can replace
the message can compute a matching digest. XE has no MAC or signature function yet. A hash
is not a password store either: plain `sha256(password)` can be brute-forced quickly.

Use `secure_random` and `random_bytes` for passwords, tokens and keys. `random()` is faster
but predictable, so keep it for games, simulations and shuffling test data.

```xe
print(sha256("abc"))                   # ba7816bf...f20015ad
print(md5("abcdef609043"))             # 000001db...
print(base64_encode("hi"), base64_decode("aGk="))   # aGk= hi
token = base64_encode(random_bytes(24))             # for session ids, reset links, keys
```

## HTTP

| Function | Purpose |
| --- | --- |
| `http_get(url, headers)` | Send a GET request |
| `http_post(url, body, headers)` | Send a POST request with a text body |
| `http_request(method, url, headers, body)` | Send any request |
| `url_encode(text)`, `url_decode(text)` | Percent-encoding for URLs |
| `html_escape(text)` | Text that is safe to put into an HTML page |

`headers` is an optional map. Every request returns `{"status": ..., "headers": ..., "body": ...}`
with header names in lower case. A status such as 404 is not an error; failing to get a
response is. Redirects are followed, up to 10, but not from `https` to `http`. Requests
time out after 30 seconds.

`http://` is built in. `https://` uses the system `curl` program, which comes with macOS,
Windows 10 and later, and almost every Linux distribution.

```xe
response = http_get("https://api.example.com/users?q=" + url_encode("Ada Lovelace"),
                    {"Accept": "application/json"})
if response["status"] == 200:
    for user in from_json(response["body"]):
        print(user["name"])
```

## HTTP server

`http_serve(port, routes, host)` answers HTTP requests until the program is stopped. `routes`
is a map from a method and path to the function that handles it. `host` defaults to
`"127.0.0.1"`, which accepts requests from this computer only; pass `"0.0.0.0"` to accept
them from the network.

```xe
fun home(request):
    return "Welcome!"

fun greet(request):
    return {"hello": request["params"]["name"]}

print("Open http://localhost:8080")
http_serve(8080, {
    "GET /": home,
    "GET /hello/{name}": greet,
})
```

A route such as `"/about"` without a method matches every method. `{name}` matches one part
of the path, and `{path...}` at the end matches everything that is left. When several routes
match, the one with the fewest placeholders at the start wins. Instead of a map you can pass one
function, which then gets every request.

The function gets the request as a map:

| Key | Value |
| --- | --- |
| `"method"`, `"path"` | `"GET"`, `"/hello/Ada"` (decoded, without the query) |
| `"params"` | The parts of the path matched by `{name}` |
| `"query"` | The values after `?` in the URL |
| `"headers"` | The headers, with names in lower case |
| `"form"` | The fields of a submitted HTML form |
| `"body"` | The body as text; use `from_json(request["body"])` for JSON |
| `"client"` | The address of the client |

What it returns becomes the response:

| Returned value | Response |
| --- | --- |
| text | The text, as `text/plain` |
| a list, struct or other map | The value as JSON |
| `none` | An empty response with status 204 |
| `{"status": 200, "headers": ..., "body": ...}` | Exactly that; `headers` and `body` can be left out |
| `{"status": 200, "file": "logo.png"}` | The contents of a file, or 404 if it does not exist |

To send HTML, set the content type, or return a `file` that ends in `.html`. Pass anything
that came from a visitor through `html_escape()` first, so it cannot add its own tags:

```xe
fun page(title):
    return {
        "status": 200,
        "headers": {"Content-Type": "text/html"},
        "body": f"<h1>{html_escape(title)}</h1>",
    }
```

Unknown paths get a 404 and wrong methods a 405. If a function fails, the client gets a plain
500, the error is printed to standard error, and the server goes on.

Requests are handled one at a time, so functions can safely change top-level variables. Slow
clients do not hold up the others, but a slow function does: use [tasks](/guide/concurrency) for
long work. A request can have a body of up to 10 MB and has to arrive within 30 seconds, and up to
256 clients can be connected at once.

Paths that try to leave their folder, with `..`, `//` or an encoded slash (`%2F`), are rejected,
so it is safe to pass `{path...}` to `path_join`. For HTTPS, put the server behind a reverse
proxy such as Caddy or nginx.

## TCP sockets

| Function | Purpose |
| --- | --- |
| `tcp_connect(host, port)` | Connect to a server; returns a connection |
| `tcp_listen(port, host)` | Listen for connections (`host` defaults to `"127.0.0.1"`); returns a listener |
| `tcp_accept(listener)` | Wait for the next client; returns a connection |
| `tcp_send(connection, text)` | Send text |
| `tcp_receive(connection, max_bytes)` | Wait for data and return it as text, or `none` when the other side closed |
| `tcp_receive_line(connection)` | Next line without its line break, or `none` at the end |
| `tcp_close(handle)` | Close a connection or listener |

Connections and listeners are numbers. Calls block until they finish.

```xe
server = tcp_listen(8080)
while true:
    client = tcp_accept(server)
    line = tcp_receive_line(client)
    tcp_send(client, f"you said: {line}\n")
    tcp_close(client)
```

## Tasks and channels

| Function | Purpose |
| --- | --- |
| `parallel(f, items, tasks)` | Call `f` on every item, several at a time, and return the results in order; `tasks` defaults to the number of processor cores |
| `spawn(f, ...)` | Start `f` with the other arguments in a new task; returns the task |
| `wait(task)` | Wait for a task, or a list of tasks, and return the result; raises the task's error if it failed |
| `channel(limit)` | A new channel, holding at most `limit` values if given |
| `send(channel, value)` | Put a copy of a value into a channel, waiting while it is full |
| `receive(channel)` | Take the oldest value, waiting for one; `none` once the channel is closed and empty |
| `close(channel)` | Say that no more values will be sent |

A task works on copies of its arguments and of the top-level variables. See
[Concurrency](/guide/concurrency) for examples.

## Regular expressions

| Function | Purpose |
| --- | --- |
| `regex_test(text, pattern)` | `true` when the pattern matches anywhere |
| `regex_find(text, pattern)` | First match as `[whole, group1, ...]`, or `none` |
| `regex_find_all(text, pattern)` | Every match, each as `[whole, group1, ...]` |
| `regex_replace(text, pattern, replacement)` | Replace every match; `$0`, `$1`, `${1}` and `$$` work in `replacement` |
| `regex_split(text, pattern)` | Pieces of the text between matches |

The text always comes first. A call whose first argument is a literal that is clearly a pattern, such as `regex_find_all("\\d+", line)`, is a compile error that shows the right order.

Patterns use the familiar Perl and Python syntax: `.`, `\d \w \s`, `[a-z]`, `[^...]`,
`^ $ \b`, groups `( )` and `(?: )`, `|`, the quantifiers `* + ? {n,m}` and their lazy
forms, and the flags `(?i)`, `(?m)` and `(?s)` at the start of the pattern. Without `(?m)`,
`$` matches only at the very end of the text (Python also matches before a final line break).
Backreferences and lookaround are not supported. Finding one match takes time proportional to the
length of the text, whatever the pattern.

In XE text a backslash is written `\\`, so the pattern `\d+` is written `"\\d+"`:

```xe
line = "2026-11-27 ERROR disk full"
m = line.regex_find("^(\\d{4})-(\\d\\d)-(\\d\\d) (\\w+)")
if m != none:
    print(m[4], "in", m[1])                            # ERROR in 2026
print(regex_replace("a1b22c333", "\\d+", "#"))         # a#b#c#
print(regex_split("one, two;three", "[,;]\\s*"))       # ["one", "two", "three"]
```
