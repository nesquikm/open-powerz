/**
 * FR G8NX8A: a download hiccup in the JS install turns a CI run red.
 *
 * AC-G8NX8A.1: `.github/scripts/js-install.sh` runs `bun install --frozen-lockfile` up to
 * three times, stops at the first success, and before a new try prints a warning
 * annotation, clears bun's package cache (`bun pm cache rm`) and waits, 10 s before the
 * second try and 20 s before the third.
 * AC-G8NX8A.2: the script never drops `--frozen-lockfile`; a frozen-lockfile mismatch
 * fails at once, and the last failed try ends in an error annotation naming the tries.
 * AC-G8NX8A.3: every workflow that installs the JS packages runs the script in a step
 * named `JS install` with `timeout-minutes: 10`; no workflow runs `bun install` itself.
 * AC-G8NX8A.4: the script runs against a stand-in `bun`; the workflows keep every action
 * pinned to a full commit SHA and pass actionlint.
 *
 * The script's delays come from JS_INSTALL_DELAY (the base delay in seconds, default 10,
 * doubled each try); the tests set it to 0 so nothing waits. The default-delay test leaves
 * it unset and puts a stand-in `sleep` first on PATH that logs its argument instead of
 * waiting, so the 10 s and 20 s waits are checked without the 30 s.
 *
 * Line-based workflow checks (no YAML library), in the style of ciShards.test.ts.
 */

import { spawnSync } from "node:child_process";
import {
  chmodSync,
  existsSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

const REPO_ROOT = fileURLToPath(new URL("../../../../", import.meta.url));
const SCRIPT = join(REPO_ROOT, ".github/scripts/js-install.sh");
const WORKFLOWS = join(REPO_ROOT, ".github/workflows");

const INTEGRITY_ERROR = "error: Integrity check failed for tarball: undici-types";
const FROZEN_ERROR = "error: lockfile had changes, but lockfile is frozen";

/** A stand-in `bun`: logs each call's argv, fails the first FAKE_BUN_FAILS installs, or
 * reports the frozen-lockfile mismatch when FAKE_BUN_FROZEN=1. */
const FAKE_BUN = `#!/usr/bin/env bash
dir="$(cd "$(dirname "$0")" && pwd)"
echo "$*" >> "$dir/calls.log"
if [ "$1" = "install" ]; then
  n=$(cat "$dir/count" 2>/dev/null || echo 0)
  n=$((n + 1))
  echo "$n" > "$dir/count"
  if [ "\${FAKE_BUN_FROZEN:-0}" = "1" ]; then
    echo "${FROZEN_ERROR}" >&2
    exit 1
  fi
  if [ "$n" -le "\${FAKE_BUN_FAILS:-0}" ]; then
    echo "${INTEGRITY_ERROR}" >&2
    exit 1
  fi
  echo "installed"
  exit 0
fi
exit 0
`;

/** A stand-in `sleep`: logs the requested seconds instead of waiting. */
const FAKE_SLEEP = `#!/usr/bin/env bash
dir="$(cd "$(dirname "$0")" && pwd)"
echo "$*" >> "$dir/sleeps.log"
exit 0
`;

type Run = { status: number | null; out: string; calls: string[]; sleeps: string[] };

describe.skipIf(process.platform === "win32")("js-install.sh against a stand-in bun", () => {
  let work = "";
  let bin = "";

  beforeEach(() => {
    work = mkdtempSync(join(tmpdir(), "js-install-"));
    bin = mkdtempSync(join(tmpdir(), "js-install-bin-"));
    const bun = join(bin, "bun");
    writeFileSync(bun, FAKE_BUN);
    chmodSync(bun, 0o755);
    const sleep = join(bin, "sleep");
    writeFileSync(sleep, FAKE_SLEEP);
    chmodSync(sleep, 0o755);
  });

  afterEach(() => {
    rmSync(work, { recursive: true, force: true });
    rmSync(bin, { recursive: true, force: true });
  });

  const readLog = (name: string): string[] => {
    const log = join(bin, name);
    return existsSync(log)
      ? readFileSync(log, "utf8")
          .split("\n")
          .filter((l) => l.trim() !== "")
      : [];
  };

  function run(env: Record<string, string | undefined>): Run {
    const merged: Record<string, string | undefined> = {
      ...process.env,
      PATH: `${bin}${delimiter}${process.env.PATH ?? ""}`,
      JS_INSTALL_DELAY: "0",
      ...env,
    };
    for (const k of Object.keys(merged)) if (merged[k] === undefined) delete merged[k];
    const r = spawnSync("bash", [SCRIPT], {
      cwd: work,
      encoding: "utf8",
      timeout: 20_000,
      env: merged as NodeJS.ProcessEnv,
    });
    return {
      status: r.status,
      out: `${r.stdout ?? ""}${r.stderr ?? ""}`,
      calls: readLog("calls.log"),
      sleeps: readLog("sleeps.log"),
    };
  }

  const installs = (calls: string[]): string[] => calls.filter((c) => c.startsWith("install"));
  const cacheClears = (calls: string[]): string[] => calls.filter((c) => c === "pm cache rm");

  it("AC-G8NX8A.1: stops after a first-try success with no warning and no cache clear", () => {
    const r = run({ FAKE_BUN_FAILS: "0" });
    expect(r.status).toBe(0);
    expect(installs(r.calls)).toHaveLength(1);
    expect(cacheClears(r.calls)).toHaveLength(0);
    expect(r.out).not.toContain("::warning::");
  });

  it("AC-G8NX8A.1: succeeds on the third try after two failures", () => {
    const r = run({ FAKE_BUN_FAILS: "2" });
    expect(r.status).toBe(0);
    expect(installs(r.calls)).toHaveLength(3);
    expect(r.out).not.toContain("::error::");
  });

  it("AC-G8NX8A.1: by default waits 10 s before the second try and 20 s before the third", () => {
    const r = run({ FAKE_BUN_FAILS: "2", JS_INSTALL_DELAY: undefined });
    expect(r.status).toBe(0);
    expect(r.sleeps.map((s) => s.replace(/s$/, ""))).toEqual(["10", "20"]);
  });

  it("AC-G8NX8A.1: warns before each new try, naming the 10 s then 20 s waits", () => {
    const r = run({ FAKE_BUN_FAILS: "2", JS_INSTALL_DELAY: undefined });
    const warnings = r.out.split("\n").filter((l) => l.startsWith("::warning::"));
    expect(warnings).toHaveLength(2);
    expect(warnings[0]).toMatch(/\b10\s*s\b/);
    expect(warnings[1]).toMatch(/\b20\s*s\b/);
  });

  it("AC-G8NX8A.1: clears bun's cache between tries, before each retry install", () => {
    const r = run({ FAKE_BUN_FAILS: "2" });
    expect(r.calls).toEqual([
      "install --frozen-lockfile",
      "pm cache rm",
      "install --frozen-lockfile",
      "pm cache rm",
      "install --frozen-lockfile",
    ]);
  });

  it("AC-G8NX8A.2: passes --frozen-lockfile on every try", () => {
    const r = run({ FAKE_BUN_FAILS: "5" });
    const tries = installs(r.calls);
    expect(tries).toHaveLength(3);
    for (const t of tries) expect(t.split(" ")).toContain("--frozen-lockfile");
  });

  it("AC-G8NX8A.2: fails after three tries with an error annotation naming 3 tries", () => {
    const r = run({ FAKE_BUN_FAILS: "5" });
    expect(r.status).not.toBe(0);
    expect(installs(r.calls)).toHaveLength(3);
    const error = r.out.split("\n").find((l) => l.startsWith("::error::"));
    expect(error).toMatch(/\b3\b/);
  });

  it("AC-G8NX8A.2: a frozen-lockfile mismatch fails at once, without another try", () => {
    const r = run({ FAKE_BUN_FROZEN: "1" });
    expect(r.status).not.toBe(0);
    expect(installs(r.calls)).toHaveLength(1);
    expect(cacheClears(r.calls)).toHaveLength(0);
    expect(r.out).toContain("lockfile is frozen");
  });
});

// ---------------------------------------------------------------------------------------
// Workflows (AC-G8NX8A.3, AC-G8NX8A.4)

const isComment = (line: string): boolean => line.trim().startsWith("#");
const indentOf = (line: string): number => line.length - line.trimStart().length;

const WORKFLOW_FILES = readdirSync(WORKFLOWS)
  .filter((f) => f.endsWith(".yml") || f.endsWith(".yaml"))
  .sort();
const linesOf = (name: string): string[] =>
  readFileSync(join(WORKFLOWS, name), "utf8").split(/\r?\n/);

/** The lines of the step whose `- name:` is on line `at`, up to its next sibling. */
function stepAt(lines: string[], at: number): string[] {
  const dash = indentOf(lines[at] ?? "");
  const out: string[] = [];
  for (const l of lines.slice(at + 1)) {
    if (l.trim() !== "" && indentOf(l) <= dash) break;
    out.push(l);
  }
  return out;
}

type Step = { file: string; line: number; body: string[] };

const JS_INSTALL_STEPS: Step[] = WORKFLOW_FILES.flatMap((file) => {
  const lines = linesOf(file);
  return lines.flatMap((l, i) =>
    /^\s*- name:\s*["']?JS install["']?\s*$/.test(l)
      ? [{ file, line: i + 1, body: stepAt(lines, i) }]
      : [],
  );
});

describe("workflows install the JS packages through js-install.sh", () => {
  it("AC-G8NX8A.3: ci, release and pages-deploy each have a JS install step", () => {
    const count = (f: string) => JS_INSTALL_STEPS.filter((s) => s.file === f).length;
    expect(count("ci.yml")).toBeGreaterThanOrEqual(1);
    expect(count("release.yml")).toBeGreaterThanOrEqual(1);
    expect(count("pages-deploy.yml")).toBeGreaterThanOrEqual(1);
  });

  it("AC-G8NX8A.3: every JS install step runs .github/scripts/js-install.sh", () => {
    const bad = JS_INSTALL_STEPS.filter(
      (s) =>
        !s.body.some((l) => !isComment(l) && /^\s*run:.*\.github\/scripts\/js-install\.sh/.test(l)),
    ).map((s) => `${s.file}:${s.line}`);
    expect(bad).toEqual([]);
  });

  it("AC-G8NX8A.3: every JS install step has timeout-minutes: 10", () => {
    const bad = JS_INSTALL_STEPS.filter(
      (s) => !s.body.some((l) => /^\s*timeout-minutes:\s*10\s*$/.test(l)),
    ).map((s) => `${s.file}:${s.line}`);
    expect(bad).toEqual([]);
  });

  it("AC-G8NX8A.3: no workflow runs bun install itself", () => {
    const hits = WORKFLOW_FILES.flatMap((f) =>
      linesOf(f)
        .map((l, i) => ({ l, at: `${f}:${i + 1}` }))
        .filter(({ l }) => !isComment(l) && /\bbun install\b/.test(l))
        .map(({ at }) => at),
    );
    expect(hits).toEqual([]);
  });

  it("AC-G8NX8A.4: every action is pinned to a full commit SHA", () => {
    const unpinned = WORKFLOW_FILES.flatMap((f) =>
      linesOf(f)
        .map((l, i) => ({ l, at: `${f}:${i + 1}` }))
        .filter(({ l }) => !isComment(l))
        .map(({ l, at }) => ({ m: /^\s*(?:-\s+)?uses:\s*["']?([^\s"'#]+)/.exec(l), at }))
        .filter(({ m }) => m !== null && !(m[1] ?? "").startsWith("./"))
        .filter(({ m }) => !/@[0-9a-f]{40}$/.test(m?.[1] ?? ""))
        .map(({ m, at }) => `${at} ${m?.[1] ?? ""}`),
    );
    expect(unpinned).toEqual([]);
  });

  const hasActionlint = spawnSync("actionlint", ["-version"]).status === 0;
  it.skipIf(!hasActionlint)(
    "AC-G8NX8A.4: passes actionlint (skipped where actionlint is not installed)",
    () => {
      const r = spawnSync(
        "actionlint",
        WORKFLOW_FILES.map((f) => join(WORKFLOWS, f)),
        {
          cwd: REPO_ROOT,
          encoding: "utf8",
        },
      );
      expect(`${r.stdout}${r.stderr}`).toBe("");
      expect(r.status).toBe(0);
    },
  );
});
