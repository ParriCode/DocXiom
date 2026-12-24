# How DocXiom ranks notes

A match points you to a passage worth checking. For example, a port change
can affect a health check, while the same number in meeting minutes may be
historically correct. Try the [port scenario](../sandbox/README.md#explore-a-scenario-by-hand)
to follow the scoring below.

## Ranking rules

In the [sample note](../sandbox/docs/Configuración.md), the first match
for `config/app.toml` is on line 8. The scan reports
`config/app.toml@8 8080@12 app.toml@8 port@12`. These four distinct matches
give **21 points**.

| Evidence | Points | Example |
| --- | ---: | --- |
| Changed path | 8 | `config/app.toml` |
| File name, even inside a matched path | 5 | `app.toml` |
| Removed value absent from additions | 5 | `8080` |
| Other changed term, excluding numbers | 3 | `port` |
| Directly matched neighbor | 1 each, up to 2 | `Índice.md` links to two matches |

[Search](../src/analysis/search.rs) ignores case and counts each key once
across the title, YAML and body. When a replaced value occurs in no note,
notes mentioning its source file name gain five points once per file name.
[Wikilinks](../src/analysis/links.rs) expand one hop in either direction.
Ambiguous titles and number-only matches do not trigger expansion.

[Report generation](../src/analysis/synthesis.rs) breaks ties by path.
Each note shows up to six `term@line` references and two link origins.
Line zero denotes the title. Removed lines refer to the base commit and
added lines to the tip.

## What the report leaves out

Per source, `scan` and `scan --agent` keep the top 12 notes and the first
40 changed lines, each at most 160 characters. Check `omitted_documents`
and `omitted_lines` in `scan --toon`. Integration requests every matched
note and changed line, subject to the [edit input limit](architecture.md#documentation-edits).

## Sequence

[analysis.rs](../src/analysis.rs) coordinates three phases. Only loading
reads repositories or saved progress. A failed load stops the whole scan.

```mermaid
flowchart LR
    L[Load pinned snapshots] --> R[Extract terms]
    R --> S[Match files and terms]
    S --> K[Expand wikilinks]
    K --> Y[Score and format the report]
```

| Phase | Implementation | Result |
| --- | --- | --- |
| Load | [load.rs](../src/analysis/load.rs), [patch.rs](../src/analysis/patch.rs) | Committed Markdown, VaultDB graph and numbered changes from the [selected revisions](architecture.md#saved-progress) |
| Analyze | [references.rs](../src/analysis/references.rs), [search.rs](../src/analysis/search.rs), [links.rs](../src/analysis/links.rs) | In-memory matches and neighbors. Moved lines cancel before term extraction. |
| Synthesize | [synthesis.rs](../src/analysis/synthesis.rs) | Ordered source reports, display limits and omission counts |

Keep analysis in memory and infallible. Put new steps in separate modules
and call them from [analysis.rs](../src/analysis.rs). Run the
[selection tests](../tests/selection.rs) before and after ranking changes.
