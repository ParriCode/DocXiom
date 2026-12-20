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

DocXiom currently provides an initial CLI for configuring local Git repositories
and a separate knowledge repository. Change analysis and agent integration are
planned.

## Planned scan workflow

The proposed `scan` command will inspect the knowledge repository first,
then check code repositories. It will analyze committed changes while leaving
local edits untouched. See [Git integration and loop prevention](docs/git-integration.md).
The future `run` daemon will schedule the same scan. Neither command is
available yet.

```mermaid
stateDiagram-v2
    [*] --> Initializing
    Initializing --> InspectingKnowledgeBase
    InspectingKnowledgeBase --> InspectingRepositories
    InspectingRepositories --> AnalyzingChanges
    AnalyzingChanges --> BuildingContext: Relevant changes
    AnalyzingChanges --> Completed: No relevant changes
    BuildingContext --> Completed
    Completed --> [*]
```

See the [architecture guide](docs/architecture.md) for module responsibilities,
failure handling and the context prepared for an agent.

## Current CLI

With Rust, Cargo, and Git installed, run from the source checkout:

```bash
cargo run -- --help
cargo run -- add /path/to/code
cargo run -- set /path/to/knowledge
cargo run -- list
```

Replace the example paths with existing local Git working trees. These commands
read or create `.docxiom/config.toml` relative to the working directory. They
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

## License

DocXiom is distributed under the Apache License 2.0. See [LICENSE](LICENSE)
for the complete license text.
