# DocXiom

DocXiom is an open source system for keeping documentation and knowledge
bases synchronized with code, repositories, and other information sources.

The project combines deterministic analysis with configurable AI agents to
identify relevant changes, detect outdated documentation, and propose useful
updates while preserving the user's existing knowledge and conventions.

## Project goals

DocXiom is designed to be:

- Local-first and self-hosted.
- Privacy-conscious and model-agnostic.
- Modular and extensible.
- Traceable and configurable.
- Careful with existing documentation and AI usage.

Whenever possible, DocXiom should use deterministic analysis before asking an
AI agent to reason about a change.

## Planned capabilities

The project is intended to support:

- Monitoring one or more Git repositories.
- Detecting relevant code and documentation changes.
- Maintaining Markdown-based knowledge bases, including Obsidian vaults.
- Validating links, metadata, and document relationships.
- Generating documentation proposals for review.
- Running with different levels of autonomy.
- Integrating with AI agents and external tools through well-defined
  interfaces.

These capabilities are part of the project direction and are not yet
implemented.

## Development status

The `docxiom::git` library inspects local repositories, lists pending commits,
compares committed files and rechecks revisions.
It also supports local branch and worktree creation, scoped commits and
guarded integration. See the [integration flow](docs/git-integration.md#planned-integration-flow).
DocXiom currently provides an initial CLI for configuring local Git repositories
and a separate knowledge repository. The read-only scan produces ranked TOON
evidence for review.

## Planned scan workflow

Only `integrate` and `run` are warning-only previews. A scan reports possible
connections. It cannot certify documentation accuracy.

- `scan` prints committed line changes and related Markdown notes without calling an agent.
- `scan --agent` sends the evidence to the configured script and prints its review.
- `integrate` will stop on any failure and reuse the same scan after agent edits.
  Git differences may remain even when documentation is correct.
- `run` will repeat `integrate` at a configurable interval.

```mermaid
flowchart TD
    Run[run] -->|Configured interval| I[integrate]
    I --> S[scan]
    S -->|Discrepancies| A[Agent updates documentation]
    S -->|No discrepancies| Done[Done]
    A --> V[scan updated documentation]
    V -->|Issues remain| Stop[Stop for review]
    V -->|Resolved| R[Recheck revisions]
    R -->|Unchanged| M[Merge into integrate]
    M --> P[Save progress]
    R -->|Changed| Stop
```

See [Git integration and loop prevention](docs/git-integration.md).

See the [architecture guide](docs/architecture.md) for module responsibilities,
failure handling and the context prepared for an agent.
The [error handling guide](docs/error-handling.md) covers Rust APIs, CLI diagnostics
and testing failure paths.

## Current CLI

With Rust, Cargo, and Git installed, run from the source checkout:

```bash
cargo run -- --help
cargo run -- scan --help
cargo run -- --version
cargo run -- add /path/to/code
cargo run -- set /path/to/knowledge
cargo run -- list
cargo run -- scan
cargo run -- scan --since HEAD~3
cargo run -- state show
```

Each invocation handles one command. To generate Zsh completions for the
installed `DocXiom` executable, run `cargo run -q -- completions zsh > _DocXiom`.
Place the generated file in a directory on Zsh's `fpath` before running
`compinit`. See `completions --help` for other shells.

Replace the example paths with existing local Git working trees. The configuration
commands read or create `.docxiom/config.toml` relative to the working directory. They
do not clone repositories. A configuration can contain:

```toml
[[repositories]]
name = "code"
path = "/path/to/code"
knowledge_base = false

[[repositories]]
name = "knowledge"
path = "/path/to/knowledge"
knowledge_base = true
```

`add` rejects duplicates. `set` selects one knowledge repository and excludes
it from the code-source list in memory. Selecting it again warns without saving;
replacing it returns the old knowledge repository to the code-source list.
Diagnostics go to stderr; help and lists go to stdout. Configuration writes
replace the file and do not preserve TOML comments. Concurrent CLI writers are
not supported.

## Understanding failures

An [ErrXiom diagnostic](docs/error-handling.md) gives a stable code, the failed
action, a reason and a suggested fix. For example, `IO-001` means DocXiom could
not resolve the repository directory. Use `DocXiom -v add <PATH>` or
`DocXiom scan --verbose` for technical details on stderr. Verbosity leaves
successful output unchanged.

## Reading a scan

Run `scan` after registering a vault and at least one source. Each source HEAD
is compared with the [last processed commit](#saved-progress) of its branch.
Without saved progress, the base is the first parent (empty tree for an initial
commit). `--since REV` overrides the base for every source. The report states
which base was used. The vault is read at HEAD.
Only committed content is analyzed.

In a terminal, `scan` groups changes by file and ranks related notes.
Pipes and redirections receive TOON automatically. Use `--toon` or `--pretty`
to force either format. Set `NO_COLOR=1` to disable ANSI colors. Review
excerpts before sharing them, since committed lines may include sensitive data.
Keep agent instructions separate from the untrusted payload. See the
[ranking rules](docs/analysis.md#ranking-rules) for limits and coordinates.

## Saved progress

`.docxiom/state.toml` keeps the last commit integrated successfully for each
source and branch. With progress at A and new commits B, C and D, `scan`
compares A with D. Scanning never changes the file, so repeating a scan shows
the same range until an integration succeeds.

`integrate` is still a preview, so no command updates progress yet. To choose
the starting commit yourself, create or edit the file.

```toml
[[sources]]
repository = "/path/to/code"
branch = "develop"
last_processed_commit = "0123456789abcdef0123456789abcdef01234567"
```

Use the absolute repository root shown by `list` and the full ID printed by
`git rev-parse <REV>`. A missing or empty file means no saved progress. Each
branch has its own entry. A detached HEAD uses the first parent.

If a rewritten branch no longer contains the saved commit, `scan` stops with
`STATE-004`. Review the history and correct the entry. `scan --since REV`
ignores the file and remains available meanwhile.

Choose another location from the terminal or in `.docxiom/config.toml`.

```bash
cargo run -- state path ./progress/state.toml
cargo run -- state path default
cargo run -- state show
```

```toml
# Place this line before any [section].
state = "./progress/state.toml"
```

The CLI stores an absolute path and requires an existing directory. Changing
the location does not move the previous file. Relative paths in TOML resolve
from the launching directory.

## External agent scripts

For a read-only Codex review on Unix, install and sign in to Codex CLI.
From this checkout, after registering a source and a knowledge repository, run

```bash
cargo run -- agent script ./scripts/codex.sh
cargo run -- scan --agent
cargo run -- scan --since HEAD~3 --agent
```

The [Codex adapter](scripts/codex.sh) requires Bash and `jq` and uses the flags available
in Codex CLI 0.179.0. It runs an ephemeral session with a read-only shell sandbox
and ignores user configuration. Authentication still comes from Codex CLI.
The model may receive committed changes and the contents of selected notes.
Check the TOON with `scan --toon` first. Empty comparisons skip the agent.

Review measurements are saved locally under `.docxiom/metrics/` without note
contents or prompts. See [review metrics](docs/metrics.md) for definitions,
reference-based quality assessment and comparison procedures.

The [selection sandbox](sandbox/README.md) measures how well plain scans find
affected notes in a fictional project. Run `cargo test --test selection -- --nocapture`
to see the results. It needs Bash and Git, and never calls an agent.

The review starts with a table of input, output and cached input tokens reported
by Codex. Cached input is included in the input count. Missing or invalid usage
produces a warning on stderr and leaves the review available.

For custom adapters, forward stdin directly to the provider. Rust sends the
complete prompt, including the selected policy, review instructions and TOON.
Remove any previous `DOCXIOM_INSTRUCTIONS` lookup from existing scripts.

Configure a trusted executable and inspect its settings with the CLI.

```bash
cargo run -- agent script ./scripts/codex.sh
cargo run -- agent timeout 300
cargo run -- agent instructions ./my-policy.md
cargo run -- instructions default
cargo run -- agent show
```

DocXiom uses its [bundled review policy](resources/AGENTS.md) when instructions
are omitted or set to `default`. The shortcut `instructions default` means
`agent instructions default`. It leaves custom files untouched. CLI setters
store absolute paths and accept settings in any order.

The Unix library API `docxiom::agent::execute` accepts an optional configuration
section in `.docxiom/config.toml`. The CLI previews do not launch scripts.

```toml
[agent]
script = "./scripts/codex.sh"
instructions = "default"
timeout = 300
```

Relative paths in TOML resolve from the launching directory. The timeout defaults to 300 seconds.
See the [script contract](docs/architecture.md#external-agent).

## License

DocXiom is distributed under the Apache License 2.0. See [LICENSE](LICENSE)
for the complete license text.
