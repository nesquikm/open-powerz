#!/usr/bin/env bash
# The JS install for CI, retried past a download hiccup or a stall (FR G8NX8A, FR 04Y21Q).
# Run from the repo root of a checkout. Plain bash 3.2; also runs under Windows Git Bash.
#
# Runs `bun install --frozen-lockfile` up to three times and stops at the first success.
# Before a new try it prints a warning annotation, clears bun's package cache (a bad
# tarball stays cached otherwise) and waits: JS_INSTALL_DELAY seconds (default 10)
# before the second try, twice that before the third.
#
# A stall cannot eat the step: bun gives up on a download idle for
# BUN_CONFIG_HTTP_IDLE_TIMEOUT seconds (default 30), and a watchdog kills a try still
# running after JS_INSTALL_TRY_LIMIT seconds (default 180) with a warning annotation;
# the killed try counts as failed and is retried.
#
# `--frozen-lockfile` is never dropped. A lockfile mismatch is no hiccup, so it fails at
# once; when the last try fails, an error annotation names the number of tries.
set -euo pipefail

TRIES=3
delay="${JS_INSTALL_DELAY:-10}"
# Idle seconds before bun drops a stalled download; the environment can override it.
export BUN_CONFIG_HTTP_IDLE_TIMEOUT="${BUN_CONFIG_HTTP_IDLE_TIMEOUT:-30}"
# Seconds before the watchdog kills a try.
limit="${JS_INSTALL_TRY_LIMIT:-180}"

log="$(mktemp "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/js-install.XXXXXX")"
killed="${log}.killed"
watchdog=""
trap 'if [ -n "${watchdog}" ]; then kill "${watchdog}" 2>/dev/null || true; fi; rm -f "${log}" "${killed}"' EXIT

# Kills process $1 and its children: taskkill on Windows Git Bash (bun is a native
# Windows process there), else TERM and, when it is still alive 5 s later, KILL.
kill_try() {
  if [ -r "/proc/$1/winpid" ]; then
    taskkill //F //T //PID "$(cat "/proc/$1/winpid")" || true
    return 0
  fi
  kill -TERM "$1" 2>/dev/null || return 0
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    kill -0 "$1" 2>/dev/null || return 0
    /bin/sleep 0.5
  done
  kill -KILL "$1" 2>/dev/null || true
}

# Runs in the background for one try: after ${limit} seconds it marks the try killed and
# kills it. Killing the watchdog (TERM) also stops the /bin/sleep it is waiting on.
watch_try() {
  pause=""
  # jobs -p also covers a sleep started but not yet recorded in ${pause}.
  trap 'kill ${pause} $(jobs -p) 2>/dev/null; exit 0' TERM
  /bin/sleep "${limit}" &
  pause=$!
  wait "${pause}" || exit 0
  pause=""
  kill -0 "$1" 2>/dev/null || exit 0
  : > "${killed}"
  kill_try "$1"
}

for try in $(seq 1 "${TRIES}"); do
  rm -f "${killed}"
  # bun's output lands in ${log} for the mismatch check, then goes to the job log.
  bun install --frozen-lockfile > "${log}" 2>&1 &
  pid=$!
  # The watchdog's output goes nowhere, so it never holds the step's output pipe open.
  watch_try "${pid}" > /dev/null 2>&1 &
  watchdog=$!
  status=0
  wait "${pid}" || status=$?
  # A watchdog that is killing the try finishes on its own once the try is gone.
  if [ ! -e "${killed}" ]; then kill "${watchdog}" 2>/dev/null || true; fi
  wait "${watchdog}" 2>/dev/null || true
  watchdog=""
  cat "${log}"
  if [ -e "${killed}" ]; then
    echo "::warning::bun install try ${try} of ${TRIES} still running after ${limit} s (JS_INSTALL_TRY_LIMIT); killed it"
  elif [ "${status}" -eq 0 ]; then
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
