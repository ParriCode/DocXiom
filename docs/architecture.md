# DocXiom architecture

How the code is organized and the contracts between its parts. DocXiom is
experimental, so these contracts can change. See the [README](../README.md) for usage.

## Project layout

| Path | Content |
| --- | --- |
| [src/cli/](../src/cli) | Arguments, dispatch, terminal output |
| [src/workflow/](../src/workflow) | Operations that combine modules: review, edit, integrate, repeat |
| [src/analysis.rs](../src/analysis.rs), [src/analysis/](../src/analysis) | Finding and ranking notes. See [Analysis](analysis.md) |
| [src/agent.rs](../src/agent.rs) | Prompt and execution of the external script |
| [src/git/](../src/git) | Git inspection, diffs and writes |
| [src/config.rs](../src/config.rs), [src/state.rs](../src/state.rs), [src/storage.rs](../src/storage.rs) | Settings, saved progress and safe file replacement |
| [src/metrics.rs](../src/metrics.rs) | Measurements of agent calls. See [Metrics](metrics.md) |
| [src/error/](../src/error) | One file per error domain. See [Error handling](error-handling.md) |
| [resources/](../resources) | Bundled agent instructions for reviews and edits |
| [scripts/](../scripts) | Codex adapter and sandbox generator |
| [sandbox/](../sandbox) | Fictional project and scenarios for quality tests |
| [tests/](../tests) | Integration tests, one file per area |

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

- A module may skip layers. For example, `cli` calls `analysis` directly for a plain scan.
- Library modules return data. Only `cli` chooses formats, prints results and
  checks whether the output is a terminal.
- `AnalysisReport::root` identifies the source when recording progress. It is
  never serialized, so the path stays out of TOON and prompts.

## Error boundaries

The library returns [`docxiom::Result<T>`](../src/error/mod.rs) and keeps the typed
cause. Commands convert it to a diagnosis, name the failed action and print it
once. Captured sources stay hidden, even in verbose mode, because they can quote
private input. [Error handling](error-handling.md) has the rules and examples.

## Saved progress

[state.rs](../src/state.rs) stores one `last_processed_commit` per repository root
and branch. Git derives the pending range from it.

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

- The file is `state.toml` beside the configuration, or the path in its `state`
  setting. Loading never writes. A missing or empty file means no progress.
- A detached HEAD uses the first parent. `--since` skips the file entirely.
- `State::advance` is the only writer and `integrate` its only caller. It checks
  that each commit belongs to its branch and descends from the saved one, then
  replaces the file once for all sources. A failure keeps the previous progress.

## External agent

`scan --agent` and `integrate` run the configured script through
[agent::execute](../src/agent.rs). It does not start when nothing changed.

For reviews, the temporary workspace contains numbered Markdown copies and
`index.toon`, which maps them to original paths. For edits, the prompt includes
the complete related notes inline and an inventory of committed Markdown paths.
Even without a match, source changes can warrant new notes. The agent returns JSON without using tools.

Scripts inherit the user's permissions and environment. The working directory
alone provides no isolation. The [Codex adapter](../scripts/codex.sh) uses
read-only mode for both tasks and disables the shell for edits.

### Script contract

| Item | Meaning |
| --- | --- |
| stdin | Complete prompt: policy, task instructions, then evidence marked as untrusted. Forward it unchanged. |
| `DOCXIOM_WORKSPACE` | Absolute working directory |
| `DOCXIOM_TASK` | `review` or `edit`. Both return results on stdout. |
| `DOCXIOM_MODEL`, `DOCXIOM_EFFORT` | Configured values, unset without them. Pass them to the provider. |
| stdout | UTF-8 up to 4 MiB, as review text or edit JSON, optionally wrapped in the envelope below |
| Exit code | 0 on success. DocXiom never prints stderr from a failed script. |

For edits, encode the JSON response as the envelope’s `review` string. Counts are nonnegative, cached input is optional
and cannot exceed the total. Missing or invalid usage only causes a warning.

```json
{"docxiom_agent": 1, "review": "...", "usage": {"input_tokens": 1200, "output_tokens": 80, "cached_input_tokens": 400}}
```

Keep subprocesses in the script's process group so the timeout can stop them.

## Documentation edits

[workflow::propose_edits](../src/workflow/edit.rs) applies the
[JSON response](../resources/edit.schema.json) in memory. Each note ID needs
one decision with a reason. Set `review` to flag unresolved questions, even
when keeping the original.

```json
{"changes":[{"note":"note-1.md","action":"keep","review":true,"reason":"Deployment date unknown"}]}
```

Use `edit` with an array of `edits` containing exact `find` and `replace` strings,
or `rewrite` with the full Markdown in `content`. Use `delete` with a supplied ID
only when the whole note is obsolete. DocXiom flags every deletion for review.
For `create`, supply a fresh relative Markdown path in `note` and full `content`.
A new title must be unique across folders, ignoring case. Hidden paths,
`AGENTS.md`, symlinks and Git-ignored destinations are blocked. For example,
a scan with no matching notes can return

```json
{"changes":[{"action":"create","note":"API/Webhooks.md","content":"# Webhooks\n","review":false,"reason":"New public endpoint"}]}
```

DocXiom checks the proposed snapshot, including incoming links from unselected
notes. It recognizes VaultDB wikilinks and inline local Markdown links ending in
`.md`. Check reference-style links and anchors manually. A failed check rejects
the batch. An empty `changes` list is valid only without supplied note IDs.

| Check | Code |
| --- | --- |
| TOON fits in 256 KiB before notes are appended, or the agent never starts | `EDIT-001` |
| Valid JSON with one explained decision per note | `EDIT-002` |
| Matches are unique and disjoint in the original. Edited text differs, contains no NUL and is nonblank | `EDIT-004` |
| YAML frontmatter remains present and valid | `EDIT-005` |
| No newly broken note links | `EDIT-006` |
| Safe creation path and unique title | `EDIT-008` |

These checks find structural damage, not false statements. A person must review
the diff before merging. Rejected attempts still record their token usage.

## Integration

[workflow::integrate](../src/workflow/integrate.rs) publishes the accepted edits.
The [Git guide](git-integration.md#integration-flow) has the steps, branches and
stop codes. These decisions explain its design:

- **Progress is saved last.** A failure in between repeats an analysis but never
  skips a change.
- **There is no second scan.** A scan compares source commits, so it would report
  the same changes after a correct edit.
- **Nothing is omitted.** The agent receives every related note and changed line.
  The limits of `scan` only shorten what people and reviews see.
- **Cycles never overlap.** `run` calls `integrate` through
  [workflow::repeat](../src/workflow/repeat.rs) and ends at the first failure.
  Git and the agent have their own process groups, so Ctrl+C does not reach them.

## Backlog

- [ ] Compare token usage with an agent that has direct access to the vault.
- [ ] Support `add <PATH>...`, saving only if every path is valid.
