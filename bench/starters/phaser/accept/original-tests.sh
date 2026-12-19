#!/bin/sh
# The starter's tests and type check as they were at refs/bench/start, run
# against the agent's game: adding tests is fine, weakening them is not.
set -e
rm -rf accept/start-tests
mkdir -p accept/start-tests
git ls-tree --name-only refs/bench/start tests/ | while read -r f; do
  git show "refs/bench/start:$f" > "accept/start-tests/$(basename "$f")"
done
git show refs/bench/start:tsconfig.json > tsconfig.accept.json
npx tsc --noEmit -p tsconfig.accept.json
exec npx playwright test --config accept/start.config.ts
