---
milestone: M_G8NX89
id: fr_01M8VE06BP7VYKTB5TRCG8NX89
status: active
archived_at: null
kickoff_branch: ci/flaky-runners
frozen_at: null
migration: none
codename: Second Wind
---

# Implementation Plan

## M_G8NX89 — Second Wind {#M_G8NX89}

**Goal:** a CI or Release run never needs a human rerun because of a package download hiccup or a job GitHub never gave a runner. CI-only: no release, no version bump, no tag.
**Prerequisites:** M_RHBR2A (PR 25, the macOS lane cap).
**Status:** G8NX8A, G8NX8B and 04Y21Q (stalled try, found by PR 26's first CI run) archived 2026-12-02. CI-only, no release; plan stays active until the next release.

**Scope:**
- The JS install step of every workflow and one shared install script.
- A new `workflow_run` workflow that reruns jobs that never got a runner, its decision script and recorded API fixtures.
- Their workflow tests and the testing spec.

**Out of scope:** test content, job layout, the macOS lane cap (RHBR2B), the Playwright browser and apt downloads (already retried, 9QTPNR).

**FR list:**

| FR | Title | Tracker |
|---|---|---|
| [G8NX8A](../frs/archive/G8NX8A.md) | A download hiccup in the JS install turns a CI run red (bug) | n/a |
| [G8NX8B](../frs/archive/G8NX8B.md) | A CI job that never gets a runner turns the run red until someone reruns it (bug) | n/a |
| [04Y21Q](../frs/archive/04Y21Q.md) | A stalled JS install try uses up the whole step and the retry never runs (bug) | n/a |

**Tasks:**
1. Script tests and workflow test, then `.github/scripts/js-install.sh` and every `JS install` step — G8NX8A
   verify: `bun run test` and actionlint on every workflow.
2. Decision tests against the recorded fixtures, then the rerun script and `rerun-unacquired.yml`, then the testing spec — G8NX8B
   verify: `bun run test` and actionlint on every workflow.
3. Per-try watchdog and bun idle timeout in the install script, step limit 12 minutes — 04Y21Q
   verify: `bun run test`, then the PR's CI.
4. Push, open the PR against main (building on PR 25 while it is open) and watch its CI — G8NX8A, G8NX8B
   verify: the PR's CI run passes with every job installing through the script.

**Ship with the next release:** after merge, the first CI or Release run that loses a job for lack of a runner should show a `rerun-unacquired` run that reruns it; note in the next release's checks whether one was seen.

**Gate:** the CLAUDE.md gating chain.
