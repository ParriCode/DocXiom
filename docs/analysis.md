# Analysis

The analysis finds Markdown notes that a code change may have left outdated.
It is deterministic and runs without an agent. A match is a reason to review a
note, not proof that it is wrong.

[analysis.rs](../src/analysis.rs) contains the main sequence. Each step lives in
its own module under [src/analysis/](../src/analysis).

## Sequence

```mermaid
sequenceDiagram
    participant C as Caller
    participant M as analysis.rs
    participant L as load.rs
    participant X as Git, VaultDB, state.toml
    participant R as references.rs
    participant S as search.rs
    participant K as links.rs
    participant Y as synthesis.rs

    C->>M: report(config, since)

    rect rgba(80, 140, 220, 0.12)
    Note over M,X: 1. Load
    M->>L: inputs(config, since)
    L->>X: Read progress, notes, link graph and patches
    X-->>L: Pinned commits and contents
    Note right of L: patch.rs numbers the changed lines
    L-->>M: Inputs (KnowledgeBase, SourceChanges)
    end

    rect rgba(90, 180, 120, 0.12)
    Note over M,K: 2. Analyze, in memory
    loop Each source
        M->>R: extract_references(changes)
        R-->>M: Search terms
        M->>S: find_related_documents(knowledge, files, terms)
        S-->>M: Findings with direct matches
        M->>K: analyze_links(knowledge, findings)
        K-->>M: Findings with neighbors
    end
    end

    rect rgba(220, 160, 70, 0.12)
    Note over M,Y: 3. Synthesize
    M->>Y: scan_report(knowledge, sources, findings)
    Y-->>M: ScanReport
    end

    M-->>C: ScanReport
```

`scan` encodes the same report as TOON. The caller is the CLI or
[workflow::review](../src/workflow/review.rs), which sends the finished report to
the agent. The analysis never launches it.

## What each step does

| Phase | Module | Why it is called | What it returns |
| --- | --- | --- | --- |
| Load | [load.rs](../src/analysis/load.rs) | Read everything once from pinned commits, so all steps see the same snapshot | `Inputs` |
| Load | [patch.rs](../src/analysis/patch.rs) | Turn Git output into lines with a file and number | `Vec<Change>` |
| Analyze | [references.rs](../src/analysis/references.rs) | Decide which words describe the change | Terms, marking replaced values |
| Analyze | [search.rs](../src/analysis/search.rs) | Find notes that mention those words or files | `Findings` |
| Analyze | [links.rs](../src/analysis/links.rs) | Reach related notes that do not name the change | `Findings` with neighbors |
| Synthesize | [synthesis.rs](../src/analysis/synthesis.rs) | Score, order and shorten the evidence | `ScanReport` |

[model.rs](../src/analysis/model.rs) defines the data passed between phases.
It contains no logic.

## Rules between phases

- **Load** is the only phase that reads Git, notes or saved progress. All sources
  load before analysis starts. Any failure stops the scan without a partial report.
- **Analyze** uses the complete changes in memory. It cannot fail and does not
  shorten anything.
- **Synthesize** receives finished evidence. It applies the display limits and
  counts what it leaves out. Edits request `Detail::Complete`, which keeps every
  line. Only TOON encoding can fail.

To add a step, create a module, call it from `analyze` in `analysis.rs` and
update the diagram and table above. Run the [selection tests](../tests/selection.rs)
before and after any ranking change.

## Loading rules

The CLI reads existing configuration without creating it. Git supplies the
vault HEAD's regular Markdown blobs. VaultDB parses their frontmatter and
builds the wikilink graph. Each source uses a pinned base and tip.
`base_origin` records whether the base came from `since`, `last_processed`
or `first_parent`. Zero-context patches provide added and removed lines.
File indexes start at 1 in `files`. Removed line numbers refer to the base, added
numbers to the tip.

## Ranking rules

Removed and added lines are crossed before searching. Lines that only moved cancel
out. A term removed and not added back is a **replaced value**, such as an old port.
An outdated note may still contain it.

Matches in the title, YAML and body ignore case. Each distinct key counts once.

| Match | Points |
| --- | ---: |
| Path of a changed file | 8 |
| Name of a changed file | 5 |
| Replaced value, including numbers | 5 |
| Any other changed term, except numbers | 3 |
| Each linked note that matches directly | 1, up to 2 |

- If no note contains a replaced value, notes that cite its original file gain 5
  points, once per file.
- Links expand one hop in either direction. Ambiguous titles and notes matched
  only by numbers are not expanded.
- Ties follow path order.

The TOON report keeps the first 40 changed lines (160 characters each) and
12 highest-ranked notes per source. Omission counts describe discarded rows.
Edits receive every note and line instead, because progress advances past them.
Each note shows up to six `term@line` references (0 means title) and two link
origins. Scores prioritize review and do not measure correctness.

[Selection tests](../tests/selection.rs) compare the ranked notes with human
expectations for eight changes. The [sandbox guide](../sandbox/README.md) lists
current recall, precision and known ranking gaps.

Open the [interactive analysis demo](analysis-demo.html) in a browser to inspect
the in-memory records, term sets, link maps and evidence from a fixed example.
