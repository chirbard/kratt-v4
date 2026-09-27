# kratt-v4

A reader over my Obsidian vault that answers over Telegram. It points me at my
own notes and finds connections between them. It never edits them.

**New here? Open this repo with your AI and ask it to explain the project,
starting from `src/main.rs`.**

This README deliberately says almost nothing, so it cannot go out of date.
The code describes itself:

- **`cargo run -- --help`** lists every way to run it. The list is generated
  from the same table the program dispatches on, so it is always current.
- **`src/main.rs`** is the map: one line per module, then the mode table.
- **`AGENTS.md`** holds the rules for coding agents working in this repo
  (`CLAUDE.md` just imports it).
- **`.env.example`** lists every setting.

## Run

```sh
cp .env.example .env   # fill it in
cargo run              # the bot
```

## Why things are the way they are

Design decisions and the reasons behind them live in the `roadmap/` folder,
which is a symlink into the vault and not part of this repository. Start at
`roadmap/roadmap.md`. The commit messages here carry the rest.
