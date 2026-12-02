---
title: macOS CI jobs wait for a runner until GitHub gives up on them
milestone: M_RHBR2A
status: active
archived_at: null
id: fr_01M8V8AH87W5R5WYZ1J1RHBR2B
created_at: 2026-12-02T11:30:33.351Z
changelog_category: Fixed
kind: bug
---

# macOS CI jobs wait for a runner until GitHub gives up on them

## Summary

A push started six macOS jobs at once, and a release run adds two.
GitHub's free plan runs five at a time, and its macOS runners are scarce.
Some jobs waited up to 24 minutes and were then cancelled, turning the run red.
The macOS UI suites now share one job that uses at most two runners.
With the gate, CI uses at most three, so a release run still fits within five.
Every macOS check still runs under its old name.

## Requirement

### Steps to reproduce
1. Push to a pull request, or merge to main and push the tag, and watch the macOS jobs.

### Expected
Every macOS job gets a runner and runs.

### Actual
PR 24's CI run 46840975318 lost `e2e-ui (macos-latest, 2/4)` on attempt 3 and `e2e-ui (macos-latest, 4/4)` on attempt 4, and main's run 46866301401 lost `e2e-ui (macos-latest, 1/4)`: no runner, no steps, cancelled 15 to 24 minutes after being queued, with the annotations "The job was not acquired by Runner of type hosted even after multiple attempts" and "Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times." Attempt 2 of the same PR run lost `gate (macos-latest)` the same way.

## Acceptance Criteria

- AC-RHBR2B.1: The macOS UI suites (the four shards and the frame-rate and memory run) are one CI job whose matrix has five entries and `max-parallel: 2`; the `e2e-ui` and `e2e-ui-perf` jobs run only on ubuntu-24.04 and windows-latest, unchanged otherwise.
- AC-RHBR2B.2: The CI workflow has no other macOS job than the gate's macOS leg and that job, so a push runs at most three macOS jobs at once in CI, and at most five with the release workflow's two.
- AC-RHBR2B.3: Each macOS entry keeps its check name (`e2e-ui (macos-latest, <n>/4)` and `e2e-ui-perf (macos-latest)`), its commands (both Playwright projects, `--grep-invert @perf` with its shard, or the frame-rate run and then the WebKit memory test with one worker), its 30 minute limit, its browser cache and bounded download, and its report upload on failure or cancellation under the same artifact name.
- AC-RHBR2B.4: The macOS UI job does not wait for the Linux-only package prep job.
- AC-RHBR2B.5: A workflow test checks AC-RHBR2B.1 to AC-RHBR2B.4, and the testing spec says why the macOS lane is capped, citing GitHub's documented limit; every action stays pinned to a full commit SHA and actionlint passes on ci.yml.
- AC-RHBR2B.6: On this FR's pull request, every macOS job of the CI run gets a runner and passes, and the peak number of macOS jobs running at once, from the jobs' start and end times, is at most three.

## Technical Design

### Root cause
GitHub's limits page gives the free plan five concurrent macOS jobs and warns that macOS jobs may take longer to start under high demand. A push queues six of ours at once (seven or eight with a release run), so at least one always waits behind our own jobs, and runners are scarce besides. GitHub stops trying to acquire a runner after some 15 to 24 minutes and cancels the job.

### Fix
A new `e2e-ui-macos` job with a five-entry matrix, `max-parallel: 2` and per-entry names; steps pick the shard run or the perf run by `matrix.suite`. Linux and Windows keep the two jobs as they are.

## Testing

Extend ciShards.test.ts; the PR's own CI run, with the job timings, proves AC-RHBR2B.6.

## Notes

CI-only, so no CHANGELOG line and no release, like 9QTPNR. A shard waiting on the scarce pool can still be cancelled; this removes the queueing we cause ourselves.
