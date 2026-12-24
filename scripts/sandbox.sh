#!/usr/bin/env bash
# Build two real Git repositories from the versioned sandbox files.
# Usage: scripts/sandbox.sh SCENARIO [DESTINATION]
set -euo pipefail

sandbox=$(cd "$(dirname "${BASH_SOURCE[0]}")/../sandbox" && pwd)
scenario=${1:-}
case "$scenario" in
    create-note|delete-note) patch="$sandbox/lifecycle/$scenario/change.patch" ;;
    *) patch="$sandbox/scenarios/$scenario/change.patch" ;;
esac
if [[ -z $scenario || ! -f $patch ]]; then
    echo 'Usage: scripts/sandbox.sh SCENARIO [DESTINATION]' >&2
    echo 'Available scenarios:' >&2
    ls "$sandbox/scenarios" "$sandbox/lifecycle" >&2
    exit 2
fi
destination=${2:-"$sandbox/../target/sandbox/$scenario"}
# Never reuse a directory: it may hold manual experiments.
if [[ -e $destination ]]; then
    echo 'The destination already exists. Remove it or choose another one.' >&2
    exit 1
fi

# Fixed identity, dates and settings give the same commit IDs on every machine.
# Clearing GIT_DIR and related variables protects the repository running a hook.
while read -r name; do unset "$name"; done < <(git rev-parse --local-env-vars)
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
export GIT_AUTHOR_NAME=Sandbox GIT_AUTHOR_EMAIL=sandbox@example.invalid
export GIT_COMMITTER_NAME=Sandbox GIT_COMMITTER_EMAIL=sandbox@example.invalid
export GIT_AUTHOR_DATE='2026-01-01T00:00:00Z' GIT_COMMITTER_DATE='2026-01-01T00:00:00Z'

mkdir -p "$destination/.docxiom"
destination=$(cd "$destination" && pwd)
cp -R "$sandbox/docs" "$sandbox/source" "$destination/"
if [[ $scenario == delete-note ]]; then
    cp -R "$sandbox/lifecycle/delete-note/"{source,docs} "$destination/"
fi
mv "$destination/source/dot-gitignore" "$destination/source/.gitignore"

commit() {
    git -C "$1" add --all
    git -C "$1" commit --quiet --message "$2"
}
for repository in docs source; do
    git -C "$destination/$repository" init --quiet --initial-branch=main
    commit "$destination/$repository" 'Initial state'
done
git -C "$destination/source" apply "$patch"
commit "$destination/source" "$scenario"

cat > "$destination/.docxiom/config.toml" <<'TOML'
[[repositories]]
name = "rooms-api"
path = "source"

[[repositories]]
name = "docs"
path = "docs"
knowledge_base = true
TOML
echo "$destination"
