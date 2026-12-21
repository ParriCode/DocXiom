#!/usr/bin/env bash
set -euo pipefail
: "${DOCXIOM_WORKSPACE:?Missing review workspace}"
command -v codex >/dev/null || {
    echo 'Codex CLI is missing. Install codex or check PATH.' >&2
    exit 127
}
exec codex exec --ephemeral --ignore-user-config --skip-git-repo-check \
    --sandbox read-only --cd "$DOCXIOM_WORKSPACE" --color never -
