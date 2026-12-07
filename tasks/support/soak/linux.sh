#!/bin/bash
# Inside the soak's container: copy the read-only source tree, build the
# native ext for this host, and soak the files named as arguments.
set -euo pipefail

mkdir -p /work
tar -C /src --exclude=target --exclude=./tmp --exclude=./vendor --exclude=./.git \
  --exclude=./.claude --exclude='*.bundle' -cf - . | tar -C /work -xf -
# The copy keeps each file's time, which a target directory another tree
# filled may be newer than, so cargo would reuse that tree's build.
find /work/crates /work/ext -name '*.rs' -exec touch {} +

cd /work
# The copy leaves .git out, yet a test may ask git about an object every
# repository holds.
git init --quiet
# A worker a test spawns runs outside the bundle's environment, which
# drops BUNDLE_PATH and the image's BUNDLE_APP_CONFIG; the project's own
# config keeps where the gems are, as on CI.
unset BUNDLE_APP_CONFIG
bundle config set --local path "$BUNDLE_PATH"
bundle install --quiet
bundle exec rake compile >/tmp/compile.log 2>&1 || { tail -n 40 /tmp/compile.log >&2; exit 1; }
bundle exec rake "test:soak[$*]"
