# Rust Documentation Best Practices

A guide for DocXiom documentation, this guide is for AI agents and people . Its goal is to help people and AI agents who use or maintain the code understand its contracts, limitations, and design decisions without having to reconstruct them from the implementation.

## 1. Where documentation belongs

| Location | Content |
| --- | --- |
| `README.md` | Purpose, installation, configuration, usage examples, and common commands. |
| `//!` at the start of `lib.rs` or a module | What the crate or module provides and how its parts fit together. |
| `///` before public items | Contracts of types, functions, traits, constants, and variants where needed. |
| `//` within the implementation | Reasons behind non-obvious decisions, constraints, or external quirks. |
| `docs/` | Longer architecture notes, protocols, decisions, and procedures. |
| `AGENTS.md` | Short, actionable instructions for coding agents; link to this guide if adopted. |

## 2. Document the public API

- Start with a short sentence describing what the item does or what the type represents.
- Include what callers need to know: accepted inputs, result ordering, side effects, and state changes.
- Describe relevant edge cases, such as an empty repository or a missing path.
- Explain enum variants when their names alone are not enough to choose between them.
- Avoid promising internal details that may change without affecting callers.

```rust
use std::path::Path;

/// Returns changes in the specified repository's working tree.
///
/// Includes modified, staged, and untracked files. Does not modify the
/// repository or contact its remote.
///
/// # Errors
///
/// Returns an error if `path` is not a Git repository or Git cannot
/// inspect its status.
pub fn detect_changes(path: &Path) -> Result<Vec<Change>, Error> {
    // ...
    todo!()
}
```

This example illustrates the structure of the documentation; adapt its types and claims to the actual implementation. Do not copy statements that the code does not yet support.

## 3. Common rustdoc sections

- `# Examples`: add a short example when proper use is not obvious. When possible, make it compile as a doctest with `cargo test --doc`.
- `# Errors`: explain the relevant failure conditions of a function returning `Result`; avoid a generic list of every possible error in each dependency.
- `# Panics`: state when a panic may occur if callers need to know about it.
- `# Safety`: for a public `unsafe` interface, state the conditions callers must uphold. Within each `unsafe` block, explain in a comment why its safety requirements hold there.

Do not add empty sections merely to follow a template.

## 4. Implementation comments

Explain **why** something is done when the reason is not clear from the code. Examples include preventing a race between processes, maintaining Git compatibility, or working around a format limitation. If a function needs a line-by-line explanation, consider splitting it or improving its names and types.

```rust
// Inspect the index and working tree separately: a staged file can also
// have subsequent unstaged changes.
```

Avoid comments that simply restate the next instruction. Remove or update comments when behavior changes; an incorrect explanation is worse than none.

## 5. Project documentation

For DocXiom, keep a working configuration and usage example in `README.md`. Document the policies governing monitored repositories separately: which changes are provisional, when edits are proposed, and which actions require human intervention. Describe required external tools, such as Git or Codex, only when they are part of the actual workflow.

When a configuration option, public output, or proposal workflow changes, update the affected examples and documents in the same change. Clearly label documentation for features that are still planned.

## 6. Review before finishing

1. Check that the documentation's claims match the current code.
2. Run `cargo fmt --check` and `cargo test` when applicable.
3. If you added rustdoc examples, run `cargo test --doc` in a crate with a library target; `cargo test` also runs available doctests.
4. Generate the documentation with `cargo doc --no-deps` and review any new or changed pages.
5. Check that links and commands in `README.md` refer to existing paths and options.

Useful documentation coverage matters more than documenting every private function. Keep this guide aligned with the repository's actual conventions.
