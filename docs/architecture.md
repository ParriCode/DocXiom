# DocXiom architecture

Start at [command dispatch](../src/cli/commands.rs). A local scan runs
[analysis](analysis.md) directly. Reviews and integrations share an
[agent session](../src/workflow/session.rs) that builds the prompt, runs the
adapter, validates the response, cleans up and records [metrics](metrics.md).
Only [integration](git-integration.md#integration-flow) publishes note changes.
[Repeated runs](../src/workflow/repeat.rs) reload settings between cycles.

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

[Source loading](../src/analysis/load.rs) pins each source tip and chooses
the comparison base in this order.

1. `scan --since REV` resolves the same revision expression in each source
   and bypasses the state file.
2. On a branch with [saved progress](../src/state.rs), use its last processed
   commit. Stop with `STATE-004` if it is outside the current history.
3. Otherwise use the first parent, or the empty tree for a root commit.
   A detached source supports scans only.

Use `state show` to inspect the file and commits. `state path PATH` selects
another file without copying history. `state path default` restores
`.docxiom/state.toml`. A missing or empty file starts a fresh comparison.
[State tests](../tests/state.rs) cover branch switches and rewritten history.

## External agent

Use `agent show` to inspect the [configured adapter](../src/agent.rs).
The following commands take one argument each.

| Command | Argument |
| --- | --- |
| `agent script` | Trusted executable. Scripts inherit your permissions and environment. |
| `agent instructions` | UTF-8 policy file for both tasks, or `default` for the bundled [review](../resources/AGENTS.md) and [edit](../resources/EDIT.md) policies |
| `agent model`, `agent effort` | Provider-supported value or `default` to omit the setting |
| `agent timeout` | Positive whole seconds. A timeout stops the process group. Detached children may survive. |

The [Codex adapter](../scripts/codex.sh) ignores personal Codex configuration,
uses read-only mode for both tasks and disables the shell for edits.
A custom script must enforce its own restrictions.

### Script contract

Forward stdin unchanged. It contains the policy, task instructions and
untrusted repository evidence. The script starts in `DOCXIOM_WORKSPACE`.
`DOCXIOM_MODEL` and `DOCXIOM_EFFORT` are unset unless explicitly requested.

| `DOCXIOM_TASK` | Input alongside TOON changes | Expected result |
| --- | --- | --- |
| `review` | Numbered Markdown copies in the workspace. `index.toon` maps IDs to paths. | Nonempty review text |
| `edit` | All committed Markdown paths, then matched notes inline with IDs and byte counts | [JSON proposal](#documentation-edits) |

Exit with zero and write up to 4 MiB of UTF-8 to stdout. Return the result
directly or encode it as the `review` string in this envelope. For edits
the string itself contains JSON. Missing or invalid usage produces a warning.

```json
{"docxiom_agent":1,"review":"No corrections needed.","usage":{"input_tokens":1200,"cached_input_tokens":400,"output_tokens":80}}
```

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
The new file name without its extension must be unique across folders, ignoring case. Hidden paths,
`AGENTS.md`, symlinks and Git-ignored destinations are blocked. For example,
an agent with no matching notes can return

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
| YAML parses and a previously nonempty header still has fields | `EDIT-005` |
| No newly broken note links | `EDIT-006` |
| Safe creation path and unique title | `EDIT-008` |

Check factual claims in the diff. A commit alone does not establish deployment.

See the [proposal checks](../src/workflow/edit.rs), [worktree checks](../src/workflow/integrate.rs)
and [rejection tests](../tests/editing.rs).
