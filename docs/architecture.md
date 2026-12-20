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
│   ├── git/                      Local Git operations
│   │   ├── mod.rs                Public API and shared types
│   │   ├── command.rs            Git process execution
│   │   ├── inspect.rs            Worktree and branch inspection
│   │   ├── diff.rs               Committed changes and revision checks
│   │   └── write.rs              Branches, worktrees, commits and integration
│   ├── vault.rs                  Reserved for vault access
│   └── scan.rs                   Warning-only CLI handlers
├── tests/                        Integration tests
│   ├── config.rs                 Configuration loading, updates and rollback
│   ├── git.rs                    Git queries against disposable repositories
│   ├── git_write.rs              Isolated Git writes and conflict handling
│   └── cli.rs                    Placeholder command behavior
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

[scan.rs](../src/scan.rs) traces one illustrative update with warnings.
It skips the [Git operations](../src/git/mod.rs) available in the library.
See the [integration flow](git-integration.md#planned-integration-flow) for the full sequence.
`run` traces one call to `integrate` and exits without scheduling.

In the planned workflow, standalone `scan` ends with a read-only report.
Only `integrate` can request agent edits. It will reuse `scan` against the
candidate documentation and the same source revisions. A remaining Git diff
alone is not a discrepancy. Any failed stage stops the workflow.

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

1. **Knowledge repository.** Before integration, require a clean agent worktree. During scans,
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
