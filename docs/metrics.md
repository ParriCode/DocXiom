# Metrics

For each agent call, DocXiom tries to save a JSON record in
`.docxiom/metrics/`, including failed and rejected attempts. Plain scans and runs
that do not start the agent save nothing. `scan --agent` also prints a summary table
before the review. A failed metrics write produces a warning and preserves the result.

## Measurements

| Field | Meaning and use |
| --- | --- |
| `schema_version`, `docxiom_version` | Identify the measurement format and application version. |
| `task` | `review` or `edit`. Compare tokens only between records with the same task. |
| `knowledge_commit`, `sources` | Pin the documentation and source comparisons for repeatable cases. Source order follows configuration. |
| `recorded_unix_ms` | Time the record was created, after analysis and before agent execution. |
| `evidence_bytes` | UTF-8 bytes of TOON, included in the prompt. |
| `prompt_bytes` | Exact stdin prompt size including policy and evidence, available after successful execution. Bytes are not tokens. |
| `note_bytes`, `selected_notes` | Size and count of unique notes. Only edits include these bytes in `prompt_bytes`. Reviews provide files the agent can read. |
| `candidate_matches` | Candidate count summed across sources, including omitted candidates. A note matched by two sources counts twice. |
| `usage.input_tokens` | Cumulative input reported by the provider, including cached input and repeated context. |
| `usage.cached_input_tokens` | Cached subset of input. Subtract it from input for uncached tokens. Unknown cache usage stays null. |
| `usage.output_tokens` | Generated tokens reported by the provider. |
| `activity.tool_calls` | Completed command, MCP, search and file-change events reported by the Codex adapter. Not a count of internal model requests. |
| `activity.completed_turns` | Completed agent turns. One turn can contain several model requests. |
| `activity.model_calls` | Actual model requests when observable. The current Codex adapter leaves this null. |
| `activity.model` | Model identifier only when an event explicitly reports it. Otherwise null. |
| `configured_model` | Model requested with `agent model`. Null when the provider chose it. The request does not prove which model answered. |
| `configured_effort` | Reasoning effort requested with `agent effort`. Null when the provider chose it. |
| `agent_ms` | Subprocess and pipe exchange duration on successful execution. Failed attempts leave this null. |
| `total_ms` | Analysis, workspace preparation, execution and explicit cleanup time, measured with a monotonic clock. Excludes metrics persistence and final presentation. |
| `timeout_seconds` | Configured deadline for reproducible comparisons. |
| `succeeded` | Whether the review returned text, or the edits passed every check, and workspace cleanup succeeded. |

Unknown data is `null`, never an invented zero. A missing or invalid usage block
warns without losing the review. Legacy plain-text adapters have no activity data.
The current adapter does not guarantee a model identity is present in its events.

## Compare quality and cost

A record cannot tell whether a result is right. `selection_evaluation` and
`review_evaluation` stay null until a person fills them in a copy of the record.
`Evaluation` then computes precision, TP / (TP + FP), and recall, TP / (TP + FN).

The [sandbox](../sandbox/README.md) measures note selection for free and edits with
a real agent. To compare two runs fairly:

- Keep the same commits, instructions, tools and expected results. Records do not
  identify the instructions or tools.
- Set the model and effort with `agent model` and `agent effort`.
- Repeat each case. Compare quality first, then tokens. A cheaper run that misses
  notes is not a saving.
- Report cached and uncached input separately. DocXiom does not calculate prices.

```bash
jq '{succeeded, configured_model, selected_notes, usage, total_ms}' .docxiom/metrics/*.json
```

## Storage and privacy

Records omit prompts, note contents, source excerpts, responses, stderr, paths and
source names. Files are readable only by their owner on Unix and appear complete or
not at all, although a power failure can still lose one. If saving fails, DocXiom
warns once and keeps the result.

Records accumulate until you remove them. Do not commit them.
