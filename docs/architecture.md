# DocXiom architecture

DocXiom aims to keep a Markdown knowledge base in sync with one or more
Git projects. Obsidian is the first target.

## Project layout

```text
DocXiom/
├── .docxiom/                     Local settings created by the CLI
│   ├── config.toml               Registered Git repositories and their roles
│   └── state.toml                Last processed commit per source and branch
├── docs/                         Design and development guides
│   ├── architecture.md           Project layout and scan workflow
│   ├── analysis.md               Analysis sequence, modules and ranking rules
│   ├── error-handling.md         Recovery and diagnostic conventions
│   ├── git-integration.md        Worktrees, branches and loop prevention
│   └── documentation-guidelines.md  Rust documentation conventions
├── resources/AGENTS.md           Bundled documentation review instructions
├── sandbox/                      Fictional project, vault and selection scenarios
├── scripts/                      Codex adapter and sandbox generator
├── src/                          Rust library and CLI
│   ├── main.rs                   Startup, parsing and exit codes
│   ├── cli/                      Command-line interface
│   │   ├── mod.rs                CLI module exports
│   │   ├── args.rs               Clap command definitions
│   │   ├── commands.rs           Typed dispatch and completions
│   │   └── console.rs            Terminal formatting and color selection
│   ├── lib.rs                    Public library modules
│   ├── analysis.rs               Main analysis sequence and public API
│   ├── analysis/                 One module per analysis step
│   │   ├── model.rs              Data passed between phases
│   │   ├── load.rs               Vault, sources and saved progress
│   │   ├── patch.rs              Git patch to numbered lines
│   │   ├── references.rs         Search terms from changed lines
│   │   ├── search.rs             Notes that mention the change
│   │   ├── links.rs              Direct neighbors of matched notes
│   │   └── synthesis.rs          Ranking, limits and TOON encoding
│   ├── agent.rs                  External script execution on Unix
│   ├── config.rs                 Repository registration and TOML persistence
│   ├── metrics.rs                Local review measurements and quality counts
│   ├── state.rs                  Saved progress per source and branch
│   ├── storage.rs                Safe replacement of TOML files
│   ├── error/                    One file per error domain
│   │   ├── mod.rs                Shared error type and I/O categories
│   │   └── context.rs            Operations, scopes and secondary failures
│   ├── git/                      Local Git operations
│   │   ├── mod.rs                Public API and shared types
│   │   ├── command.rs            Git process execution
│   │   ├── inspect.rs            Worktree and branch inspection
│   │   ├── diff.rs               Committed changes and revision checks
│   │   └── write.rs              Branches, worktrees, commits and integration
│   └── workflow/                 Operations that combine modules
│       ├── session.rs            Agent workspace, execution and metrics
│       ├── review.rs             Read-only review
│       ├── edit.rs               Edits on copies and their checks
│       └── preview.rs            Integration previews
├── tests/                        Integration tests
│   ├── analysis.rs               Snapshot isolation, ranking and TOON output
│   ├── agent.rs                  Script protocol and deadlines
│   ├── config.rs                 Configuration loading, updates and rollback
│   ├── state.rs                  Saved progress, base selection and rewritten history
│   ├── git.rs                    Git queries against disposable repositories
│   ├── diagnosis.rs              Error codes, guidance and privacy
│   ├── selection.rs              Note selection quality against the sandbox
│   ├── editing.rs                Edit quality with simulated agents
│   ├── sandbox/mod.rs            Shared scenarios and repository generation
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

## Module layers

Each module uses only the layers below it.

```mermaid
flowchart TD
    CLI[cli: arguments and display] --> W[workflow: combined operations]
    W --> M[metrics]
    M --> A[analysis: load, analyze, synthesize]
    A --> C[config]
    C --> S[state]
    C --> G[agent: script execution]
    S --> F[git, storage]
    F --> E[error]
    G --> E
```

- Arrows show the order. A module may also skip layers, for example `cli` calls
  `analysis` directly for a plain scan.
- Library modules return data. Only `cli` chooses formats, prints results and
  checks whether the output is a terminal.
- `workflow` joins modules that do not know each other. `integrate` belongs there
  and can reuse `analysis::report` and `workflow::review`.
- `AnalysisReport::root` identifies the source when recording progress. It is
  never serialized, so the path stays out of TOON and prompts.

## Error boundaries

The library returns [`docxiom::Result<T>`](../src/error/mod.rs). Its error type,
`DocXiomError`, uses `thiserror` to preserve the operation and cause.

| Producer | Information available to callers |
| --- | --- |
| Filesystem | Original I/O error and OS category |
| Configuration | TOML location, validation failure or serialization error |
| State | TOML location, invalid entry or a commit outside the branch history |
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

A scan loads every input, analyzes it in memory and synthesizes a report.
[Analysis](analysis.md) explains the sequence, each module and the ranking rules.

## Saved progress

[state.rs](../src/state.rs) stores one `last_processed_commit` per canonical
repository root and branch. Git derives the pending range from that commit,
so the file never lists individual commits.

```mermaid
flowchart TD
    S[scan] --> E{--since supplied?}
    E -->|Yes| R[Use that revision]
    E -->|No| P{Progress for this branch?}
    P -->|No| F[Use the first parent]
    P -->|Yes| A{Ancestor of HEAD?}
    A -->|Yes| L[Use the last processed commit]
    A -->|No| X[Stop with STATE-004]
```

- `DocxiomConfig::state_path` returns the `state` setting or `state.toml` beside
  the configuration. `state path` validates and saves a custom location.
- Loading is read-only. A missing or empty file means no progress. Malformed
  entries stop the scan. An explicit `--since` skips the file entirely.
- `State::advance` is the only writer. It accepts every source completed by one
  integration, checks that each commit belongs to its branch and descends from
  the saved one, then replaces the file once. Failures keep the previous progress.
- `integrate` must call `advance` last, with the source tips pinned by its scan.
  The current preview only logs that step.

## External agent

`scan --agent` invokes [review](../src/workflow/review.rs) once if any source has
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
  the working directory. `DOCXIOM_TASK` is `review` or `edit`. Only `edit` may
  write, and only in that directory. Scripts previously using `DOCXIOM_INSTRUCTIONS` must
  remove that lookup and any prompt assembly.
- The Bash Codex adapter uses `--json` and `jq` to return a JSON envelope.
  Rust reads `{"docxiom_agent":1,"review":"...","usage":{"input_tokens":1200,"output_tokens":80,"cached_input_tokens":400}}`.
  Counts are nonnegative integers. Cached input is optional and cannot exceed
  total input. Usage is summed across completed turns. No raw event log is
  displayed. A table precedes the review in terminal and redirected output.
  Plain-text adapters still work. Missing or invalid usage emits a warning
  without discarding the review. Unavailable cache counts are shown as unavailable.
- Exit 0 with UTF-8 stdout up to 4 MiB. The caller receives the text and duration.
  On failure, return a nonzero exit code. `AgentFailure` keeps up to 8 KiB of
  stderr for inspection and omits the contents from diagnostics.
- Keep subprocesses in the same process group so the timeout can stop them.
  Inspect any partial changes before retrying.

## Documentation edits

[workflow::propose_edits](../src/workflow/edit.rs) lets the agent update copies of
the candidate notes. No CLI command calls it yet, and it never writes to the
knowledge repository. `integrate` will commit the accepted text.

```mermaid
flowchart TD
    A[Analyze with complete changes] --> B{Candidate notes?}
    B -->|No| N[Nothing to edit]
    B -->|Yes| C[Copy notes to a temporary workspace]
    C --> D[Agent edits copies and writes decisions.json]
    D --> E{All checks pass?}
    E -->|No| R[Discard everything and explain why]
    E -->|Yes| P[Return new text, reasons and metrics]
```

The agent uses the [edit policy](../resources/EDIT.md) or the custom instructions.
It gives a reason for every copy in `decisions.json`.

```json
{"note-1.md": {"changed": true, "reason": "The port is now 9090"}}
```

| Check | Code |
| --- | --- |
| The complete evidence fits in 256 KiB, or the agent never starts | `EDIT-001` |
| Every copy has a decision with a reason | `EDIT-002` |
| No file was created, deleted or replaced by a symlink | `EDIT-003` |
| Each decision matches the file contents | `EDIT-004` |
| YAML frontmatter remains present and valid | `EDIT-005` |
| New links point to existing notes | `EDIT-006` |
| Notes remain UTF-8 | `EDIT-007` |

These checks find structural damage, not false statements. A person reviews the
diff before merging. Rejected attempts still record their token usage.

## Planned scan

[commands.rs](../src/cli/commands.rs) runs analysis for standalone scans.
[Integration previews](../src/workflow/preview.rs) trace one illustrative update without executing Git writes or scans.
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
    M --> P[Save progress]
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

## Review measurements

`workflow::review` collects context sizes, pinned revisions and execution times.
`agent::execute` measures exact prompt bytes and accepts optional usage and activity
metadata from adapters. The Bash adapter counts completed tool events and turns;
unknown model identity and internal model request counts remain absent.
`metrics::ReviewMetrics` publishes owner-only JSON records under `.docxiom/metrics`.
A storage failure warns without changing the review outcome. Plain scan remains
read-only. `scan --agent` writes local metrics as well as temporary review files.
See [measurement definitions and evaluation procedures](metrics.md).
