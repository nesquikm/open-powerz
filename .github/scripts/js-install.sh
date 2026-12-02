#!/usr/bin/env bash
# The JS install for CI, retried past a download hiccup (FR G8NX8A). Run from the repo
# root of a checkout.
#
# Runs `bun install --frozen-lockfile` up to three times and stops at the first success.
# Before a new try it prints a warning annotation, clears bun's package cache (a bad
# tarball stays cached otherwise) and waits: JS_INSTALL_DELAY seconds (default 10)
# before the second try, twice that before the third.
#
# `--frozen-lockfile` is never dropped. A lockfile mismatch is no hiccup, so it fails at
# once; when the last try fails, an error annotation names the number of tries.
set -euo pipefail

TRIES=3
delay="${JS_INSTALL_DELAY:-10}"

log="$(mktemp "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/js-install.XXXXXX")"
trap 'rm -f "${log}"' EXIT

for try in $(seq 1 "${TRIES}"); do
  # bun's output stays in the job log and lands in ${log} for the mismatch check.
  if bun install --frozen-lockfile 2>&1 | tee "${log}"; then
    exit 0
  fi
  if grep -q "lockfile had changes, but lockfile is frozen" "${log}"; then
    echo "::error::bun.lock does not match package.json (frozen lockfile); not retrying. Run bun install and commit bun.lock."
    exit 1
  fi
  if [ "${try}" -lt "${TRIES}" ]; then
    echo "::warning::bun install failed (try ${try} of ${TRIES}); clearing bun's cache, retrying in ${delay} s"
    bun pm cache rm || true
    sleep "${delay}"
    delay=$((delay * 2))
  fi
done
echo "::error::bun install failed after ${TRIES} tries"
exit 1
