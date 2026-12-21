# Error handling in DocXiom

Preserve enough information for callers to decide how to recover without parsing messages.
Tell users what failed, what changed and what they can safely do next.

## Choose the return type

| Situation | Return type |
| --- | --- |
| Absence is normal | `Option<T>` |
| A lookup can fail or find nothing | `Result<Option<T>, E>` |
| Success has several outcomes, such as a merge conflict | `Result<Outcome, E>` with named variants |
| The caller can recover using `ErrorKind` | `io::Result<T>` |
| Recovery depends on domain-specific facts | `Result<T, DomainError>` with relevant data |

Return `Err` for invalid input, inaccessible files, Git failures and broken pipes, even
when the command must stop. Never use `.ok()` or `unwrap_or_default()` to turn a failed
scan into an empty result. Check successful outcomes too. A conflict blocks publication.

Reserve `panic!` for broken internal invariants. Prefer types and pattern matching
over unchecked indexing, such as matching `[path]` for `add`. Both `unwrap()` and
`expect()` panic on `Err` or `None`. In production, use `expect` only when its message
explains why success is guaranteed. Failing fast is reasonable during test setup.

See Luis Llamas, [Panic y Result en Rust: gestionar errores con criterio](https://www.luisllamas.es/rust-panic-vs-result/).

## Propagate or recover

**Propagate with `?`.** A missing configuration stops [scan](../src/scan.rs)
before analysis starts. Use `From` for conversions that need no extra context.

```rust
use docxiom::{analysis, config::DocxiomConfig};

fn scan_existing(path: &std::path::Path) -> std::io::Result<String> {
    let config = DocxiomConfig::read_existing(path)?;
    analysis::scan(&config, None)
}
```

**Recover with `match`.** Attempt the read directly. For an optional file,
accept `NotFound` only if a missing parent directory is also acceptable.

```rust
use std::{fs, io, path::Path};

fn read_override(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
```

[Configuration initialization](../src/config.rs) can create a file on `NotFound`
and read it again on `AlreadyExists`. Propagate permission and TOML errors.

**Add context once with `map_err`.** Inside the library, use
[failure.rs](../src/failure.rs) to preserve the I/O kind and original cause.

```rust
fn read_note(path: &std::path::Path) -> std::io::Result<String> {
    std::fs::read_to_string(path)
        .map_err(|e| crate::failure::with_context(e, "could not read note"))
}
```

## Report once at the CLI boundary

Libraries return errors. [The CLI](../src/main.rs) decides whether to recover, stop or
request review. Keep process termination in the entry point.

```rust
use std::process::ExitCode;

fn report_failure(error: &std::io::Error) -> ExitCode {
    tracing::error!("{error}");
    ExitCode::FAILURE
}
```

- Write results to stdout. Validate and serialize TOON before writing. Propagate write
  errors because the consumer may have received partial output.
- Send diagnostics to stderr with `tracing`. Use `error!` for failure, `warn!` when safe
  to continue and `debug!` for optional troubleshooting. Exit with 0 for success,
  1 for operation failure or 2 for an unknown top-level command.
- Include the operation, a safe identifier and the cause once. Give advice supported
  by the cause. For example, “Could not read Guide.md. Permission denied. Check read access.”
- Bound external messages, escape control characters and omit credentials, private paths,
  document contents, full commands and raw debug dumps.

## Protect state and check Git results

Validate before mutation. Write replacements to a temporary file on the same filesystem
and publish only after successful writes. Document durability limits. If rollback or
cleanup fails, report both failures and the remaining state. Expose cleanup outcomes
in the error type when they affect recovery. Verify uncertain writes before retrying.
Limit retries to safe operations with transient failures and cap the attempt count.

`Command::output()?` collects process output. Check each command’s exit status separately.
Distinguish expected negative answers, unexpected exits, signals and malformed output.
Keep the operation, status and safe diagnostic detail even with empty stderr.
Follow the [Git recovery guide](git-integration.md#failure-handling-before-integration).

## Review and test

Document public errors, side effects and retry constraints in [rustdoc](documentation-guidelines.md).
Pair each recovery test with a nearby failure that must propagate. Use disposable fixtures.

| Layer | Verify |
| --- | --- |
| Library | Error kind or variant and underlying cause, including missing versus invalid UTF-8 input |
| Persistence | Memory, disk and temporary files after write and cleanup failures |
| CLI | Exit code, stdout, one useful diagnostic on stderr and no sensitive values |
| External tools | Negative answers, unexpected statuses, empty stderr and invalid output |

Assert behavior and stable message fragments independently of OS wording, locale or ANSI colors.
Run `cargo fmt --check` and `cargo test`. Verify standalone Markdown examples separately.
