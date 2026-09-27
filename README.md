# kratt-v4

A reader over my Obsidian vault that answers over Telegram. It points me at my
own notes and finds connections between them. It never edits them.

This README deliberately says almost nothing, so it cannot go out of date.
The code describes itself:

- **`cargo run -- --help`** lists every way to run it. The list is generated
  from the same table the program dispatches on, so it is always current.
- **`src/main.rs`** is the map: one line per module, then the mode table.
  Point your AI at it and ask what you want to know.
- **`CLAUDE.md`** holds the rules for coding agents working in this repo.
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
