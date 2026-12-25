# Debugging

The debugger pauses your program so you can look at its variables and run it one line at a time. It works in VS Code and in the terminal.

## In VS Code

You need XE 0.3.8 and version 0.3.0 of the [XE Lang extension](/guide/editor-support).

1. Open an `.xe` file and click to the left of a line number. The red dot is a breakpoint: the program pauses before it runs that line.
2. Press <kbd>F5</kbd>, or choose **XE: Debug File** from the menu next to the ▶ button.
3. When the program pauses, the **Variables** panel shows its variables. You can also hold the mouse over a name in the code.

| Key | What it does |
| :--- | :--- |
| <kbd>F5</kbd> | Go on until the next breakpoint |
| <kbd>F10</kbd> | Run this line and pause at the next one |
| <kbd>F11</kbd> | The same, but go into the functions the line calls |
| <kbd>Shift</kbd>+<kbd>F11</kbd> | Run until the current function returns |
| <kbd>Shift</kbd>+<kbd>F5</kbd> | Stop the program |

The program runs in a terminal inside VS Code, so `input()` works.

To pass arguments to the program, add a `launch.json` file with the **Run and Debug** panel:

```json
{
  "version": "0.2.0",
  "configurations": [
    {
      "type": "xe",
      "request": "launch",
      "name": "Debug the report",
      "program": "${workspaceFolder}/report.xe",
      "args": ["--year", "2026"]
    }
  ]
}
```

`cwd`, `env`, `stopOnEntry` and `console` can be set there too.

## In the terminal

`xe debug` pauses on the first line that runs and waits for a command:

```text
$ xe debug shop.xe
Debugging shop.xe. Type h for help.
shop.xe:1 in main program
>    1  prices = {"tea": 2.5, "cake": 4}
     2  
(debug) b 7
Will stop at shop.xe:7
(debug) c
shop.xe:7 in total
     6      for name in order:
>    7          sum = sum + prices[name]
     8      return sum
(debug) v
  order = ["tea", "cake"]
  sum = 0
  name = "tea"
(debug) p prices[name]
2.5
```

| Command | What it does |
| :--- | :--- |
| `n` | Run this line and pause at the next one |
| `s` | The same, but go into the functions the line calls |
| `o` | Run until the current function returns |
| `c` | Go on until the next breakpoint |
| `b 7`, `b other.xe:7` | Add a breakpoint; `b` alone lists them |
| `d 7` | Remove a breakpoint; `d` alone removes all of them |
| `v`, `g` | Show the local variables, or those at the top of the file |
| `p user.name` | Print a variable, a field or an item |
| `w` | Show which functions led here |
| `u`, `down` | Look at the function that called this one, and back |
| `l` | Show more of the code |
| `q` | Stop the program |

<kbd>Enter</kbd> repeats the last step. To go straight to a line, start with `xe debug -b 7 shop.xe`.

## When the program fails

If an error is not caught by `try`, the debugger pauses at the line that failed, before the program ends. The variables are still there, so you can see what went wrong.

## Good to know

- Programs run a few times slower in the debugger.
- A breakpoint on an empty line or a comment moves to the next line with code.
- Only the main program pauses. [Tasks](/guide/concurrency) started with `spawn` and `parallel` keep running.
- `p` and hovering show variables, not calculations such as `a + b`.
