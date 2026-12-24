# Writing documentation for DocXiom

Update documentation when a change affects what a reader needs to know
or do. Give each rule one home and link to it from other guides.

| Reader's question | Where to answer it |
| --- | --- |
| How do I get started? | [README](../README.md). Keep the experimental warning and a working example. |
| How can I reproduce a result? | [Sandbox](../sandbox/README.md). Use disposable repositories and label paid steps. |
| Why does a workflow behave this way? | The relevant guide under `docs/`. Link to the implementation and regression tests. |
| What does a Rust caller need to know? | Rustdoc beside the public item |
| What must a coding agent preserve? | [AGENTS.md](../AGENTS.md). Keep provider policies in [resources](../resources/). |

## Rustdoc

Use `//!` for module scope, `///` for public contracts and `//` for a
non-obvious implementation decision. Start with the observable result.
Document ordering, side effects, limits and meaningful absence where relevant.
See [State](../src/state.rs) for persistence contracts.

- **Errors** describes when a fallible call fails and what may already have changed.
- **Panics** lists conditions callers need to avoid. Handle invalid external input
  through [typed errors](error-handling.md).
- **Safety** states the caller's obligations for unsafe interfaces. Explain why
  each unsafe block satisfies them at the call site.
- **Examples** should compile and show a decision a caller needs to make.
  Omit empty sections and examples that only restate the signature.

## Verification

Check commands against [Clap](../src/cli/args.rs), [dispatch](../src/cli/commands.rs)
and the [manifest](../Cargo.toml). Run walkthroughs in fresh directories.
Verify that each relative link and heading anchor resolves.

```bash
cargo fmt --check
cargo test
cargo doc --no-deps
```

Open the changed pages from `target/doc/docxiom/index.html`. The test suite
runs rustdoc examples. Check fenced examples in standalone Markdown separately.
