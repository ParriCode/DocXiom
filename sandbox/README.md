# Try DocXiom with fictional repositories

The [generator](../scripts/sandbox.sh) creates two local Git repositories
and a private DocXiom configuration. The source is a fictional booking
service. Its Spanish notes include historical records and unrelated examples.

## Explore a scenario by hand

Run this block from the DocXiom checkout in Bash. Each run uses a fresh
directory. The scan requires Git and Rust and makes no agent request.

```bash
cargo build --locked
repo=$PWD
dx="$repo/target/debug/DocXiom"
demo=$(mktemp -d)/service-port
scripts/sandbox.sh service-port "$demo"
cd "$demo"
git -C source show --stat --oneline HEAD
"$dx" scan --pretty
"$dx" state show
```

Expect two changed files, four changed lines and seven related notes.
The service port changed from `8080` to `9090`. The [reference case](scenarios/service-port/case.toml)
expects corrections in **Configuración**, **Despliegue** and **Monitorización**.
[Glosario](docs/Glosario.md) mentions `port`. **Incidencias**, **Índice** and
**Autenticación** appear through [wikilinks](../docs/analysis.md#ranking-rules).
Progress should still be empty.

### Try an integration

Continue in the same shell. This step uses the [Codex adapter](../README.md#choose-what-the-agent-can-do)
and **spends tokens**. It uses the demo's settings, independent of your other projects.

```bash
"$dx" agent script "$repo/scripts/codex.sh"
"$dx" agent show
"$dx" integrate
git -C docs diff HEAD...integrate
"$dx" state show
```

Check the proposed port values and any **Needs review** entries. If you accept
the result, run `git -C docs merge integrate`. Run `"$dx" integrate` again.
With no new source changes, the agent should stay idle.

## Test without provider charges

If you ran the demo, return to the checkout with `cd "$repo"` first.

| Command | What it checks |
| --- | --- |
| `cargo test --test selection -- --nocapture` | Ranking and false positives across eight reference cases |
| `cargo test --test editing` | Valid and rejected JSON proposals from simulated agents |
| `cargo test --test integrate` | Branches, commits, link repairs, progress and recovery |
| `cargo test --test evaluation -- --nocapture` | Scoring and reporting with simulated usage |

To try a different change, replace `service-port` in the generator command
and use a fresh destination. Two [integration cases](../tests/integrate.rs)
are separate from the eight ranking baselines.

- [create-note](lifecycle/create-note/change.patch) adds a webhook with no matching note.
- [delete-note](lifecycle/delete-note/) removes a fax endpoint. Deleting its note also requires repairing incoming links.

## Evaluate a real agent

**This test sends fictional data to the provider and spends tokens.** Start
with one case. Omit `DOCXIOM_SCENARIO` to run all eight ranking cases.

```bash
DOCXIOM_SCENARIO=service-port cargo test --test evaluation -- --ignored --nocapture
```

The [evaluation harness](../tests/evaluation.rs) uses the bundled edit policy
and Codex adapter. It ignores your project's agent settings. Override the
adapter with an absolute `DOCXIOM_AGENT` path or request a model and effort
with `DOCXIOM_MODEL` and `DOCXIOM_EFFORT`.

Open `results.md` in the printed `target/evaluation/run-…` directory. For
accepted proposals, compare each case's `before/` and `after/` directories
and read `decisions.md`. A rejected proposal scores zero corrections.
An agent failure can stop the run early. See [metrics](../docs/metrics.md)
for fair comparisons.

## Maintain a reference case

Each directory under [scenarios](scenarios/) pairs a source patch with a
`case.toml`. Use [service-port](scenarios/service-port/) as a template.

1. Read the patch and original notes before looking at scan results. In
   `[relevant]`, list only notes whose guidance needs to change. Leave the
   table empty for changes with no reader impact. Preserve dated history.
2. Choose a short `before` string and its expected `after`. The [scorer](../tests/sandbox/agent.rs)
   requires every occurrence of `before` to disappear and at least one accepted
   wording to appear. Add `equivalent` variants only after reviewing them.
   Changes to other notes count as unexpected.
3. Run the selection test. Record observed misses, false positives and first
   relevant rank in `[baseline]`. Review regressions before changing it.
   Keep the human expectations independent of the ranking.

A correct string can still appear in a misleading sentence. Read the diff
before treating a score as evidence of writing quality.
