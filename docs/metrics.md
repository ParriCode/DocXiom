# Review metrics

`scan --agent` shows a measurement table and provider token usage before the review.
Each attempted review with a prepared workspace writes a versioned JSON record under
`.docxiom/metrics/review-*.metrics.json`, relative to the process working directory.
Plain `scan` and unchanged comparisons produce no records. Preparation errors before
workspace creation produce no record. Agent failures and empty reviews do produce
records with `succeeded: false`. Successful cleanup is required for success.

## Measurements

| Field | Meaning and use |
| --- | --- |
| `schema_version`, `docxiom_version` | Identify the measurement format and application version. |
| `task` | `review` or `edit`. Compare tokens only between records with the same task. |
| `knowledge_commit`, `sources` | Pin the documentation and source comparisons for repeatable cases. Source order follows configuration. |
| `recorded_unix_ms` | Time the record was created, after analysis and before agent execution. |
| `evidence_bytes` | UTF-8 bytes of TOON, included in the prompt. |
| `prompt_bytes` | Exact stdin prompt size including policy and evidence, available after successful execution. Bytes are not tokens. |
| `note_bytes`, `selected_notes` | Size and number of unique note copies available to the agent. These are separate from prompt bytes and are not necessarily all read. |
| `candidate_matches` | Candidate count summed across sources, including omitted candidates. A note matched by two sources counts twice. |
| `usage.input_tokens` | Cumulative input reported by the provider, including cached input and repeated context. |
| `usage.cached_input_tokens` | Cached subset of input. Subtract it from input for uncached tokens. Unknown cache usage stays null. |
| `usage.output_tokens` | Generated tokens reported by the provider. |
| `activity.tool_calls` | Completed command, MCP, search and file-change events reported by the Codex adapter. Not a count of internal model requests. |
| `activity.completed_turns` | Completed agent turns. One turn can contain several model requests. |
| `activity.model_calls` | Actual model requests when observable. The current Codex adapter leaves this null. |
| `activity.model` | Model identifier only when an event explicitly reports it. Otherwise null. |
| `agent_ms` | Subprocess and pipe exchange duration on successful execution. Failed attempts leave this null. |
| `total_ms` | Analysis, workspace preparation, execution and explicit cleanup time, measured with a monotonic clock. Excludes metrics persistence and final presentation. |
| `timeout_seconds` | Configured deadline for reproducible comparisons. |
| `succeeded` | Whether the review returned text, or the edits passed every check, and workspace cleanup succeeded. |

Unknown data is `null`, never an invented zero. A missing or invalid usage block
warns without losing the review. Legacy plain-text adapters have no activity data.
The current adapter does not guarantee a model identity is present in its events.

## Assess quality against reference cases

`selection_evaluation` and `review_evaluation` start as null. They require a human
reference and are not inferred from the agent's confidence or note scores. Each
assessment contains `true_positives`, `false_positives` and `false_negatives`.

For selection, count relevant selected notes, irrelevant selected notes and missed
relevant notes. For review quality, count verified findings, false findings and
missed findings. `Evaluation::precision()` computes TP / (TP + FP), and
`Evaluation::recall()` computes TP / (TP + FN). A zero denominator returns None.
You can annotate a copy of the JSON record with the assessment counts.

The [selection sandbox](../sandbox/README.md) evaluates note selection automatically
against eight versioned cases, without an agent. Run it with
`cargo test --test selection -- --nocapture`. It does not fill `selection_evaluation`
in review records. Review quality still requires human assessment.

To compare agent reviews, start with three fixed cases in disposable repositories.
The sandbox scenarios `ignore-pattern`, `request-timeout` and `endpoint-rename`
cover similar changes:

1. An ignore-pattern change with no expected documentation findings.
2. A configuration change that affects a few known notes.
3. An API change that affects several linked notes, alongside irrelevant notes.

Keep the same commits, model, instructions, tool configuration and expected results
for every comparison. The record pins commits but does not fingerprint instructions
or tools. Generate the sandbox repositories with `scripts/sandbox.sh`, which pins their commits.
Run several repetitions. Compare selection precision and recall first, then total
tokens, cache usage, tools and duration. Record cache usage for every repetition.
An absent model identifier must be supplied by your controlled test configuration
before comparing runs across models. A smaller prompt is useful only when the
review still finds the expected issues. No monetary cost is inferred from tokens.

For example, inspect the records locally with jq:

```bash
jq '{succeeded, selected_notes, prompt_bytes, usage, total_ms, activity}' .docxiom/metrics/*.json
```

## Storage and privacy

JSON records omit prompts, note contents, source excerpts, responses, raw stderr,
repository paths and source names. Files are created with owner-only permissions
on Unix and published atomically under unpredictable unique names. A persistence
failure emits one safe warning and leaves the review result unchanged. Atomic
publication does not guarantee survival of a power failure because the directory
is not synced. Records accumulate until you remove them. Do not commit them.
