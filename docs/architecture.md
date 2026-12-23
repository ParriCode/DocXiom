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
│   ├── error-handling.md         Recovery and diagnostic conventions
│   ├── git-integration.md        Worktrees, branches and loop prevention
│   └── documentation-guidelines.md  Rust documentation conventions
├── resources/AGENTS.md           Bundled documentation review instructions
├── src/                          Rust library and CLI
│   ├── main.rs                   Startup, parsing and exit codes
│   ├── cli/                      Command-line interface
│   │   ├── mod.rs                CLI module exports
│   │   ├── args.rs               Clap command definitions
│   │   ├── commands.rs           Typed dispatch and completions
│   │   └── console.rs            Terminal formatting and color selection
│   ├── lib.rs                    Public library modules
│   ├── analysis.rs               Ranked Git and Markdown evidence in TOON
│   ├── agent.rs                  External script execution on Unix
│   ├── config.rs                 Repository registration and TOML persistence
│   ├── error.rs                  Typed failures, causes and recovery categories
│   ├── git/                      Local Git operations
│   │   ├── mod.rs                Public API and shared types
│   │   ├── command.rs            Git process execution
│   │   ├── inspect.rs            Worktree and branch inspection
│   │   ├── diff.rs               Committed changes and revision checks
│   │   └── write.rs              Branches, worktrees, commits and integration
│   └── scan.rs                   Scan dispatch and integration previews
├── tests/                        Integration tests
│   ├── analysis.rs               Snapshot isolation, ranking and TOON output
│   ├── agent.rs                  Script protocol and deadlines
│   ├── config.rs                 Configuration loading, updates and rollback
│   ├── git.rs                    Git queries against disposable repositories
│   ├── diagnosis.rs              Error codes, guidance and privacy
│   ├── git_write.rs              Isolated Git writes and conflict handling
│   └── cli.rs                    Command output, diagnostics and exit codes
├── .gitignore                    Files excluded from version control
├── AGENTS.md                     Instructions for coding agents
├── Cargo.toml                    Package metadata and dependencies
├── Cargo.lock                    Resolved dependency versions
├── LICENSE                       Apache License 2.0
└── README.md                     Project overview and CLI examples
```

The CLI creates `.docxiom/` in its working directory, shown here at the project root.

## Current CLI

[main.rs](../src/main.rs) parses [Clap arguments](../src/cli/args.rs) and passes
one command to [commands.rs](../src/cli/commands.rs). Help, version and shell completions
work without loading configuration. [config.rs](../src/config.rs)
stores local Git roots in `.docxiom/config.toml`. `add` registers a source,
`set` selects a separate knowledge repository and `list` shows both roles.
See the [CLI examples](../README.md#current-cli) and
[failure handling before integration](git-integration.md#failure-handling-before-integration).

## Error boundaries

The library returns [`docxiom::Result<T>`](../src/error.rs). Its error type,
`DocXiomError`, uses `thiserror` to preserve the operation and cause.

| Producer | Information available to callers |
| --- | --- |
| Filesystem | Original I/O error and OS category |
| Configuration | TOML location, validation failure or serialization error |
| Git | Operation, exit status, safe diagnostic or failed precondition |
| Markdown | Note path and VaultDB frontmatter or UTF-8 error |
| Analysis | Missing input, patch encoding or TOON serialization error |
| Agent | Timeout, protocol failure or process status with bounded stderr |

[ErrXiom](https://github.com/ParriCode/ErrXiom) derives `Diagnose` for domain
errors. Library calls return `docxiom::Result<T>`. Use `ErrorContext` for
OS operations, scan labels and secondary failures. Inspect `primary()`,
`kind()` and `cleanup()` before converting a failure to a diagnosis.

Command handlers return `errxiom::Result<T>` directly. They call `diagnose()`
on domain results, select fixed CLI entries with `diagnose_as` or `context_as`,
and classify output failures with `context_by`. The renderer hides captured
sources even in verbose mode.

[commands.rs](../src/cli/commands.rs) names the action. [args.rs](../src/cli/args.rs)
handles parser failures. [main.rs](../src/main.rs) chooses the exit code and
passes the diagnosis to [console.rs](../src/cli/console.rs) for rendering.
Only `-v` or `--verbose` displays technical details.
See [error handling](error-handling.md) for examples.

## CLI backlog

- [ ] Support `add <PATH>...`. Validate all repositories before saving once.
  Leave the registration list unchanged if any path fails validation.
- [ ] Evaluate chaining commands in one invocation. Consider an explicit
  separator so paths named `set` or `scan` remain unambiguous. For now,
  use shell `&&` to stop on the first failure.

## Scan evidence

Open the [interactive analysis demo](analysis-demo.html) in a browser to inspect
the in-memory records, term sets, link maps and evidence from a fixed example.

The CLI reads existing configuration without creating it. Git supplies the
vault HEAD's regular Markdown blobs. VaultDB parses their frontmatter and
builds the wikilink graph. Each source uses a pinned base and tip. Zero-context
patches provide added and removed lines. File indexes start at 1 in `files`.
Removed line numbers refer to the base, added numbers to the tip.

Rank notes by distinct case-insensitive matches in the filename stem, YAML
and body. Each path substring scores 8, basename 5 and whole term 3. Count
each key once. Each linked direct match adds 1, capped at 2. Expand one hop
in either direction and skip ambiguous titles. Break ties by path.

The TOON report keeps the first 40 changed lines (160 characters each) and
12 highest-ranked notes per source. Omission counts describe discarded rows.
Each note shows up to six `term@line` references (0 means title) and two link
origins. Scores prioritize review and do not measure correctness.

## External agent

`scan --agent` invokes [review](../src/analysis.rs) once if any source has
changed files. The temporary workspace holds only ranked Markdown copies
from the analyzed commit and an `index.toon` mapping generated filenames
to original paths. Renaming prevents a selected `AGENTS.md` from becoming
workspace policy. The [Codex adapter](../scripts/codex.sh) requests a read-only
review and the CLI prints the response. Plain `scan` renders the structured
report in terminals and emits TOON when piped. The presentation layer in
[console.rs](../src/cli/console.rs) leaves ranking and agent input unchanged.

Call [agent::execute](../src/agent.rs) with the [agent settings](../README.md#external-agent-scripts),
an isolated workspace and the TOON string. The library starts the executable
directly in that directory with the caller's permissions and environment.
Only use trusted settings. The caller must enforce isolation and review edits.

- [agent.rs](../src/agent.rs) builds one prompt in memory. It reads the
  [embedded policy](../resources/AGENTS.md) or a non-empty UTF-8 policy file,
  adds review and workspace instructions, then appends the original TOON after
  an explicit untrusted evidence marker. The marker is guidance for the model.
- Adapters forward stdin unchanged to the provider. `DOCXIOM_WORKSPACE` identifies
  the working directory. Scripts previously using `DOCXIOM_INSTRUCTIONS` must
  remove that lookup and any prompt assembly.
- Exit 0 with UTF-8 stdout up to 4 MiB. The caller receives the text and duration.
  On failure, return a nonzero exit code. `AgentFailure` keeps up to 8 KiB of
  stderr for inspection and omits the contents from diagnostics.
- Keep subprocesses in the same process group so the timeout can stop them.
  Inspect any partial changes before retrying.

## Planned scan

[scan.rs](../src/scan.rs) runs analysis for standalone scans. Integration
previews trace one illustrative update without executing Git writes or scans.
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
