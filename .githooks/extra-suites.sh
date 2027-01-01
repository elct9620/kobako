#!/bin/bash
# pre-push: run the extra suites this push's changes affect, as CI does,
# since `rake test` leaves them out. A push affecting none starts nothing.
# `rake hooks:install` registers it.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

suites=$(ruby -r ./tasks/support/soak -r ./tasks/support/suites \
  -e 'puts Suites.affected_tasks(Soak.changed_files("origin/main"))')
[ -n "$suites" ] || exit 0

log="${TMPDIR:-/tmp}"
log="${log%/}/kobako-extra-suites.log"

echo "[extra-suites] running" $suites >&2
# One rake task per word.
if ! bundle exec rake $suites >"$log" 2>&1; then
  grep -E -A 12 '^ *[0-9]+\) (Failure|Error):' "$log" | head -n 60 >&2 || tail -n 40 "$log" >&2
  echo "[extra-suites] failed; full output: $log" >&2
  exit 1
fi
