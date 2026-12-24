# DocXiom

DocXiom finds Markdown notes that a code commit may have made outdated.
It compares local Git repositories with a separate repository of notes, such
as an Obsidian vault. You can inspect the matches offline or ask an agent to
propose changes on a branch you review.

> [!WARNING]
> **DocXiom is experimental.** Start with the [sandbox](sandbox/README.md).
> A proposal can contain incorrect instructions or delete a note. Review the
> diff before merging.

## Scan local commits

From the DocXiom checkout, use Git and a recent stable Rust toolchain.
Replace both paths with local Git repositories that have at least one commit.

```bash
cargo run -- add /path/to/code
cargo run -- set /path/to/notes
cargo run -- scan --pretty
```

Repeat `add` for each source. Run commands from the same directory because
DocXiom looks for `.docxiom/config.toml` there. Use `cargo run -- list` to
check which repositories you selected.

The first scan shows the latest commit on the current branch of each source. Later scans
start at the last successful integration. To inspect a different range, use
`cargo run -- scan --since HEAD~3` if every source has that much history.
Scans never advance progress. Uncommitted edits are excluded.

## Choose what the agent can do

| Command | Result |
| --- | --- |
| `cargo run -- scan` | Local report. Piping stdout gives raw TOON. |
| `cargo run -- scan --agent` | Written review of the highest-ranked matches. |
| `cargo run -- integrate` | Checked proposals on the local `integrate` branch in the notes repository. |

The last two commands send committed changes and related notes to your
provider and may incur charges. Integration also sends **all committed Markdown
paths** and can request new notes even when the scan finds no matches.

The bundled [Codex adapter](scripts/codex.sh) needs Unix, Bash, `jq` and a
signed-in Codex CLI. Only select scripts you trust. They run with your permissions.

```bash
cargo run -- agent script ./scripts/codex.sh
cargo run -- agent show
cargo run -- integrate
```

## Review and merge

Read **Needs review** in the terminal first. It includes every deletion and
can flag unchanged notes that won't appear in the diff. In the **notes
repository**, inspect the branch and your local work.

```bash
git status --short
git diff --name-status HEAD...integrate
git diff HEAD...integrate
```

When your working tree is clean and you accept the proposal, run
`git merge integrate`. DocXiom leaves this step to you. Pending proposals
accumulate on `integrate` and progress advances even before you merge.

Back in the DocXiom directory, `cargo run -- state show` displays progress.
For periodic updates, `cargo run -- run --every 30` waits 30 minutes after
each cycle. The first failure stops the loop. Ctrl+C finishes the current cycle.

## Guides

- [Try a port change and measure edit quality](sandbox/README.md)
- [Understand why a note matched](docs/analysis.md)
- [Inspect branches and recover from integration errors](docs/git-integration.md)
- [Configure an agent or write an adapter](docs/architecture.md#external-agent)
- [Interpret timing and token counts](docs/metrics.md)

[Apache License 2.0](LICENSE)
