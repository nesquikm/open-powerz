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
 * named `JS install` with a step time limit (12 minutes since FR 04Y21Q); no workflow runs
 * `bun install` itself.
 * AC-G8NX8A.4: the script runs against a stand-in `bun`; the workflows keep every action
 * pinned to a full commit SHA and pass actionlint.
 *
 * The script's delays come from JS_INSTALL_DELAY (the base delay in seconds, default 10,
 * doubled each try); the tests set it to 0 so nothing waits. The default-delay test leaves
 * it unset and puts a stand-in `sleep` first on PATH that logs its argument instead of
 * waiting, so the 10 s and 20 s waits are checked without the 30 s.
 *
 * FR 04Y21Q: a stalled try used up the whole step and the retry never ran.
 *
 * AC-04Y21Q.1: every `bun install` try gets BUN_CONFIG_HTTP_IDLE_TIMEOUT (default 30,
 * overridable from the environment).
 * AC-04Y21Q.2: a try still running after JS_INSTALL_TRY_LIMIT seconds (default 180) is
 * killed (TERM, then KILL; taskkill on Windows), a warning names the try and the limit,
 * and the next try runs after the usual cache clear and wait.
 * AC-04Y21Q.3: a try inside the limit is never killed; no watchdog outlives the script.
 * AC-04Y21Q.4: every JS install step has timeout-minutes: 12, and the script's defaults
 * (3 tries at the per-try limit plus the 10 s and 20 s waits) leave a minute to spare.
 *
 * The hang tests run the script in its own process group (spawn, detached) so a leftover
 * process is visible with `pgrep -g` and the whole group is killed when a run overruns.
 *
 * Line-based workflow checks (no YAML library), in the style of ciShards.test.ts.
 */

import { spawn, spawnSync } from "node:child_process";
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

/** A stand-in `bun`: logs each call's argv (and, per install, BUN_CONFIG_HTTP_IDLE_TIMEOUT
 * or "unset"), fails the first FAKE_BUN_FAILS installs, or reports the frozen-lockfile
 * mismatch when FAKE_BUN_FROZEN=1. The first FAKE_BUN_HANGS installs hang (they become a
 * long /bin/sleep); with FAKE_BUN_STUBBORN=1 a hung install also ignores SIGTERM. An
 * install that takes FAKE_BUN_SECONDS seconds before succeeding is a slow, healthy try. */
const FAKE_BUN = `#!/usr/bin/env bash
dir="$(cd "$(dirname "$0")" && pwd)"
echo "$*" >> "$dir/calls.log"
if [ "$1" = "install" ]; then
  echo "\${BUN_CONFIG_HTTP_IDLE_TIMEOUT-unset}" >> "$dir/idle.log"
  n=$(cat "$dir/count" 2>/dev/null || echo 0)
  n=$((n + 1))
  echo "$n" > "$dir/count"
  if [ "$n" -le "\${FAKE_BUN_HANGS:-0}" ]; then
    echo "hung install $n" >> "$dir/hangs.log"
    if [ "\${FAKE_BUN_STUBBORN:-0}" = "1" ]; then
      trap '' TERM
      while :; do /bin/sleep 1; done
    fi
    exec /bin/sleep 600
  fi
  if [ -n "\${FAKE_BUN_SECONDS:-}" ]; then
    /bin/sleep "\${FAKE_BUN_SECONDS}"
  fi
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

  // -------------------------------------------------------------------------------------
  // FR 04Y21Q: idle timeout and the per-try limit

  it("AC-04Y21Q.1: exports BUN_CONFIG_HTTP_IDLE_TIMEOUT=30 to every try by default", () => {
    const r = run({ FAKE_BUN_FAILS: "2", BUN_CONFIG_HTTP_IDLE_TIMEOUT: undefined });
    expect(r.status).toBe(0);
    expect(readLog("idle.log")).toEqual(["30", "30", "30"]);
  });

  it("AC-04Y21Q.1: an idle timeout from the environment overrides the default on every try", () => {
    const r = run({ FAKE_BUN_FAILS: "2", BUN_CONFIG_HTTP_IDLE_TIMEOUT: "45" });
    expect(r.status).toBe(0);
    expect(readLog("idle.log")).toEqual(["45", "45", "45"]);
  });

  type GroupRun = Run & { leftovers: string[]; elapsedMs: number };

  /** Runs the script in its own process group; after it exits, lists whatever is still
   * alive in that group (polled for up to `graceMs`). A run past `timeoutMs` gets the whole
   * group killed and comes back with status null. */
  async function runInGroup(
    env: Record<string, string | undefined>,
    timeoutMs: number,
    graceMs = 1500,
  ): Promise<GroupRun> {
    const merged: Record<string, string | undefined> = {
      ...process.env,
      PATH: `${bin}${delimiter}${process.env.PATH ?? ""}`,
      JS_INSTALL_DELAY: "0",
      ...env,
    };
    for (const k of Object.keys(merged)) if (merged[k] === undefined) delete merged[k];
    const started = Date.now();
    const child = spawn("bash", [SCRIPT], {
      cwd: work,
      env: merged as NodeJS.ProcessEnv,
      detached: true,
      stdio: ["ignore", "pipe", "pipe"],
    });
    const pgid = child.pid ?? -1;
    let out = "";
    child.stdout.on("data", (d: Buffer) => (out += d.toString()));
    child.stderr.on("data", (d: Buffer) => (out += d.toString()));
    const killGroup = () => {
      try {
        process.kill(-pgid, "SIGKILL");
      } catch {
        // the group is already gone
      }
    };
    const status = await new Promise<number | null>((resolve) => {
      const timer = setTimeout(() => {
        killGroup();
        resolve(null);
      }, timeoutMs);
      child.on("exit", (code) => {
        clearTimeout(timer);
        resolve(code);
      });
    });
    const elapsedMs = Date.now() - started;
    const alive = (): string[] => {
      const p = spawnSync("pgrep", ["-g", String(pgid)], { encoding: "utf8" });
      return (p.stdout ?? "").split("\n").filter((l) => l.trim() !== "");
    };
    let leftovers = alive();
    const until = Date.now() + graceMs;
    while (leftovers.length > 0 && Date.now() < until) {
      await new Promise((res) => setTimeout(res, 100));
      leftovers = alive();
    }
    const ps =
      leftovers.length > 0
        ? spawnSync("ps", ["-o", "pid=,command=", "-g", String(pgid)], { encoding: "utf8" }).stdout
        : "";
    killGroup();
    return {
      status,
      out,
      calls: readLog("calls.log"),
      sleeps: readLog("sleeps.log"),
      leftovers: leftovers.length > 0 ? [ps || leftovers.join(" ")] : [],
      elapsedMs,
    };
  }

  const warnings = (out: string): string[] =>
    out.split("\n").filter((l) => l.startsWith("::warning::"));

  it("AC-04Y21Q.2: a try that hangs past JS_INSTALL_TRY_LIMIT is killed and try 2 succeeds", async () => {
    const r = await runInGroup({ FAKE_BUN_HANGS: "1", JS_INSTALL_TRY_LIMIT: "2" }, 15_000);
    expect(r.status).toBe(0);
    expect(installs(r.calls)).toHaveLength(2);
  }, 30_000);

  it("AC-04Y21Q.2: a killed try is followed by the cache clear and the usual 10 s wait", async () => {
    const r = await runInGroup(
      { FAKE_BUN_HANGS: "1", JS_INSTALL_TRY_LIMIT: "2", JS_INSTALL_DELAY: undefined },
      15_000,
    );
    expect(r.status).toBe(0);
    expect(r.calls).toEqual([
      "install --frozen-lockfile",
      "pm cache rm",
      "install --frozen-lockfile",
    ]);
    expect(r.sleeps.map((s) => s.replace(/s$/, ""))).toEqual(["10"]);
  }, 30_000);

  it("AC-04Y21Q.2: warns with the try number and the limit when a try is killed", async () => {
    const r = await runInGroup(
      { FAKE_BUN_HANGS: "1", JS_INSTALL_TRY_LIMIT: "2", JS_INSTALL_DELAY: undefined },
      15_000,
    );
    const killed = warnings(r.out).filter((w) => /\b2\s*s\b/.test(w));
    expect(killed, r.out).toHaveLength(1);
    expect(killed[0]).toMatch(/\btry 1\b/);
  }, 30_000);

  it("AC-04Y21Q.2: a try that ignores SIGTERM is killed with SIGKILL and try 2 succeeds", async () => {
    const r = await runInGroup(
      { FAKE_BUN_HANGS: "1", FAKE_BUN_STUBBORN: "1", JS_INSTALL_TRY_LIMIT: "2" },
      20_000,
    );
    expect(r.status).toBe(0);
    expect(installs(r.calls)).toHaveLength(2);
  }, 30_000);

  it("AC-04Y21Q.2: a killed try leaves no process behind once the script exits", async () => {
    const r = await runInGroup({ FAKE_BUN_HANGS: "1", JS_INSTALL_TRY_LIMIT: "2" }, 15_000);
    expect(r.status).toBe(0);
    expect(r.leftovers).toEqual([]);
  }, 30_000);

  it("AC-04Y21Q.2: the script kills a try with taskkill on Windows", () => {
    const text = readFileSync(SCRIPT, "utf8")
      .split("\n")
      .filter((l) => !l.trim().startsWith("#"))
      .join("\n");
    expect(text).toMatch(/\btaskkill\b/);
  });

  it("AC-04Y21Q.3: a slow try that finishes inside the limit is not killed", async () => {
    const r = await runInGroup({ FAKE_BUN_SECONDS: "1", JS_INSTALL_TRY_LIMIT: "4" }, 15_000);
    expect(r.status).toBe(0);
    expect(installs(r.calls)).toHaveLength(1);
    expect(warnings(r.out)).toEqual([]);
  }, 30_000);

  it("AC-04Y21Q.3: no watchdog outlives a script whose try succeeds well inside the limit", async () => {
    const r = await runInGroup({ JS_INSTALL_TRY_LIMIT: "60" }, 15_000, 500);
    expect(r.status).toBe(0);
    expect(r.leftovers).toEqual([]);
    expect(r.elapsedMs).toBeLessThan(10_000);
  }, 30_000);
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

  // FR 04Y21Q (AC .4) raised the step limit from 10 to 12 minutes.
  it("AC-04Y21Q.4: every JS install step has timeout-minutes: 12", () => {
    const bad = JS_INSTALL_STEPS.filter(
      (s) => !s.body.some((l) => /^\s*timeout-minutes:\s*12\s*$/.test(l)),
    ).map((s) => `${s.file}:${s.line}`);
    expect(bad).toEqual([]);
  });

  it("AC-04Y21Q.4: 3 tries at the default per-try limit plus the waits leave a minute of 12", () => {
    const text = readFileSync(SCRIPT, "utf8");
    const num = (re: RegExp, what: string): number => {
      const m = re.exec(text);
      expect(m, `the script sets ${what}`).not.toBeNull();
      return Number(m?.[1]);
    };
    const tries = num(/^\s*TRIES=(\d+)\s*$/m, "TRIES");
    const limit = num(/\$\{JS_INSTALL_TRY_LIMIT:-(\d+)\}/, "a JS_INSTALL_TRY_LIMIT default");
    const delay = num(/\$\{JS_INSTALL_DELAY:-(\d+)\}/, "a JS_INSTALL_DELAY default");
    let waits = 0;
    for (let k = 0; k < tries - 1; k++) waits += delay * 2 ** k;
    const worstSeconds = tries * limit + waits;
    expect(worstSeconds).toBeLessThanOrEqual(12 * 60 - 60);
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
