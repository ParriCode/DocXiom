#!/usr/bin/env bash
set -euo pipefail
: "${DOCXIOM_WORKSPACE:?Missing review workspace}"
command -v codex >/dev/null || {
    echo 'Codex CLI is missing. Install codex or check PATH.' >&2
    exit 127
}
command -v jq >/dev/null || {
    echo 'jq is required to collect Codex usage.' >&2
    exit 127
}
# Only the edit task may write, and only inside the workspace.
access=(--sandbox read-only)
if [[ ${DOCXIOM_TASK:-review} == edit ]]; then
    access=(--sandbox workspace-write
        -c sandbox_workspace_write.exclude_slash_tmp=true
        -c sandbox_workspace_write.exclude_tmpdir_env_var=true)
fi
codex exec --ephemeral --ignore-user-config --skip-git-repo-check \
    "${access[@]}" --cd "$DOCXIOM_WORKSPACE" --color never --json - | jq -n '
    reduce inputs as $event (
        {docxiom_agent: 1, review: "", usage: null, activity: {model: null, tool_calls: 0, completed_turns: 0, model_calls: null}};
        (if ($event.model | type) == "string" then .activity.model = $event.model else . end) |
        if $event.type == "item.completed" and $event.item.type == "agent_message" then
            .review = $event.item.text
        elif $event.type == "item.completed" and
             (["command_execution", "mcp_tool_call", "web_search", "file_change"] | index($event.item.type)) != null then
            .activity.tool_calls += 1
        elif $event.type == "turn.completed" then
            .activity.completed_turns += 1 |
            if $event.usage == null then . else
            .usage = {
                input_tokens: ((.usage.input_tokens // 0) + $event.usage.input_tokens),
                output_tokens: ((.usage.output_tokens // 0) + $event.usage.output_tokens),
                cached_input_tokens: (
                    if $event.usage.cached_input_tokens != null and
                       (.usage == null or .usage.cached_input_tokens != null) then
                        ((.usage.cached_input_tokens // 0) + $event.usage.cached_input_tokens)
                    else null end)
            }
            end
        else . end
    )'
