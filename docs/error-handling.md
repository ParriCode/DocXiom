# Error handling in DocXiom

## Required CLI diagnostic

Every new or changed CLI failure must answer three questions in this order.
[ErrXiom](https://github.com/ParriCode/ErrXiom) renders the diagnostic.
Use the global `-v` or `--verbose` flag before or after a command for details.

| Section | Question | Required content |
| --- | --- | --- |
| **ERROR** | What failed? | Name the action the user requested. Include a safe identifier when it helps locate the problem. |
| **Reason** | Why did it fail? | Explain the cause in plain language. For invalid input, identify the argument and the requirement it violates. |
| **Solution** | How can I fix it? | Give a specific, safe next step. Include a valid command when useful. |
| **Technical details** | What happened internally? | Only in verbose mode, append verified details such as component, function, operation, error kind and status. |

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

- Distinguish invalid input and configuration from environment, dependency,
  operational and internal failures. If the cause is uncertain, say what is
  known and suggest a safe check. Avoid assigning blame.
- If an operation partially succeeded, explain what changed or remains
  uncertain before suggesting a retry. Include failed cleanup in the same report.
- Protect private data in both modes. Omit credentials, private paths, raw
  stderr, debug dumps and full cause chains (`{error:#}`). TOML and VaultDB
  sources may quote secrets. Bound and escape any external text you display.

## Error handling states

This diagram shows the workflow for a failed operation. A successful
recovery resumes the command. Only unresolved failures reach the CLI reporter.

```mermaid
stateDiagram-v2
    [*] --> PreserveCause
    PreserveCause --> Recover: Known condition with a safe recovery
    Recover --> ResumeCommand: Recovered
    ResumeCommand --> [*]
    Recover --> CheckState: Recovery failed
    PreserveCause --> CheckState: No safe recovery
    CheckState --> PreserveBoth: Cleanup or verification also failed
    PreserveBoth --> Error
    CheckState --> Error: No secondary failure
    Error: ERROR — Name the failed action
    Error --> Reason
    Reason: Reason — Explain the cause and any partial changes
    Reason --> Solution
    Solution: Solution — Give a safe next step
    Solution --> Report: Normal mode
    Solution --> TechnicalDetails: Verbose mode
    TechnicalDetails --> Report: Append verified and sanitized details
    Report: Emit one diagnostic to stderr
    Report --> [*]: Exit 1 or 2 for an unknown command
```

The application-level flow is:

```mermaid
flowchart TD
    A[Operation] --> B{Failed?}
    B -->|No| C[Result]
    B -->|Yes| D[Domain error]
    D --> E{Needs additional context?}
    E -->|Yes| F[Preserve facts and cause]
    E -->|No| G[DocXiomError]
    F --> G
    G -->|diagnose| H[Diagnosis]
    H --> I[Command sets action with context]
    O[Output failure] -->|context_by| H
    R[Known CLI failure] -->|context_as| H
    P[Invalid arguments] --> J[diagnose_by selects usage advice]
    I --> K{Verbose?}
    J --> K
    K -->|Yes| L[Include technical details]
    K -->|No| M[Normal diagnosis]
    L --> N[Emit once to stderr]
    M --> N
```

## Error boundaries

1. In the domain's file under [src/error/](../src/error/mod.rs), derive `thiserror::Error` and
   `errxiom::Diagnose` on domain enums. Give each new failure a stable
   `#[category]` and `#[code]`. Never reuse a published code. Keep the
   technical description in `#[error]` and the original cause in `#[source]`.
2. Define `#[reason]`, `#[solution]` and safe `#[details]` on the variant.
   Only interpolate reviewed values. Hidden details still exist in memory.
3. Propagate with `?`. Use `map_err` when the operation changes the advice.
   `Operation::Directory` and `Operation::Git` distinguish two kinds of
   missing input. Unclassified I/O falls back to `CLI-004`.
4. Use `#[from]` and `#[diagnose(transparent)]` on `DocXiomError` to preserve
   domain guidance through library calls. Complete rollback and cleanup first.
5. [Commands](../src/cli/commands.rs) return `errxiom::Result<T>`. Apply
   `.diagnose()?` to a typed library result and `.context(action)` to the
   resulting diagnosis. Use `.context_as(CliError::CLI_006, action)` for a
   known completion encoding error, or `.diagnose_as(...)` when the caller
   provides the action.
6. Select guidance dynamically with `.context_by(CliError::output, action)`
   for stdout failures or `.diagnose_by(invalid_arguments)` for Clap.
   [main](../src/main.rs) emits one report and chooses the exit code.

### Context and derive limits

ErrXiom generates catalog aliases for unit variants such as
`CliError::CLI_001`. Transparent variants can override individual messages on
one forwarded field. Use `ErrorContext` when advice depends on several facts,
such as the operation and OS error kind. A code lookup borrows a static
`ErrorCode`. Use `detail_text()` to borrow a report's technical details.

**Keep the captured source private.** The result adapter stores the type and
`Display` text of the original error. The text may contain paths or user input.
Apply `.verbose(verbose).source_visible(false)` in that order. Only reviewed
details may reach stderr. Never log the report with `Debug`. For a diagnosis
without a source snapshot, call `error.diagnose()` on the borrowed error.

A technical stage label from `with_context` stays private. A scan scope can
add a validated source name. `with_secondary` keeps the primary code and
adds recovery advice. Use `cleanup()` to inspect the secondary error.

| Category | Examples |
| --- | --- |
| IO | `IO-001` directory lookup, `IO-002` Git launch, `IO-003` settings read, `IO-011` state read |
| CFG | `CFG-001` invalid TOML, `CFG-005` duplicate repository |
| STATE | `STATE-001` invalid TOML, `STATE-004` saved commit outside the branch history |
| GIT | `GIT-001` Git ran and reported failure. Match `GitDetail` for recovery. |
| DOC | `DOC-001` invalid YAML frontmatter |
| SCAN | `SCAN-002` missing knowledge base |
| AGENT | `AGENT-002` timeout |
| EDIT | `EDIT-002` missing decision, `EDIT-006` broken link. Any failure discards the proposal |
| CLI | `CLI-001` invalid arguments, `CLI-002` output failure |

### Example

The same timeout can explain a failed review under different
commands. The timeout variant already supplies the duration and technical
details. The caller supplies the action and controls detail visibility.

```rust
use docxiom::error::AgentError;
use errxiom::Diagnose;

let report = AgentError::Timeout(30).diagnose()
    .failure("Could not review the scan");
assert_eq!(report.code.to_string(), "AGENT-002");
assert!(!report.to_string().contains("agent::execute"));
assert!(report.verbose(true).to_string().contains("agent::execute"));
```

See the [architecture](architecture.md#error-boundaries) and
[ErrXiom guide](https://github.com/ParriCode/ErrXiom/blob/main/docs/guide.md).

## Choose a contract

- Use `Option<T>` for ordinary absence and `docxiom::Result<Option<T>>` when
  lookup can fail. An empty repository has no HEAD commit. An unreadable one
  must stop the scan. Never hide a failed lookup with `.ok()` or a default.
- Use named outcomes for successful checks that require different actions.
  A merge conflict still blocks publication.
- Return `Err` for invalid input, inaccessible files, Git failures and broken
  pipes. Reserve panics for broken internal invariants. Prefer pattern matching
  to unchecked indexing. Avoid `unwrap` outside test setup and explain the
  invariant behind any production `expect`. See [Luis Llamas on panic and Result](https://www.luisllamas.es/rust-panic-vs-result/).

## Preserve causes in the library

`docxiom::Result<T>` carries `DocXiomError`. Use `?` for automatic conversions
and `map_err` to attach a safe label or retain a specific parser failure.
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

## Add command context once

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

[Command dispatch](../src/cli/commands.rs) sets each action at the call site.
[Clap diagnostics](../src/cli/args.rs) handle failures before dispatch.
The former codes `CLI-003` (generic fallback) and `CLI-005` (settings lock)
are retired and remain reserved.

Send results through `write_result` after serialization. A failed write may
leave partial stdout. Send diagnostics to stderr with `tracing`. Use `error!`
for failure, `warn!` for safe continuation and `debug!` for troubleshooting.
Exit with 0 for success, 1 for operation failure or 2 for an unknown command.

## Protect state and test recovery

Validate before mutation. Write and sync a sibling temporary file before
replacement. Document durability limits. Restore memory on failure and use
`with_secondary` if cleanup or verification also fails. Inspect uncertain writes
before retrying. Bound retries to transient failures on safe operations.

Check subprocess status separately from launch. Distinguish expected negative
answers, signals, malformed output and unexpected exits even with empty stderr.
Follow the [Git recovery guide](git-integration.md#failure-handling-before-integration).

Document failures and side effects in [rustdoc](documentation-guidelines.md).
Test each recovery alongside a failure that must propagate. Check variants,
sources, remaining files, memory, exit codes, stdout and a single safe diagnostic.
Use [the CLI regression tests](../tests/diagnosis.rs) to check section order. Verify that verbose mode adds only safe
technical details and that normal mode is actionable without them.
Use disposable fixtures and stable message fragments. Run `cargo fmt --check`
and `cargo test`. Verify these Markdown examples separately.
