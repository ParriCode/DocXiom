# Error handling in DocXiom

## Required CLI diagnostic

Every failure should tell the reader what failed, what changed and how to
recover. [CLI regression tests](../tests/diagnosis.rs) check this order.

| Section | Include |
| --- | --- |
| ERROR | Stable code and the action the user requested |
| Reason | Plain-language cause supported by the evidence, including partial or uncertain changes |
| Solution | A concrete next step that is safe in the current state |
| Technical details | Only with `-v` or `--verbose`. Verified facts such as operation, error kind and status |

For example, when `add` cannot find the supplied directory, show this by default.

```text
ERROR [IO-001] Could not add repository

  Reason
    The specified directory does not exist.

  Solution
    Check the directory name. For a relative path, check which directory you ran DocXiom from.
```

With `-v` or `--verbose`, keep the same message and append only known facts.
In this example, path resolution failed before Git started.

```text
  Technical details
    Filesystem · std::fs::canonicalize · NotFound · OS code 2
```

Choose the reason from the failed operation **and** the typed cause.
`NotFound` while launching Git means the executable could not be located.
In that case, suggest checking the installation and `PATH`. Asking the user
to change the repository path would send them in the wrong direction.

A failed retry can duplicate work. For example, `INT-007` means the branch
already advanced. Tell the reader to inspect the branch and repair progress
storage before retrying. See [integration recovery](git-integration.md#recovery).

## Error boundaries

### Preserve the cause in the library

Use `Option<T>` for ordinary absence and `docxiom::Result<Option<T>>` when
the lookup can fail. An empty repository has no HEAD commit. An unreadable
repository stops the scan. Use `?` for propagation and `map_err` to attach
operation-specific guidance while retaining the cause.

1. In the [domain enum](../src/error/), derive `thiserror::Error` and
   `errxiom::Diagnose`. Assign a stable category and code. Keep retired
   codes reserved, including `CLI-003` and `CLI-005`.
2. Put technical text in `#[error]` and the cause in `#[source]`. Define
   `#[reason]`, `#[solution]` and safe `#[details]` on the variant.
   Use [ErrorContext](../src/error/context.rs) when recovery depends on
   both the operation and the OS error. Read its computed `diagnose()`.
3. Add a single-field `#[from]` variant to [DocXiomError](../src/error/mod.rs).
   Keep `#[diagnose(transparent)]` so ErrXiom forwards the domain diagnosis.

This example keeps the UTF-8 offset without copying note contents into the error.

```rust
use docxiom::error::DocumentError;

fn note_text(path: &std::path::Path, bytes: Vec<u8>) -> docxiom::Result<String> {
    Ok(String::from_utf8(bytes).map_err(|e| DocumentError::Encoding {
        path: path.to_owned(),
        note: String::new(), // Omit the public label for an untrusted path.
        source: e.utf8_error(),
    })?)
}
```

Match `primary()` through context and cleanup wrappers. Use `kind()` for broad
I/O categories. Keep the outer error for reporting both failures.

```rust
use docxiom::{DocXiomError, error::AgentError};

fn timeout_seconds(error: &DocXiomError) -> Option<u64> {
    match error.primary() {
        DocXiomError::Agent(AgentError::Timeout(seconds)) => Some(*seconds),
        _ => None,
    }
}
```

Recover only from a recognized condition. [Configuration initialization](../src/config.rs)
may create a missing file and reread it on `AlreadyExists`. Propagate permission
and decoding failures. Scans always require existing configuration.

### Add command context once

[Commands](../src/cli/commands.rs) return `errxiom::Result<T>`. Apply
`.diagnose()` to library results and set the action beside the operation.
Use `.context_as()` for a known failure and `.context_by()` for dynamic
advice, such as a failed write after partial stdout. [Clap errors](../src/cli/args.rs)
use `.diagnose_by()` before dispatch.

```rust
use docxiom::{analysis, config::DocxiomConfig};
use errxiom::ResultExt;

fn scan_existing(path: &std::path::Path) -> docxiom::Result<String> {
    let config = DocxiomConfig::read_existing(path)?;
    analysis::scan(&config, None)
}

fn command(path: &std::path::Path) -> errxiom::Result<()> {
    let report = scan_existing(path).diagnose()?;
    docxiom::cli::write_result(format_args!("{report}"))
}

fn run(path: &std::path::Path, verbose: bool) {
    if let Err(report) = command(path).context("Could not complete the scan") {
        docxiom::cli::console::emit(report, verbose);
    }
}
```

### Protect private input

[main.rs](../src/main.rs) delegates rendering once to [console::emit](../src/cli/console.rs).
Keep `.verbose(verbose).source_visible(false)` in that order. Verbose mode
can otherwise reveal the captured error text. Use `.error_label_visible(false)`
because tracing supplies the level. Never log debug dumps, raw stderr,
credentials, private paths or cause chains. Parser errors can quote input.

Use `write_result` for stdout and tracing for stderr. Exit codes are 0 for
success, 1 for operation failures and 2 for unknown commands.

## Protect state and test recovery

- Validate before mutation. [Storage](../src/storage.rs) writes and syncs
  a sibling temporary file before replacement. Restore in-memory state if
  saving fails. Use `with_secondary` to retain cleanup failures.
- Distinguish launch errors, signals, malformed output and unsuccessful
  statuses, even with empty stderr. Recover only from documented outcomes.
  Follow the [Git recovery rules](git-integration.md#failure-handling-before-integration).
- Pair each recovery test with a failure that must propagate. Check typed
  causes, remaining files, memory, exit code, stdout and a single actionable
  stderr diagnostic. Verify privacy and section order in normal mode and
  with the verbose flag on either side of the command.

Run the [documentation checks](documentation-guidelines.md#verification)
and compile the examples in this guide separately.
