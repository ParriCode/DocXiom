# Sandbox

A fictional room-booking service used to measure which notes `scan` selects and
whether an agent corrects them.
Everything here is invented. The code is in English and the vault in Spanish,
so the cases include vocabulary that does not match literally.

| Path | Content |
| --- | --- |
| `source/` | Initial state of the service. Read as text, never compiled. |
| `docs/` | Obsidian-style vault with related notes and deliberate noise. |
| `scenarios/<name>/change.patch` | One source change, applied as the second commit. |
| `scenarios/<name>/case.toml` | Notes to correct, their expected values and the accepted selection. |

These are plain files because Git does not store the contents of a nested
repository. [sandbox.sh](../scripts/sandbox.sh) copies them and creates two real
repositories with fixed dates and identities, so commit IDs are reproducible.
`dot-gitignore` becomes `.gitignore` in the copy and has no effect here.

## Run the measurement

```bash
cargo test --test selection -- --nocapture
```

The table shows recall, precision, the position of the first relevant note and
the selection for every scenario. No agent, network or token is used.

## Create and delete notes

Run `scripts/sandbox.sh create-note` for a new webhook with no matching notes,
or `scripts/sandbox.sh delete-note` for a removed fax endpoint with incoming
links. Use a fresh destination for each run. These two scenarios live in
`lifecycle/` separately from the eight ranking baselines. Run
`cargo test --test integrate` to check creation, link repair, mandatory review
of deletions and publication with simulated agents.

## Measure edits

```bash
cargo test --test editing
```

The tests use disposable repositories, simulated agents and fictional token
counts. `workflow::propose_edits` validates proposals in memory and leaves
the notes repository unchanged.

An edit counts as

- **corrected** when a relevant note loses the `before` text and contains `after`.
- **missed** when a relevant note does not.
- **unexpected** when any other note is changed, created or deleted.

Recall and precision over these counts describe the edits. They check values,
not writing quality or other changes inside a corrected note, so read the diff
as well.

## Evaluate a real agent

This sends the fictional notes to the configured provider and **spends tokens**.
Start with one scenario, then run all eight.

```bash
DOCXIOM_SCENARIO=service-port cargo test --test evaluation -- --ignored --nocapture
cargo test --test evaluation -- --ignored --nocapture
```

It uses `scripts/codex.sh` and the bundled edit policy, not the agent settings in your
own `.docxiom/config.toml`. These variables change it:

| Variable | Value |
| --- | --- |
| `DOCXIOM_SCENARIO` | Run only this scenario |
| `DOCXIOM_MODEL`, `DOCXIOM_EFFORT` | Model and reasoning effort, for example `gpt-6.1-terra` and `low` |
| `DOCXIOM_AGENT` | Absolute path of another adapter |

Each run creates a directory in `target/evaluation/` with

- `results.md`, the requested model and effort, and a table with recall, precision, tokens and time per scenario.
- `<scenario>/before` and `<scenario>/after`, to compare with `diff -ru`.
- `<scenario>/decisions.md`, with the agent's reason for every note.

A rejected proposal corrects nothing and shows its error code. An agent failure
skips the remaining scenarios. Model output varies, so repeat the evaluation
before drawing conclusions.

The free test prints the same report with a simulated agent:
`cargo test --test evaluation -- --nocapture`.

### Results on 2026-12-24

One run per model over the eight scenarios, with Codex CLI 0.179.0. Neither run set
the effort. The first did not select a model either, so Codex applied a default that
was not recorded.

| Model | Corrected | Unexpected | Input | Uncached input | Output | Seconds |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Codex default | 13/17 | 0 | 464917 | 46528 | 6172 | 198 |
| `gpt-6.1-terra` | 13/17 | 0 | 567724 | 48297 | 7681 | 195 |

- **Quality.** Both runs left the same four notes incomplete or unchanged, because the
  change did not prove the new value: `Despliegue.md` and `Monitorización.md` in
  `service-port`, `Integración con el calendario.md` and `Monitorización.md` in
  `endpoint-rename`. Counts include correct edits worded differently from the case,
  now accepted through `equivalent`.
- **Cost.** About $0.79 and $0.11, if the default was GPT-6.3 Astra. This uses prices
  per million tokens noted that day for new input, cached input and output: $8, $0.40
  and $40 for Astra, and $1, $0.05 and $5 for Terra.
- **Limits.** One run cannot separate a model difference from chance. There is no
  comparison yet with an agent that reads the vault directly.

## Explore a scenario by hand

```bash
scripts/sandbox.sh service-port
cd target/sandbox/service-port
cargo run --manifest-path ../../../Cargo.toml -- scan --pretty
```

The script accepts another destination as its second argument and refuses to
reuse an existing directory. Remove the directory yourself to start again.

## Read and maintain a case

`[relevant]` lists every note whose text becomes wrong or incomplete after the
change. For each one, `before` is a short outdated text that exists in the note and
`after` is the correct one. List other correct wordings in `equivalent`, only after
reading the edit. Leave the table empty when readers need no update. Decide it by reading the notes, never from the scan output. Dated
meeting minutes are history and stay out. Every other selected note counts as
a false positive, even when it offers useful context.

`[baseline]` records what the current ranking does, including known misses.
The test fails on any difference. Fix a regression. After reviewing an
improvement, update `missed`, `false_positives` and `first_relevant` in the same
change. Never edit `relevant` to make a result pass.

To add a scenario, generate any existing one and run these commands in its
`source/` directory. Discard the generated change, make yours and save the patch:

```bash
git reset --hard HEAD~1
# Edit the files here.
git add --all
git diff --cached -M > /path/to/DocXiom/sandbox/scenarios/<name>/change.patch
```

Then write `case.toml` before running the measurement. Editing `docs/` can affect every
scenario, so review the complete table.

## Results on 2026-12-23

| Scenario | Recall | Precision | Missed notes |
| --- | ---: | ---: | --- |
| `cancellation-notice` | 100% | 33% | |
| `endpoint-rename` | 100% | 25% | |
| `ignore-pattern` | - | 0% | |
| `internal-refactor` | - | 0% | |
| `module-rename` | 100% | 17% | |
| `request-timeout` | 100% | 29% | |
| `service-port` | 100% | 43% | |
| `token-lifetime` | 100% | 50% | |
| **Total** | **100%** | **25%** | |

Totals add the counts of all scenarios. The sample is small and invented, so
use it to compare rankings, not to predict results on a real vault.

| Ranking | Recall | Precision |
| --- | ---: | ---: |
| Every changed word weighs the same | 76% | 22% |
| Removed and added values are crossed | 94% | 25% |
| Terms have no minimum length | 100% | 25% |

Crossing values finds notes that repeat an old port or deadline, even in another
language. The cost is noise from common numbers: `request-timeout` fell from 50%
to 29% precision because unrelated notes also mention `30`.

Observed causes to address in the ranking:

- Single digits find the FAQ's `8 horas` in `token-lifetime` but also match unrelated numbers.
- English identifiers do not match Spanish prose unless they share a value.
- Common words score the same as specific ones and select unrelated notes.
- Changes without reader impact still select notes.

## Not covered yet

- Quality of `scan --agent` reviews, and repeated runs of the edit evaluation.
- Token savings compared with an agent that reads the vault directly.
- Several sources, large vaults and execution time.
