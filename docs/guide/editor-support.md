# Editor Support

## Visual Studio Code

The official **XE Lang** extension adds language support for `.xe` files.

[Install from the Visual Studio Marketplace](https://marketplace.visualstudio.com/items?itemName=xe-lang.xe-language)

Or install it from the command line:

```bash
code --install-extension xe-lang.xe-language
```

### Features

These come from `xe lsp`, so they need XE 0.3.7 or newer:

- **Errors while you type.** Mistakes are underlined as you edit, before you save or run the file, including mistakes in the files you import and in `test` blocks. Most mistakes in a file show up at once, though a syntax error still hides whatever comes after it until you fix it.
- **Warnings** for local variables that are assigned but never read, and for imports you don't use. Start a name with `_` to keep it quiet.
- **Quick fixes.** A misspelled name offers the close match (`helpr` → `helper`), and a name defined in another file of your project offers the import line.
- **Hover** over a name to see its type, a function's parameters and return type, the `#` comment above a definition, or a built-in function's arguments.
- **Type hints** after variables and parameters, such as `total: number`. Turn them off with VS Code's `editor.inlayHints.enabled` setting.
- **Go to definition** (<kbd>F12</kbd>, or <kbd>Ctrl</kbd>+click), **find all references** (<kbd>Shift</kbd>+<kbd>F12</kbd>) and **rename** (<kbd>F2</kbd>), across the files of your project. Clicking a name highlights every place it is used. Rename works on variables, functions, structs and constants, but not yet on fields, methods or enum variants.
- **Completion** for local variables, functions, structs, imports, built-in functions and keywords, and for fields and methods after `.`. Functions are inserted with their parameters to fill in, and a function from another file of your project brings its import line along.
- **Parameter hints** while you type a call.
- **Outline** of the file's functions, structs and enums, and **Go to Symbol in Workspace** (<kbd>Ctrl</kbd>+<kbd>T</kbd>).
- **Formatting** with `xe fmt` (<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F</kbd>). Set `"editor.formatOnSave": true` to format every time you save.
- In VS Code, a **▶ Run test** button above the first `test` block, which runs `xe test` on the file.

These need XE 0.3.8 or newer:

- A **debugger**: click next to a line number to add a breakpoint and press <kbd>F5</kbd>. See [Debugging](/guide/debugging).

These work with any XE version:

- A **▶** button that runs the file in a terminal
- Syntax highlighting for keywords, built-in functions, strings, numbers, operators, and function and struct definitions
- Rust highlighting inside `rust fun` and `rust:`
- Comment toggling with `#`
- Auto-indent after `:` and outdent after `return`, `break`, `continue` and `pass`
- Indentation-based code folding
- Snippets for common blocks

### Snippets

Type a prefix and press <kbd>Tab</kbd>:

| Prefix | Inserts |
| :--- | :--- |
| `fun` | Function definition |
| `rustfun` | Function written in Rust |
| `struct` | Struct definition |
| `if` | If statement |
| `ifelse` | If / else statement |
| `for` | Loop over a list, text or map |
| `forr` | Loop over a range of numbers |
| `while` | While loop |
| `repeat` | Repeat a block a fixed number of times |
| `try` | Handle errors with try / catch |
| `main` | Main function with a call to it |

### Settings

| Setting | Default | What it does |
| :--- | :--- | :--- |
| `xe.path` | `xe` | The `xe` program to use, for when it isn't on your `PATH` |
| `xe.languageServer.enabled` | `true` | Turn errors while you type on or off |

After updating XE, run **XE: Restart Language Server** from the command palette.

The extension's source lives in [`editors/vscode`](https://github.com/V8V88V8V88/XE/tree/main/editors/vscode) in the XE repository.

## Other editors

Any editor that speaks the Language Server Protocol gets the same errors, warnings, hover, completion and rename. Only the **▶ Run test** button needs the VS Code extension. Tell it to start `xe lsp` for `.xe` files. Highlighting is a separate matter: until your editor has an XE grammar, Python highlighting is a reasonable stand-in, since XE uses the same indentation.

### Neovim

Neovim 0.11 or newer has a built-in client. Add this to your `init.lua`:

```lua
vim.filetype.add({ extension = { xe = "xe" } })
vim.lsp.config("xe", {
  cmd = { "xe", "lsp" },
  filetypes = { "xe" },
  root_markers = { ".git" },
})
vim.lsp.enable("xe")
```

Mistakes then show up as diagnostics. In Neovim 0.11 and newer, `K` shows the hover, <kbd>Ctrl</kbd>+<kbd>]</kbd> goes to a definition, `grr` lists references, `grn` renames, `gra` shows quick fixes, and <kbd>Ctrl</kbd>+<kbd>X</kbd> <kbd>Ctrl</kbd>+<kbd>O</kbd> completes. `:lua vim.lsp.buf.format()` formats the file.

### Helix

This should work, though it hasn't been tested yet. Add to `~/.config/helix/languages.toml`:

```toml
[language-server.xe]
command = "xe"
args = ["lsp"]

[[language]]
name = "xe"
scope = "source.xe"
file-types = ["xe"]
comment-token = "#"
indent = { tab-width = 4, unit = "    " }
language-servers = ["xe"]
```

Contributions for other editors are welcome. See [Contributing](./contributing).
