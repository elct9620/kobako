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
bundle install --quiet
bundle exec rake compile >/tmp/compile.log 2>&1 || { tail -n 40 /tmp/compile.log >&2; exit 1; }
bundle exec rake "test:soak[$*]"
