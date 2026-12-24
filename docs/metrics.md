# Read agent metrics

After an agent attempt, inspect the JSON files in `.docxiom/metrics/` from
the directory where you ran DocXiom.

```bash
jq '{task, succeeded, configured_model, selected_notes, usage, agent_ms, total_ms}' .docxiom/metrics/*.json
```

[Agent sessions](../src/workflow/session.rs) record failures and rejected
proposals too. Local scans and cycles that skip the agent create no record.
If saving fails, DocXiom warns once and keeps the result.

## Interpret a record

| Question | Fields and interpretation |
| --- | --- |
| What ran? | `task` is `review` or `edit`. `knowledge_commit` and `sources` identify the notes revision and each source range in configuration order. |
| Did it work? | `succeeded` means the session accepted the response and cleaned up. Git publication and progress saving happen later. |
| Where did time go? | `total_ms` covers analysis through cleanup. `agent_ms` covers the successful subprocess exchange. Neither includes Git publication. |
| What reached the adapter? | `prompt_bytes` measures stdin. It includes `evidence_bytes` and, for edits, `note_bytes`. Reviews supply separate note files. Bytes and tokens measure different things. |
| How many notes? | `candidate_matches` counts matches across sources before trimming. `selected_notes` counts distinct notes supplied. |
| Which model answered? | `configured_model` and `configured_effort` record requests. Only `activity.model` records a provider-reported identity. |
| How many requests? | The [Codex adapter](../scripts/codex.sh) counts tool executions and completed turns. Internal `activity.model_calls` remains unknown. |

Unknown values are `null`. When reported, `usage.cached_input_tokens` is part
of `usage.input_tokens`. Subtract it to get uncached input. Report
`usage.output_tokens` separately. DocXiom does not calculate prices.

## Compare runs

Repeat the [same sandbox case](../sandbox/README.md#evaluate-a-real-agent)
with fixed commits, policy, adapter and timeout. Record the policy and adapter
versions separately. Compare correctness before latency or token counts.

The [evaluation code](../src/metrics.rs) leaves quality fields empty until
assessed against reference cases. Precision measures the share of selected
items that were relevant. Recall measures the share of relevant items found.
An empty denominator gives no score.

## Privacy

[Records](../src/metrics.rs) omit paths, repository names, prompts, note text,
responses and stderr. They retain commit IDs. Files are owner-only on Unix
and accumulate until removed. Keep them out of version control. The separate
[sandbox evaluation](../tests/evaluation.rs) saves note contents for inspection.
