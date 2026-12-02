---
title: A CI job that never gets a runner turns the run red until someone reruns it
milestone: M_G8NX89
status: archived
archived_at: 2026-12-02T13:35:30Z
id: fr_01M8VE06BP7VYKTB5TRCG8NX8B
created_at: 2026-12-02T13:09:45.974Z
changelog_category: Fixed
kind: bug
---

# A CI job that never gets a runner turns the run red until someone reruns it

## Summary

GitHub's macOS runners are scarce.
Sometimes a job waits fifteen minutes and is cancelled without starting.
The run turns red although no test failed, and someone has to rerun it.
A small workflow now reruns such jobs, at most twice per run.
It never reruns a real failure and never runs pull request code.

## Requirement

### Steps to reproduce
1. Push to a pull request while GitHub is short of macOS runners, and watch the macOS jobs.

### Expected
A run whose only problem is a job GitHub never started is retried without a person.

### Actual
PR 25's run 46875286196 attempt 2: `gate (macos-latest)`, `e2e-ui (macos-latest, 1/4)` and `e2e-ui (macos-latest, 2/4)` had no runner and no steps and were cancelled 15 minutes after being queued, with the annotations "The job was not acquired by Runner of type hosted even after multiple attempts" and "Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times." The same happened on PR 24's run 46840975318 (attempts 2, 3 and 4) and main's run 46866301401. Each needed a rerun by hand.

## Acceptance Criteria

- AC-G8NX8B.1: A workflow, `.github/workflows/rerun-unacquired.yml`, runs when a CI or Release run completes, and its job runs only when that run's conclusion is failure or cancelled and its attempt number is below 3.
- AC-G8NX8B.2: Regression: the decision tests on the saved runs fail before the fix (no script) and pass after it. It reruns the run's failed jobs only when the run has at least one failed, cancelled or timed-out job and every one of them has no runner, no steps and a failure annotation that begins "The job was not acquired by Runner"; otherwise it reruns nothing. Before the rerun it checks that the run is still on the same attempt and completed, and a rerun refused because the run has since moved on counts as no rerun, not an error. Either way it writes its decision and reason to the job summary. It refuses to run without a token, repository, run id and attempt, and reads every page of the attempt's jobs.
- AC-G8NX8B.3: Security: the workflow grants nothing at the top level and its job only `actions: write` and `checks: read`; it checks out only the default branch (no ref, branch or commit from the triggering run) without persisted credentials, installs no JS packages (only the pinned Bun runtime), passes event values to its script only through environment variables, pins every action to a full commit SHA, and passes actionlint.
- AC-G8NX8B.4: Unit tests run the decision against job and annotation data saved from GitHub's API: run 46866301401 attempt 1 and run 46840975318 attempts 3 and 4 have only jobs that never got a runner; run 46875286196 attempt 2 (such jobs beside a failed install and jobs cancelled by a person) and run 46840975318 attempt 2 (beside failed tests) are not rerun; a successful run and attempt 3 or later are not rerun.
- AC-G8NX8B.5: The testing spec says what the workflow does, why it is safe for pull requests from forks, and what can only be seen after it is on main; this FR's pull request's CI passes.

## Technical Design

### Root cause
GitHub stops looking for a runner after about 15 to 24 minutes and cancels the job; the run fails although nothing ran.

### Fix
A `workflow_run` workflow for CI and Release. Its job checks out the default branch's scripts and runs a Bun script with no packages: it reads the attempt's jobs and the annotations of the jobs that never started, decides with a pure function, and calls the API's rerun-failed-jobs. A concurrency group per run id. A queued job cancelled by a person also has no runner, but has no "not acquired" annotation, so it is not rerun.

## Testing

Vitest: the decision against the saved fixtures, the script's API calls against a fake fetch, and the workflow checked line by line.

## Notes

CI-only, no release. `workflow_run` only fires from the workflow file on main, so the live rerun is seen after merge.
