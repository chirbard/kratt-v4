# kratt-v4

Reads an Obsidian vault and answers questions over it through a Telegram bot.
**It never edits the user's notes.** Start at `roadmap/roadmap.md` — it indexes
the design notes, the build state, and the hazards this vault actually
produces. Read the relevant ones before any judgement call.

The code's own map is `src/main.rs`: one commented line per module, then the
`MODES` table that `main` dispatches on and `--help` prints. A new mode is a
row in that table, and a new module gets its one-line comment where it is
declared. Keep it that way; it is what makes the README unnecessary.

## Code rules

- `cargo clippy` must pass clean — no warnings, and **no `#[allow]` escapes**.
  If a lint fires, change the code, not the lint. `clippy.toml` bans iterator/
  Option/Result combinators in favour of explicit loops, caps functions at 40
  lines and cognitive complexity at 9. It is strict on purpose.
- Feature-based directory layout: each feature owns its module, no
  cross-contamination between features; dependencies flow inward (hexagonal-
  lite: core has no knowledge of the gateway, the gateway has no knowledge of
  storage internals).
- New logic adds unit tests for what it touches; DB-touching logic gets an
  in-memory harness (`Builder::new_local(":memory:")`) rather than staying
  untested.

## Vault boundary

- The app resolves the vault **only** from `VAULT_PATH` in config — never
  through the `roadmap` symlink. Vault access must not depend on repo layout.
- Machine-written files live under `<vault>/kratt/` only. Nothing — not the
  app, not Claude Code — ever writes to `notes/`, `files/` or `Templates/`.
- Read access differs by who is reading, so keep the two apart:
  - **Claude Code (you):** never read or index `notes/`, `files/`,
    `Templates/`. They are the user's, and not your business.
  - **The kratt app:** indexes and reads `notes/` — that is the whole product.
    Read-only, always. `files/` and `Templates/` stay out of the index.

## Roadmap

`roadmap/` is a symlink to `~/Documents/obsidian/life/kratt/roadmap/`
(gitignored — its absolute path breaks on other machines). `ripgrep` and
`find` do not follow symlinks without `-L`, so searching from inside the repo
can miss roadmap files even though reading a known path works. When search
comes up empty, use the absolute path.

The vault is its own git repo and auto-commits daily. **After a meaningful
roadmap change, commit it yourself:**

```sh
git -C ~/Documents/obsidian/life commit -m "..." -- kratt/
```

The message says *why*, not what — the daily auto-commit already captures
what, with no rationale. This is the only place decision rationale is recorded
for free, and `git log -- kratt/` is how a later session reconstructs how a
decision was reached and what was rejected.

Path-scoped to `kratt/` and never wider: the agent writes only `kratt/`, the
user writes only `notes/`, and those disjoint paths are what make this safe
alongside the daily commit. Never `git add -A` in the vault. Never commit
paths outside `kratt/`.

A roadmap edit is not committed just because `kratt-v4` is clean — they are
different repos.

## Sibling repos

`kratt-v2` is a frozen experiment record tagged `v2.0`: read it for
conventions, never modify it. Code is copied between the repos, never shared
through a crate — they must stay uncoupled.
