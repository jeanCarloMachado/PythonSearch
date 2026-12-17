<div align="center">

# PythonSearch

**A search engine for your links, commands, snippets and files, stored as Python code.**

Find and run any of them in a few keystrokes, or give them a global shortcut.

[Install](#install) · [The windows](#the-windows) · [Shortcuts](#shortcuts) · [Documentation](#documentation) · [Slides](https://docs.google.com/presentation/d/10J0n0wdXYKCtB-tr2z4twY3T4TFBb8h2EGZghw7q1hk/edit#slide=id.p)

<img src="docs/images/launcher.png" alt="The PythonSearch launcher, listing entries with their type, content and shortcut" width="720"/>

</div>

## How it works

Every entry is a key in a Python dictionary. Its type decides what happens when you run it:

```py
entries = {
    "open mail": {"url": "https://mail.google.com", "shortcuts": ["⌥M"]},
    "edit ssh config": {"file": "~/.ssh/config"},
    "run project tests": {"cli_cmd": "cd ~/projects/my_app && pytest"},
    "code review prompt": {"snippet": "Review this diff for bugs and missing tests."},
    # entries are code, so you can generate them
    **{
        f"get pods for {env}": {"cli_cmd": f"kubectl --context {env} get pods"}
        for env in ["production", "development"]
    },
}
```

- **Collect** links, commands, scripts, prompts, snippets and files
- **Find and run** them by searching, or with a global shortcut
- **Refactor, reuse and generate** them like any other code, with their history in git

See the [starter entries file](python_search/init/entries_main.py) for more examples, and
[every field an entry can have](docs/entries_options.md).

## The windows

The windows are native and written in Rust, so they open fast. Your entries and everything they run
stay in Python.

### Launcher

Shown at the top of this page. `ps_ui` keeps all entries in memory and ranks them as you type,
combining:

- **Fuzzy matching**, for partial words and initials
- **BM25**, for whole words anywhere in an entry
- **Usage and recency**, so what you run often or added lately moves up

A search over 10,000 entries takes a few milliseconds at most. Enter runs the entry, `Tab` edits it
and `⌘C` copies its content. All keys are in [`rust/README.md`](rust/README.md#keys).

### Register a new entry

<img src="docs/images/register_new.png" alt="The form to register a new entry, with key, value and type" width="380"/>

Copy something and open `register_new_rust`. The value comes from the clipboard and links are
detected as `url`. Type a key, press Enter, and the entry is added to your Python file.

### Collect input

<img src="docs/images/collect_input.png" alt="A prompt window asking for text" width="560"/>

Speed matters here: the box opens in about half a second from any app, so a thought becomes work for
an agent before you lose it. `collect_input_rust` prints what you type to stdout, so any entry can use
it:

```py
"ask claude": {
    "cli_cmd": 'claude "$(collect_input_rust --name Prompt --prefill-with-clipboard -m)"',
},
```

> [!NOTE]
> `collect_input_rust` is a companion tool that is not part of this repository yet. `google_it` and
> one of the starter entries expect it at `~/.local/bin/collect_input_rust`.

## Install

PythonSearch supports **macOS and Linux**.

**1. Install the package**

```sh
pip install --upgrade pip
pip install python-search && python_search install_missing_dependencies
```

**2. Create your entries project**, a new git repository for your entries:

```sh
python_search new_project "MyEntries"
```

**3. Build the windows.** You need a clone of this repository and Rust 1.82 or newer:

```sh
git clone https://github.com/jeanCarloMachado/PythonSearch.git
cd PythonSearch
rust/install.sh     # macOS: builds, installs to ~/.local/bin and starts the launcher at login
```

On Linux, follow [the Linux steps](rust/README.md#linux).

**4. Search**

```sh
python_search search
```

Run `python_search` with no arguments to see every command. To work on PythonSearch itself, follow
[CONTRIBUTING.md](CONTRIBUTING.md).

## Shortcuts

Give any entry a global hotkey with one `shortcut` / `shortcuts` field, written in Mac glyph
notation. The same definition is used on macOS (Karabiner), GNOME and XFCE:

```py
"open mail": {"url": "https://mail.google.com", "shortcuts": ["⌥M"]},
"launcher": {"cmd": "ps_ui toggle", "shortcut": "capslock"},
```

Then run `python_search shortcuts`. See [docs/shortcuts.md](docs/shortcuts.md) for the notation and
per-platform details.

## Documentation

- [Entry options](docs/entries_options.md): every field an entry can have
- [Shortcuts](docs/shortcuts.md): global hotkeys for entries
- [Launcher](rust/README.md): keys, themes, ranking, Linux setup and source layout
- [Terminal configuration](TERMINAL_CONFIG.md): iTerm, Kitty or Terminator for `cli_cmd` entries
- [In-depth guide](https://docs.google.com/document/d/1Y_-kdEea9IQshUU-anWKC8sDUJ_y3XRvQJWZ6CV3pWw/edit#heading=h.kwxo59w3vr4x)
- [Changelog](CHANGELOG.md)
- [Website](https://jeancarlomachado.github.io/PythonSearch/)

## Command reference

Installing the Python package (`pip install python-search`, or `poetry install` for development)
puts these console scripts on your `PATH`. They are defined in `pyproject.toml` under
`[tool.poetry.scripts]`:

| Binary | What it does |
|---|---|
| `python_search` | Main CLI: `search`, `shortcuts`, `register_new`, `new_project`, and more. Run it with no arguments for the full list |
| `pys` | Shortcut for `python_search search` (opens `ps_ui`) |
| `run_key` | Run one entry by key, e.g. `run_key 'open mail'` |
| `run_shortcut` | Run the entry that owns a shortcut, e.g. `run_shortcut '⌘⇧E'` |
| `entries_editor` | Open an entry's definition in the editor (`edit_key`) or delete it (`delete_key`) |
| `share_entry` | Share an entry (`share_key <key>`) |
| `clipboard` | Read and write the clipboard |
| `browser` | Open a URL in the configured browser, cross-platform |
| `google_it` | Google a query, or open it directly if it is a URL |
| `notify_send` | Show a system notification |
| `register_new_launch_ui` | Broken: points at `entry_capture/entry_inserter_gui/register_new_gui.py`, which no longer exists. Use `python_search register_new_ui` |

The Rust workspace in [`rust/`](rust/README.md) adds two more:

| Binary | What it does |
|---|---|
| `ps_ui` | Native launcher: `daemon`, `show`, `hide`, `toggle`, `reload`, `quit`, `ui`, `search <query>`, `screenshot` |
| `register_new_rust` | Form to register a new entry, prefilled from the clipboard |

`rust/install.sh` is a macOS helper script, not a binary: it builds `ps_ui` and
`register_new_rust`, installs them, and registers the LaunchAgent.

### Building the Rust binaries

To build every binary in the Rust workspace and put it on your `PATH`:

```sh
cd rust
cargo build --release --workspace

# copy every built executable to ~/.local/bin
mkdir -p ~/.local/bin
find target/release -maxdepth 1 -type f -perm -u+x -exec install -m 0755 {} ~/.local/bin/ \;
```

If `~/.local/bin` (the installed binaries) or `~/.cargo/bin` (`cargo` itself, from rustup) is not on
your `PATH` yet, add them to your shell profile (`~/.bashrc` or `~/.zshrc`) and open a new shell:

```sh
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
```

Check it with `which ps_ui`. You need a Rust toolchain of 1.82 or newer (`rustup update`). On macOS,
`rust/install.sh` does the same for `ps_ui` and also registers the daemon as a LaunchAgent; on Linux
start `ps_ui daemon` at login yourself (see [`rust/README.md`](rust/README.md#linux)).

## Contributing

Found a bug or want a feature? Open a GitHub issue or send a patch. If you want to join the roadmap
discussions, reach out.

**Contributors:** Aeneas Christodoulou, Jean Machado, Thallys Costa

## License

Apache License 2.0, see [LICENSE](LICENSE). Copyright 2022 Jean Carlo Machado
