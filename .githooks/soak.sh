#!/bin/bash
# pre-push: run the tests this push changed many times at once, since a test
# that passed once on a quiet machine may rest on that machine. CI does the
# same on the hosts this one is not. A push that changed no test starts
# nothing. `rake hooks:install` registers it.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

ruby -r ./tasks/support/soak -e 'exit(Soak.tests_among?(Soak.changed_files("origin/main")) ? 1 : 0)' && exit 0

exec bundle exec rake test:soak:push
