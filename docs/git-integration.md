# Git integration and recovery

DocXiom reads local source commits. It never fetches, pushes or moves your
current branch. In the notes repository it reserves two local branches.

| Branch | Purpose |
| --- | --- |
| `docs-update` | Checked out in `.docxiom/worktree` beside the configuration. DocXiom combines your notes commit with pending proposals here. |
| `integrate` | Holds the checked result for [manual review and merge](../README.md#review-and-merge). Do not check it out in any worktree. |

To inspect pending work, run these commands in the notes repository after
the first integration.

```bash
git worktree list
git log --oneline HEAD..integrate
git log --oneline integrate..HEAD
```

The first log shows commits awaiting your review. The second shows your
commits missing from the proposal. Only source changes trigger an agent call.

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

[Progress](architecture.md#saved-progress) advances for all sources together,
including when the agent proposes no changes. The next cycle can therefore
skip a processed commit even if you have yet to merge its documentation.

## Recovery

| Code | Situation | Recovery |
| --- | --- | --- |
| `INT-001` | Uncommitted edits in the DocXiom worktree | Inspect `git -C .docxiom/worktree status` from the directory containing `.docxiom`. Preserve useful changes before cleaning up. |
| `INT-002` | User notes conflict with pending proposals | Merge `integrate` into the user branch and resolve the conflict |
| `INT-003` | A source is not on a branch | Switch it to a branch |
| `INT-004` | `integrate` is checked out | Switch that working tree to another branch |
| `INT-005` | `integrate` moved during the run | Run again. The edits remain in `docs-update` |
| `INT-006` | The worktree belongs to another knowledge base | Locate its owner with `git worktree list`. Preserve its work before removing the old worktree from that repository. |
| `INT-007` | Notes published but progress not saved | Inspect `integrate` and `state show`. Fix write access or storage before retrying. The agent may run again. |
| `INT-008` | Another integration is running | Wait for it to finish |

If `.docxiom/worktree` was deleted by hand, run `git worktree prune` in the
knowledge repository before trying again. The branches keep the work.

## Failure handling before integration

- [Configuration](../src/config.rs) validates the entire repository list before
  separating the notes repository. For ambiguous roles, keep all entries and
  mark only the intended repository with `knowledge_base = true`. Avoid aliases
  that point to the same checkout.
- If a settings write fails, inspect the original file and any reported
  temporary file. [Storage](../src/storage.rs) preserves pre-existing temporary
  files. Concurrent writers are unsupported.
- Invalid UTF-8 in committed notes, paths or patches stops the scan. Correct
  the committed input. A partial scan cannot authorize an integration.
- After an interrupted checkout, check `git worktree list` and the destination.
  A directory can exist without DocXiom's ownership marker. Verify ownership
  before removing or reusing it.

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

Only a missing selected file permits checking for a tracked deletion.
Permission and other I/O failures must propagate. See the [Git implementation](../src/git/write.rs),
[write tests](../tests/git_write.rs) and [integration tests](../tests/integrate.rs).
