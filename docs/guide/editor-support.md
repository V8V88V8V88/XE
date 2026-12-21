# Editor Support

## Visual Studio Code

The official **XE Lang** extension adds language support for `.xe` files.

[Install from the Visual Studio Marketplace](https://marketplace.visualstudio.com/items?itemName=xe-lang.xe-language)

Or install it from the command line:

```bash
code --install-extension xe-lang.xe-language
```

### Features

- Errors while you type: mistakes are underlined as you edit, before you save or run the file
- Hover over a name to see its definition and the `#` comment above it, or a built-in function's arguments
- Go to definition (<kbd>F12</kbd>, or <kbd>Ctrl</kbd>+click), including names imported from other files
- Completion for local variables, functions, structs, imports, built-in functions and keywords, and for fields after `.`

The first four need XE 0.3.7 or newer, because they use `xe lsp`.
- Syntax highlighting for keywords, built-in functions, strings, numbers, operators, and function and struct definitions
- Comment toggling with `#`
- Auto-indent after `:` and outdent after `return`, `break`, `continue` and `pass`
- Indentation-based code folding
- Snippets for common blocks

### Snippets

Type a prefix and press <kbd>Tab</kbd>:

| Prefix | Inserts |
| :--- | :--- |
| `fun` | Function definition |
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

Any editor that speaks the Language Server Protocol gets the same errors, hover, go to definition and completion. Tell it to start `xe lsp` for `.xe` files. Highlighting is a separate matter: until your editor has an XE grammar, Python highlighting is a reasonable stand-in, since XE uses the same indentation.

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

Mistakes then show up as diagnostics, `K` shows the hover, `gd` or <kbd>Ctrl</kbd>+<kbd>]</kbd> goes to a definition, and <kbd>Ctrl</kbd>+<kbd>X</kbd> <kbd>Ctrl</kbd>+<kbd>O</kbd> completes.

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
