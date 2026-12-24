# Git integration and loop prevention

How `integrate` uses the knowledge repository, why it stops and how to recover.

## Two worktrees, one history

Users commit on any branch in their own worktree. DocXiom reads committed
snapshots and leaves local edits untouched. The agent returns [JSON proposals](architecture.md#documentation-edits).
DocXiom checks them in memory and commits accepted edits in its own worktree.

- The user's current branch provides the notes.
- `docs-update` holds DocXiom commits. It is checked out in `.docxiom/worktree`.
- `integrate` holds checked results that users can merge into their branches.

The first `integrate` creates both branches and the worktree. Keep `integrate`
closed in every working tree, because DocXiom has to move it.

## Integration flow

[workflow::integrate](../src/workflow/integrate.rs) runs these steps.

```mermaid
flowchart TD
    A[integrate] --> B{Settings and source branches valid?}
    B -->|No| X[Stop]
    B -->|Yes| L[Take the lock]
    L --> D[Create missing branches and worktree]
    D --> H{Worktree clean?}
    H -->|No| X
    H -->|Yes| J[Merge integrate and the user's commit]
    J -->|Conflict| X
    J --> Q{Source files changed?}
    Q -->|No| R
    Q -->|Yes| K[Request and validate JSON edits]
    K -->|Rejected| X
    K --> R{Source history still valid?}
    R -->|Rewritten| X
    R -->|Yes| N[Commit edits in docs-update if needed]
    N --> T[Fast-forward integrate]
    T -->|Branch moved| X
    T --> V[Advance saved progress]
```

A source may receive new commits meanwhile. They wait for the next run, because
progress advances only to the analyzed commit.

| Code | Situation | Recovery |
| --- | --- | --- |
| `INT-001` | Uncommitted edits in the DocXiom worktree | Inspect `.docxiom/worktree`, then commit or discard them |
| `INT-002` | User notes conflict with pending proposals | Merge `integrate` into the user branch and resolve the conflict |
| `INT-003` | A source is not on a branch | Switch it to a branch |
| `INT-004` | `integrate` is checked out | Switch that working tree to another branch |
| `INT-005` | `integrate` moved during the run | Run again. The edits remain in `docs-update` |
| `INT-006` | The worktree belongs to another knowledge base | Remove it with `git worktree remove` from its repository |
| `INT-007` | Notes published but progress not saved | Check the state file and run again |
| `INT-008` | Another integration is running | Wait for it to finish |

If `.docxiom/worktree` was deleted by hand, run `git worktree prune` in the
knowledge repository before trying again. The branches keep the work.

## Failure handling before integration

### Validate the complete configuration first

The [loader](../src/config.rs) checks every `[[repositories]]` entry before it
separates the knowledge repository. Otherwise a second marked entry could disappear
on the next save. It rejects repeated paths, blank names, empty paths and more than
one `knowledge_base = true`, without changing the file. To recover from two marked
entries, keep both and leave the marker only on the intended one.

Paths are compared as written, so symlinks and relative aliases can still refer to
the same checkout.

### Inspect the remaining state before retrying

| Failure | Expected behavior and recovery |
| --- | --- |
| Configuration replacement fails | `add` and `set` restore memory. Check the original file and any reported `.toml.tmp`. A cleanup failure accompanies the original error. Never remove a pre-existing temporary file automatically. |
| Git cannot inspect a selected file | Only `NotFound` permits checking for a tracked deletion. Preserve permission and other I/O errors. Resolve access before staging. |
| Worktree checkout or registration fails | Run `git worktree list` in the knowledge repository and inspect the destination. A checkout can exist without its agent marker. Leave it for review and verify ownership before reuse or removal. |
| Git returns an unexpected status | Report the operation and status even with empty stderr. Only interpret a negative answer where the command defines it, such as exit 1 for `merge-base --is-ancestor`. |
| A Markdown blob, evidence path or text patch contains invalid UTF-8 | Stop the scan with `InvalidData`. Check the committed input before retrying. Replacement characters could change a search term or conflate two filenames. |

Use the [Git write tests](../tests/git_write.rs) and
[scan tests](../tests/analysis.rs) to check these boundaries. A failed
scan must never authorize publication or advance a source revision.

## Write contracts

- Create branches from a pinned revision. Give each agent worktree a new
  directory outside the user's checkout. DocXiom records its assigned branch
  in the linked worktree's private Git directory.
- Commit only explicitly selected relative files on the assigned `docs-update`
  or `fix/*` branch. Use a dedicated checkout with a single writer. Git hooks
  and commit signing are disabled for these calls. Run validation separately.
- Pass the validated candidate ID and expected integration ID to
  `merge_into_integrate`. It refuses to move a checked-out integration branch.
  The fast-forward uses an atomic expected-old-ID check on `integrate`.
  The caller must coordinate concurrent checkouts and source changes.
- On divergence, Git's `merge-tree --write-tree` checks conflicts without
  changing either checkout. A clean divergent merge still requires a new
  candidate containing both histories (`NeedsValidation`).
  Only `Merged` and `AlreadyIntegrated` count as success.

## Why a scan skips integrated work

The [Git library](../src/git/mod.rs) provides these queries independently of
`integrate`. Use `pending_commits(path, integrated, source)` for ancestry,
`changed_files` and `committed_diff` for tree comparisons between pinned IDs,
and `recheck_revisions` to compare live refs with those IDs before integration.
A matching check does not lock the refs.

To list user commits missing from `integrate`, run
`git log --oneline integrate..HEAD` in the knowledge repository.

| Step | User branch | docs-update | integrate | Pending |
| --- | --- | --- | --- | --- |
| User commits B | A → B | A | A | B |
| DocXiom merges B and adds correction C | A → B | A → B → C | A | B |
| Publication succeeds | A → B | A → B → C | A → B → C | None |

Git now finds B in `integrate` even before the user picks up C. Merges and
fast-forwards preserve commit IDs, so later runs skip integrated work.
Documentation commits never start the agent. Only source commits do.

Code repositories have independent histories. Track the last processed commit
per source branch in the [state file](architecture.md#saved-progress). Only a
successful `integrate` cycle can advance it, including one without discrepancies.
Standalone `scan` never writes progress. Ignore uncommitted code changes.
