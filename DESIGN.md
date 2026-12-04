# PythonSearch Design

PythonSearch core is designed to run fully on the local machine.

There are two front ends over the same entries database and the same executor.

## Native launcher (default)

A resident Rust daemon holds the entries in memory and draws a Spotlight-style macOS panel.
Searching never leaves the process; running an entry shells out to the Python `run_key` binary so
all interpreter behaviour is shared. See `rust/README.md`.

```mermaid
graph LR
    A[User] -- hotkey --> B[ps_ui show]
    B -- unix socket --> C[ps_ui daemon]
    C -- fuzzy rank in memory --> D[egui panel]
    D -- Enter --> E[run_key]
    E --> F[InterpreterMatcher]
```

## Entries

The launcher reads the database: `entries_main.py` in the entries project, which is
executable Python. The native launcher loads it once into memory, from the JSON printed by
`python_search _entries_loader print_entries`, at daemon start and on reload (Ctrl+R / `ps_ui reload`),
rather than importing Python on every launch.
