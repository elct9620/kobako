#!/bin/bash
# Run the benchmark with the PR's base as the previous version and the
# checked-out head as the current one, then write its verdicts into the
# GitHub job summary. The session alternates the two builds on this one
# runner, so the comparison reflects the PR rather than the machine.
#
# Report-only by design: the step exits 0 whatever the session reports and
# never gates the PR. A runner that gives no instruction count reports time
# alone.
set -uo pipefail

base_sha="${BASE_SHA:?}"

if output="$(bundle exec rake "bench[$base_sha]" 2>&1)"; then
  # The verdicts follow the builds' logs, from the line naming the load.
  report="$(printf '%s\n' "$output" | sed -n '/^gated: /,$p')"
else
  report="$(printf '%s\n' "$output" | tail -n 40)"
  echo "::warning title=Benchmark::The benchmark session failed (non-blocking) — see job summary"
fi

{
  echo "## Benchmark against the base"
  echo
  echo '```'
  echo "$report"
  echo '```'
} >> "$GITHUB_STEP_SUMMARY"

exit 0
