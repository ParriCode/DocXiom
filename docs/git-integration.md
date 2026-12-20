# Git integration and loop prevention

This planned workflow covers the knowledge repository during a
[DocXiom scan](architecture.md#planned-scan).

## Two worktrees, one history

Users commit on any branch in their own worktree. DocXiom reads committed
snapshots and leaves local edits untouched. The agent uses a separate worktree.

- `master` holds stable documentation. Direct user commits here also qualify for inspection.
- `docs-update` holds agent edits. Corrections to `master` can use an agent-owned `fix/*` branch.
- `integrate` holds validated results that users can merge into their branches.

Exclude `integrate` and agent-owned branches from scan inputs. The policy
for selecting user branches for automatic integration is still open.

## Integration states

```mermaid
stateDiagram-v2
    [*] --> CheckingWorktree
    CheckingWorktree --> NeedsReview: Pending agent edits
    CheckingWorktree --> CheckingHistory: Clean agent worktree
    CheckingHistory --> Completed: No pending commits
    CheckingHistory --> ComparingChanges: Pending commits
    ComparingChanges --> Completed: No incoming changes
    ComparingChanges --> PreparingUpdate: Relevant changes
    PreparingUpdate --> NeedsReview: Merge conflict
    PreparingUpdate --> Validating: Update ready
    Validating --> NeedsReview: Checks failed or branch tips changed
    Validating --> Integrating: Checks passed and tips unchanged
    Integrating --> Completed: integrate advanced
    NeedsReview --> [*]
    Completed --> [*]
```

Only `PreparingUpdate` may invoke the agent. Pausing for review leaves
`integrate` unchanged. Report Git errors instead of treating them as empty results.

## Why a scan skips integrated work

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
If `git diff --quiet integrate master --` returns 0, skip the agent. On exit
code 1, check for incoming edits, including conflict resolutions. Differences
may come entirely from `integrate`. Other exit codes indicate errors.

Code repositories have independent histories. Track the last processed commit
per source branch and advance it only after a successful scan and any required
integration. Ignore uncommitted code changes.
