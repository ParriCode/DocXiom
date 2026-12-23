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

## Measure edits

```bash
cargo test --test editing
```

Each test generates new repositories and lets a simulated agent edit temporary
copies of the selected notes through `workflow::propose_edits`. The vault itself
never changes. The tests check a correct agent, one that does nothing, one that
touches everything and several that damage files or omit decisions. No model or token is used, and the reported usage is invented.

An edit counts as

- **corrected** when a relevant note loses the `before` text and contains `after`.
- **missed** when a relevant note does not.
- **unexpected** when any other note is changed, created or deleted.

Recall and precision over these counts describe the edits. They check values,
not writing quality or other changes inside a corrected note, so read the diff
as well. Running a real agent against these cases is still pending.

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
`after` is the correct one. Leave the table empty when readers need no update. Decide it by reading the notes, never from the scan output. Dated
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

- Agent review quality. It needs structured findings and repeated paid runs.
- Several sources, large vaults and execution time.
- `integrate` states such as diverged, conflicting or already integrated
  branches. Add them to the generator when that workflow exists.
