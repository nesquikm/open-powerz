---
milestone: M_RHBR2A
id: fr_01M8V8AH87W5R5WYZ1J1RHBR2A
status: active
archived_at: null
kickoff_branch: ci/macos-cap
frozen_at: null
migration: none
codename: Lane Discipline
---

# Implementation Plan

## M_RHBR2A — Lane Discipline {#M_RHBR2A}

**Goal:** CI never asks for more macOS runners than GitHub's free plan allows, so no macOS job is cancelled for lack of a runner we took ourselves. CI-only: no release, no version bump, no tag.
**Prerequisites:** M_0F94CC (v0.14.2).
**Status:** FR written 2026-12-02.

**Scope:**
- The macOS UI suites in `.github/workflows/ci.yml`, their workflow test and the testing spec.

**Out of scope:** the release workflow, Linux and Windows jobs, test content, shard count.

**FR list:**

| FR | Title | Tracker |
|---|---|---|
| [RHBR2B](../frs/archive/RHBR2B.md) | macOS CI jobs wait for a runner until GitHub gives up on them (bug) | n/a |

**Tasks:**
1. Workflow test for the capped macOS lane, then the `e2e-ui-macos` job, then the testing spec — RHBR2B
   verify: `bun run test` and actionlint on ci.yml.
2. Push, open the PR and measure the macOS jobs' peak concurrency from the run's job timings — RHBR2B
   verify: every macOS job of the PR's CI run has a runner and passes; peak ≤ 3.

**Gate:** the CLAUDE.md gating chain.
