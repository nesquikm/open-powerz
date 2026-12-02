---
milestone: M_0F94CC
id: fr_01M8TR83W13ZAXFETV0G0F94CC
status: archived
archived_at: 2026-12-02T07:35:47Z
kickoff_branch: fix/v0142-fieldproof
frozen_at: null
migration: none
codename: Field Proof
shipped_in: v0.14.2
---

# Implementation Plan

## M_0F94CC — Field Proof {#M_0F94CC}

**Goal:** The old-bootloader texts say what the first real flash showed, a flash trace is readable, and a tag release deploys Pages. Ships as v0.14.2.
**Prerequisites:** M_8M9B7H (v0.14.1).
**Status:** FRs written 2026-12-02.

**Scope:**
- Every "tested only in simulation" about the old 2.1 bootloader, in the CLI, the desktop app and the docs, plus the field facts in docs/protocol.md.
- Shortened long frames in `--trace`.
- The shared Pages deploy workflow that the release calls.

**Out of scope:** any protocol or flash behaviour change; any real meter; pushing a tag.

**FR list:**

| FR | Title | Tracker |
|---|---|---|
| [0F94CD](../../frs/archive/0F94CD.md) | Texts about the old bootloader still say its flash was tested only in simulation (bug) | n/a |
| [0F94CE](../../frs/archive/0F94CE.md) | --trace prints long frames in full, so a flash trace runs to megabytes (bug) | n/a |
| [0F94CF](../../frs/archive/0F94CF.md) | The release's Pages deploy cannot find the artifact it just uploaded (bug) | n/a |

Build order: the table's order.

**Tasks:**
1. New wording in Rust, TypeScript and docs, field facts in protocol.md, with the pinning tests — 0F94CD
   verify: `cargo test --workspace --locked` and `bun run test`.
2. Shortened long frames in trace.rs, the test parser and the CLI reference — 0F94CE
   verify: `cargo test -p powerz-cli --locked`.
3. Build and deploy jobs in pages-deploy.yml with a per-attempt artifact name — 0F94CF
   verify: `bun run test` (pages-workflow.test.ts) and `actionlint`.

**Hardware:** none.

**Gate:** the CLAUDE.md gating rule.
