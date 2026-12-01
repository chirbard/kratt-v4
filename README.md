# kratt-v4 — no longer in development

A version of **kratt**, a personal research project. Built August 20 – September 27, 2026; kept here as a record. It will get no new features.

**What v4 was:** a reader for my Obsidian vault that answers on Telegram. [kratt-v2](https://github.com/chirbard/kratt-v2) had a model write its own memory, and that memory filled with confident junk. v4 flipped it: the notes are mine; the model only reads them. Nothing in the code opens a note for writing, and the one path the model chooses is confined to the `notes/` folder, so "it never edits my notes" does not rest on a prompt.

**What I found:**

- **Every real bug showed up only against the real vault**, never in the tests. macOS stores Estonian file names in a different Unicode form than Obsidian uses in links, which silently broke 69 links. Syncthing's conflict copies invented 534 backlinks I never wrote.
- **A note finder must not explain.** Without a worked example in the prompt, the model retold my own notes to me, in English, about me in the third person.
- **Embedding search misses notes because of meaning, not length.** "The car decided it is three-cylinder now" shares nothing with "when did my car break down". Cosine similarity ranked the notes I wanted at #17, #36 and #77. Cutting notes into chunks, letting a decision model (Jev) read the top 100 chunks and ranking its top ten head to head put two of three at #1, for about $0.0015 a question.

**Where it went:** that search design became [kratt-search](https://github.com/chirbard/kratt-search), an Obsidian plugin. After v4, I stopped building agents and worked with Claude Code instead: [kratt-v5](https://github.com/chirbard/kratt-v5) drove coding agents, and v6 is a thin layer of hooks and notes around one Claude Code session. The search question grew into a benchmark of search systems in Estonian, which I am writing up as a paper.

---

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
