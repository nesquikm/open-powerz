---
title: A download hiccup in the JS install turns a CI run red
milestone: M_G8NX89
status: archived
archived_at: 2026-12-02T13:35:30Z
id: fr_01M8VE06BP7VYKTB5TRCG8NX8A
created_at: 2026-12-02T13:09:45.974Z
changelog_category: Fixed
kind: bug
---

# A download hiccup in the JS install turns a CI run red

## Summary

Every CI job installs the JavaScript packages first.
That download sometimes fails on the runner, and the run turns red.
The install now goes through one shared script that tries up to three times.
Between tries it clears bun's cache and waits longer.
The lockfile stays frozen, and a lockfile mismatch fails at once.

## Requirement

### Steps to reproduce
1. Push to a pull request and watch the jobs' `JS install` step.

### Expected
A short network or registry problem during the install does not fail the job.

### Actual
`bun install --frozen-lockfile` failed while downloading, with an unchanged lockfile, and the same commits passed on other attempts: PR 24's run 46840975318 attempt 2 ("Integrity check failed for tarball: undici-types" in `gate (windows-latest)`, the same for "axe-core" in `e2e-ui-perf (macos-latest)`), and PR 25's run 46875286196 attempt 2, job 143473848768 `e2e-ui (ubuntu-24.04, 2/4)` ("failed to download @tauri-apps/cli-linux-x64-gnu@2.12.3").

## Acceptance Criteria

- AC-G8NX8A.1: `.github/scripts/js-install.sh` runs `bun install --frozen-lockfile` up to three times; it stops at the first success, and before a new try it prints a warning annotation, clears bun's package cache (`bun pm cache rm`) and waits, 10 s before the second try and 20 s before the third.
- AC-G8NX8A.2: The script never drops `--frozen-lockfile`. When bun reports that the lockfile is frozen but had changes, the script fails at once without another try; when the last try fails, it fails with an error annotation that names the number of tries.
- AC-G8NX8A.3: Regression: every workflow in `.github/workflows` that installs the JS packages runs the script in a step named `JS install` with a `timeout-minutes` of 10; no workflow runs `bun install` itself.
- AC-G8NX8A.4: Tests run the script against a stand-in `bun` and cover a first-try success, a success on the third try, a failure after three tries, the frozen-lockfile mismatch failing at once, the cache cleared between tries and the flag passed on every try; a workflow test checks AC-G8NX8A.3, every action stays pinned to a full commit SHA and actionlint passes on every workflow.
- AC-G8NX8A.5: On this FR's pull request, the CI run's jobs install through the script and pass.

## Technical Design

### Root cause
The npm registry or the runner's network now and then serves a truncated or failing tarball. Bun's integrity check rejects it, which is right, and the job ends there.

### Fix
A bash script in `.github/scripts/` (all three workflows already default to bash, Windows included), a loop with the delays read from environment variables so tests can set them to 0, output kept for the frozen-lockfile check. Each `JS install` step calls it with `timeout-minutes: 10`.

## Testing

A Vitest file runs the script with a stand-in `bun` first on `PATH` (skipped on Windows, like the apt script's test) and checks the workflows line by line.

## Notes

CI-only: no CHANGELOG line and no release, like RHBR2B. A real integrity or lockfile problem still fails the job.
