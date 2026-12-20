# Git integration and loop prevention

This planned workflow covers the knowledge repository during
[DocXiom integration](architecture.md#planned-scan).

## Two worktrees, one history

Users commit on any branch in their own worktree. DocXiom reads committed
snapshots and leaves local edits untouched. The agent uses a separate worktree.

- `master` holds stable documentation. Direct user commits here also qualify for inspection.
- `docs-update` holds agent edits. Corrections to `master` can use an agent-owned `fix/*` branch.
- `integrate` holds validated results that users can merge into their branches.

Exclude `integrate` and agent-owned branches from scan inputs. The policy
for selecting user branches for automatic integration is still open.

## Planned integration flow

The CLI traces one example cycle. The [write API](../src/git/write.rs)
is available separately for callers that manage an isolated agent worktree.

```mermaid
flowchart TD
    A[integrate] --> B[Validate configuration]
    B --> C{Branches exist?}
    C -->|No| D[create_branch]
    C -->|Yes| E{Worktree exists?}
    D --> E
    E -->|No| F[create_worktree]
    E -->|Yes| G[repository_status]
    F --> G
    G --> H{Clean?}
    H -->|No| I[Stop and warn]
    H -->|Yes| J[scan]
    J --> K{Discrepancies?}
    K -->|No| L[Complete]
    K -->|Yes| M[Agent updates documentation]
    M --> N[commit_changes]
    N --> O[scan candidate]
    O --> P{Resolved?}
    P -->|No| Q[Needs review]
    P -->|Yes| R[recheck_revisions]
    R --> S{Still valid?}
    S -->|No| Q
    S -->|Yes| T[merge_into_integrate]
    T --> U{Successful?}
    U -->|Yes| L
    U -->|No| Q
```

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
  candidate containing both histories and another scan (`NeedsValidation`).
  Only `Merged` and `AlreadyIntegrated` count as success.

## Integration states

```mermaid
stateDiagram-v2
    [*] --> CheckingWorktree
    CheckingWorktree --> NeedsReview: Pending agent edits
    CheckingWorktree --> Scanning: Clean agent worktree
    Scanning --> Completed: No discrepancies
    Scanning --> PreparingUpdate: Discrepancies found
    PreparingUpdate --> NeedsReview: Conflict or agent failure
    PreparingUpdate --> Rescanning: Candidate ready
    Rescanning --> NeedsReview: Discrepancies remain
    Rescanning --> Integrating: Resolved and revisions unchanged
    Rescanning --> NeedsReview: Revisions changed
    Integrating --> Completed: integrate advanced
    NeedsReview --> [*]
    Completed --> [*]
```

Both scans use the same discrepancy logic. Git differences can remain after a fix.
Stop on any failed stage. Only `PreparingUpdate` may invoke the agent. Pausing for review leaves
`integrate` unchanged. Report Git errors instead of treating them as empty results.

## Why a scan skips integrated work

The [Git library](../src/git/mod.rs) provides these queries independently of the
CLI preview. Use `pending_commits(path, integrated, source)` for ancestry,
`changed_files` and `committed_diff` for tree comparisons between pinned IDs,
and `recheck_revisions` to compare live refs with those IDs before integration.
A matching check does not lock the refs.

For each eligible branch, list commits missing from `integrate`. For example,
to inspect `master`, run `git log --oneline integrate..master`.

| Step | master | docs-update | integrate | Pending |
| --- | --- | --- | --- | --- |
| User commits B | A → B | A | A | B |
| Agent adds correction C | A → B | A → B → C | A | B |
| Validation succeeds | A → B | A → B → C | A → B → C | None |

Git now finds B in `integrate` even before the user picks up C. Preserve
commit IDs with merges or fast-forwards and deduplicate IDs across branches.

A user merge with `--no-ff` can create a new commit with identical content.
If `git diff --quiet integrate master --` returns 0, skip that merge as an input. On exit
code 1, check for incoming edits, including conflict resolutions. Differences
may come entirely from `integrate`. Other exit codes indicate errors.

Code repositories have independent histories. Track the last processed commit
per source branch. Only a successful `integrate` cycle can advance it.
Standalone `scan` never writes progress. Ignore uncommitted code changes.
