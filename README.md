# DocXiom

> [!WARNING]
> **DocXiom is experimental.**

DocXiom helps you keep Markdown notes in sync with one or more Git repositories.
Your notes live in their own repository, such as an Obsidian vault.

Suppose a commit changes a service's default port from `8080` to `9090`.
DocXiom looks for notes that mention the service or the old port and ranks
them by relevance. You can inspect the matches locally or ask an AI agent
to update the examples that still use `8080`.

## Scan your notes

You need Git and a recent stable Rust toolchain. From the DocXiom directory,
register a code repository with `add` and select your notes with `set`.

```bash
cargo run -- add /path/to/code
cargo run -- set /path/to/notes
cargo run -- scan
```

Repeat `add` for each additional code repository. Run commands from the same
directory so they share `.docxiom/config.toml`.

`scan` runs locally and reads only committed changes. The first scan covers
the latest commit on each source branch. Use `scan --since REV` to look
further back, or [try a fictional project](sandbox/README.md#explore-a-scenario-by-hand).

## Propose updates

The bundled Codex adapter requires Unix, Bash, `jq` and a signed-in Codex CLI.
Agent requests send committed changes and related notes to your provider
and may incur charges.

```bash
cargo run -- agent script ./scripts/codex.sh
cargo run -- integrate
```

The agent can propose new Markdown notes and remove obsolete ones. Every
deletion appears under **Needs review**. Integration sends the provider a list
of committed Markdown paths and can call it even when no existing note matches.
Review added and deleted paths with `git diff --name-status HEAD...integrate`
in the notes repository.

For a written review without edits, use `scan --agent` instead of `integrate`.

`integrate` checks proposed edits for broken links and damaged frontmatter,
then commits them on `docs-update` in a separate worktree and advances `integrate`.
Your current branch and uncommitted edits stay untouched.

## Review and merge

In the notes repository, inspect the proposal with `git diff HEAD...integrate`.
Check any items marked **Needs review**, even if the agent left the note
unchanged. When you're satisfied, run `git merge integrate`.

A successful integration records the last processed commit per source branch.
Future scans start there, even if you haven't merged the proposal yet.

To repeat integration every 30 minutes, run `cargo run -- run`.
Use `--every MINUTES` to change the interval. The loop stops on the first
failure. Ctrl+C lets the current cycle finish.

## Documentation

[Examples and results](sandbox/README.md) · [Analysis](docs/analysis.md) ·
[Git integration](docs/git-integration.md) · [Architecture](docs/architecture.md) ·
[Metrics](docs/metrics.md)

[Apache License 2.0](LICENSE)
