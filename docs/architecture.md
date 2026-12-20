# DocXiom architecture

DocXiom aims to keep a Markdown knowledge base in sync with one or more
Git projects. Obsidian is the first target.

## Project layout

```text
DocXiom/
├── .docxiom/                     Local settings created by the CLI
│   └── config.toml               Registered Git repositories and their roles
├── docs/                         Design and development guides
│   ├── architecture.md           Project layout and scan workflow
│   ├── git-integration.md        Worktrees, branches and loop prevention
│   └── documentation-guidelines.md  Rust documentation conventions
├── src/                          Rust library and CLI
│   ├── main.rs                   Command dispatch and console output
│   ├── lib.rs                    Public library modules
│   ├── config.rs                 Repository registration and TOML persistence
│   ├── git.rs                    Git inspection (draft)
│   └── scan.rs                   Scan state machine (planned)
├── tests/                        Integration tests
│   └── config.rs                 Configuration loading, updates and rollback
├── .gitignore                    Files excluded from version control
├── AGENTS.md                     Instructions for coding agents
├── Cargo.toml                    Package metadata and dependencies
├── Cargo.lock                    Resolved dependency versions
├── LICENSE                       Apache License 2.0
└── README.md                     Project overview and CLI examples
```

The CLI creates `.docxiom/` in its working directory, shown here at the project root.

## Current CLI

[main.rs](../src/main.rs) handles commands. [config.rs](../src/config.rs)
stores local Git roots in `.docxiom/config.toml`. `add` registers a source,
`set` selects a separate knowledge repository and `list` shows both roles.
See the [CLI examples](../README.md#current-cli).

## Planned scan

`scan` will run once. The future `run` daemon will schedule the same workflow.
`src/scan.rs` will manage transitions and `src/git.rs` will inspect Git
without modifying repositories.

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

1. **Knowledge repository.** Check the agent's worktree is clean, then
   identify user commits missing from `integrate`. See the
   [Git integration workflow](git-integration.md) for loop prevention.
2. **Code repositories.** Compare commits and read files from the inspected
   commits. Ignore staged, unstaged and untracked changes. A dirty working
   tree does not block the scan. Local edits alone never trigger a proposal.

Any active state can enter `Failed` with the stage, path and cause.

Deterministic checks skip irrelevant changes and flag uncertain cases for
review. The agent receives user-approved instructions separately from scan
evidence such as relevant diffs and related notes. Repository content cannot
grant permissions. The user's uncommitted edits stay in their own worktree.
