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
cargo run -- add /path/to/code
cargo run -- set /path/to/knowledge
cargo run -- list
cargo run -- scan
cargo run -- scan --since HEAD~3
```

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

## Reading a scan

Run `scan` after registering a vault and at least one source. Each source HEAD
is compared with its first parent (empty tree for an initial commit).
`--since REV` overrides the base for every source. The vault is read at HEAD.
Only committed content is analyzed.

Standard output is one TOON payload suitable for an agent's stdin. Review
excerpts before sharing them, since committed lines may include sensitive data.
Keep agent instructions separate from the untrusted payload. See the
[ranking rules](docs/architecture.md#scan-evidence) for limits and coordinates.

## External agent scripts

The Unix library API `docxiom::agent::execute` accepts an optional configuration
section in `.docxiom/config.toml`. The CLI previews do not launch scripts.

```toml
[agent]
script = "./.docxiom/agent.sh"
instructions = "./.docxiom/AGENTS.md"
timeout = 300
```

Paths resolve from the launching directory. Supply a trusted executable and a
separate documentation policy. The timeout defaults to 300 seconds.
See the [script contract](docs/architecture.md#external-agent).

## License

DocXiom is distributed under the Apache License 2.0. See [LICENSE](LICENSE)
for the complete license text.
