#!/bin/bash
# Sourced by each Stop hook. A gate's whole output goes to a log of its own,
# kept outside the repository for the latest run only, and a failure hands
# back at most SUMMARY_LINES of what failed plus where the log is, so a
# broken gate cannot flood the conversation.

STOP_LOG_DIR="${TMPDIR:-/tmp}"
STOP_LOG_DIR="${STOP_LOG_DIR%/}/kobako-stop-hook"
SUMMARY_LINES=80

# The tree a gate judges: HEAD, every tracked change, and each untracked file
# git would not ignore. A file gone or unreadable by the time it is hashed
# counts as absent, as the gate's own tools would find it, rather than
# stopping the hook.
tree_key() {
  {
    git -C "$CLAUDE_PROJECT_DIR" rev-parse HEAD
    git -C "$CLAUDE_PROJECT_DIR" diff HEAD
    git -C "$CLAUDE_PROJECT_DIR" ls-files --others --exclude-standard -z |
      (cd "$CLAUDE_PROJECT_DIR" && xargs -0 shasum 2>/dev/null || true)
  } | shasum | cut -d' ' -f1
}

# Start this hook's gate, emptying the log an earlier run left. Every gate
# steps aside while a benchmark measures, so one guard covers them all: a
# heavy gate's CPU spike would skew the numbers, and a light one finds the
# source as a measuring run leaves it, so it answers the same afterwards.
# A gate runs once per tree: a stop finding the tree it already judged, green
# or red, runs nothing, since its answer was handed back the first time.
gate_start() {
  if "$CLAUDE_PROJECT_DIR/.claude/hooks/bench-guard.sh"; then exit 0; fi
  mkdir -p "$STOP_LOG_DIR"
  GATE_LOG="$STOP_LOG_DIR/$1.log"
  GATE_JUDGED="$STOP_LOG_DIR/$1.judged"
  GATE_KEY="$(tree_key)"
  if [ -f "$GATE_JUDGED" ] && [ "$(cat "$GATE_JUDGED")" = "$GATE_KEY" ]; then
    echo "[$1] this tree was judged already — skipping" >&2
    exit 0
  fi
  : >"$GATE_LOG"
}

# Record the tree as judged, unless an edit touched it while the gate ran.
gate_judged() {
  if [ "$(tree_key)" = "$GATE_KEY" ]; then echo "$GATE_KEY" >"$GATE_JUDGED"; fi
}

# Pass the hook.
gate_pass() {
  gate_judged
  exit 0
}

# Fail the hook as `label`, handing back the summary read from stdin, cut to
# SUMMARY_LINES, and the path of the whole output.
gate_fail() {
  local label="$1"
  {
    echo "[$label] failed"
    head -n "$SUMMARY_LINES"
    echo "[$label] full output: $GATE_LOG"
  } >&2
  gate_judged
  exit 2
}
