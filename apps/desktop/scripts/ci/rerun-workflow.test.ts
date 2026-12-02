/**
 * FR G8NX8B: a CI job that never gets a runner turns the run red until someone reruns it.
 *
 * AC-G8NX8B.1: `.github/workflows/rerun-unacquired.yml` runs when a CI or Release run
 * completes, and its job runs only when that run's conclusion is failure or cancelled and
 * its attempt number is below 3.
 * AC-G8NX8B.3: the workflow grants nothing at the top level and its job only
 * `actions: write` and `checks: read`; it checks out only the default branch without
 * persisted credentials, installs no packages, passes event values to its script only
 * through environment variables, pins every action to a full commit SHA, and passes
 * actionlint.
 * AC-G8NX8B.5: the testing spec says what the workflow does, why it is safe for pull
 * requests from forks, and what can only be seen after it is on main.
 *
 * Line-based structural checks (no YAML library), in the style of pages-workflow.0f94cf.test.ts.
 */

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const REPO_ROOT = fileURLToPath(new URL("../../../../", import.meta.url));
const WORKFLOW = join(REPO_ROOT, ".github/workflows/rerun-unacquired.yml");
const TESTING_SPEC = join(REPO_ROOT, "specs/testing-spec.md");

const read = (p: string): string => (existsSync(p) ? readFileSync(p, "utf8") : "");
const src = (): string[] => read(WORKFLOW).split(/\r?\n/);

const indentOf = (line: string): number => line.length - line.trimStart().length;
const isComment = (line: string): boolean => line.trim().startsWith("#");
const noComments = (lines: string[]): string => lines.filter((l) => !isComment(l)).join("\n");
const unquote = (s: string): string => s.trim().replace(/^["']|["']$/g, "");
const norm = (s: string): string => s.replace(/\s+/g, "").replace(/"/g, "'");

/** The lines of the YAML block opened by the key on line `i` of `lines`. */
function blockAfter(lines: string[], i: number): string[] {
  const base = indentOf(lines[i] ?? "");
  const out: string[] = [];
  for (const line of lines.slice(i + 1)) {
    if (line.trim() !== "" && indentOf(line) <= base) break;
    out.push(line);
  }
  return out;
}

/** The first line index at `indent` matching `key:` within `lines`, or -1. */
function keyAt(lines: string[], key: string, indent: number): number {
  return lines.findIndex(
    (l) => !isComment(l) && indentOf(l) === indent && new RegExp(`^\\s*["']?${key}["']?:`).test(l),
  );
}

/** The inline value after `key:` on line i (comment stripped), or "". */
function inlineAt(lines: string[], i: number): string {
  return (lines[i] ?? "")
    .replace(/^\s*["']?[\w-]+["']?:\s*/, "")
    .replace(/\s+#.*$/, "")
    .trim();
}

/** The value of a key: inline text, or its block's non-comment lines joined. */
function valueOf(lines: string[], i: number): string {
  const inline = inlineAt(lines, i);
  if (inline !== "" && !/^[|>][-+]?$/.test(inline)) return inline;
  return blockAfter(lines, i)
    .filter((l) => !isComment(l))
    .join("\n");
}

/** A block-or-flow list: `[a, b]`, or `- a` lines. */
function listOf(lines: string[], i: number): string[] {
  const inline = inlineAt(lines, i);
  if (inline.startsWith("["))
    return inline
      .replace(/[[\]]/g, "")
      .split(",")
      .map(unquote)
      .filter((s) => s !== "");
  if (inline !== "") return [unquote(inline)];
  return blockAfter(lines, i)
    .filter((l) => !isComment(l))
    .map((l) => /^\s*-\s*(.+?)\s*$/.exec(l)?.[1])
    .filter((v): v is string => v !== undefined)
    .map(unquote);
}

/** The `key: value` pairs of a flat mapping block, comments dropped. */
function mapping(block: string[]): Record<string, string> {
  const out: Record<string, string> = {};
  for (const l of block) {
    if (isComment(l) || l.trim() === "") continue;
    const m = /^\s*([\w-]+):\s*(.*?)\s*(?:#.*)?$/.exec(l);
    if (m) out[m[1] ?? ""] = unquote(m[2] ?? "");
  }
  return out;
}

/** The single job's lines (the workflow is expected to have exactly one job). */
function jobLines(): string[] {
  const lines = src();
  const at = keyAt(lines, "jobs", 0);
  if (at < 0) return [];
  const body = blockAfter(lines, at);
  const keyed = body.filter((l) => /^\s+[\w-]+:\s*$/.test(l) && !isComment(l));
  if (keyed.length === 0) return [];
  const ind = Math.min(...keyed.map(indentOf));
  const first = body.findIndex((l) => indentOf(l) === ind && /^\s+[\w-]+:\s*$/.test(l));
  return blockAfter(body, first);
}

const jobIndent = (job: string[]): number => {
  const keyed = job.filter((l) => l.trim() !== "" && !isComment(l));
  return keyed.length === 0 ? 0 : Math.min(...keyed.map(indentOf));
};

/** The steps of the job, each as its lines (starting with the `- ` line). */
function steps(job: string[]): string[][] {
  const at = keyAt(job, "steps", jobIndent(job));
  if (at < 0) return [];
  const block = blockAfter(job, at);
  const starts = block
    .map((l, i) => ({ l, i }))
    .filter(({ l }) => /^\s*-\s/.test(l) && !isComment(l));
  if (starts.length === 0) return [];
  const ind = Math.min(...starts.map(({ l }) => indentOf(l)));
  const tops = starts.filter(({ l }) => indentOf(l) === ind).map(({ i }) => i);
  return tops.map((s, k) => block.slice(s, tops[k + 1] ?? block.length));
}

/** A step's own keys, with the leading `- ` turned into indentation. */
const stepKeys = (step: string[]): string[] =>
  step.map((l, k) => (k === 0 ? l.replace(/^(\s*)-\s/, "$1  ") : l));

/** The script text of every `run:` key in the file. */
function runScripts(lines: string[]): string[] {
  const out: string[] = [];
  lines.forEach((l, i) => {
    if (isComment(l)) return;
    const m = /^(\s*)(?:-\s+)?run:/.exec(l);
    if (!m) return;
    const inline = l.replace(/^\s*(?:-\s+)?run:\s*/, "").trim();
    if (inline !== "" && !/^[|>][-+]?$/.test(inline)) out.push(inline);
    else {
      const base = indentOf(l) + (/^\s*-\s/.test(l) ? 2 : 0);
      const body: string[] = [];
      for (const next of lines.slice(i + 1)) {
        if (next.trim() !== "" && indentOf(next) <= base) break;
        body.push(next);
      }
      out.push(body.join("\n"));
    }
  });
  return out;
}

const checkoutStep = (): string[] =>
  steps(jobLines()).find((s) => s.some((l) => /uses:\s*actions\/checkout@/.test(l))) ?? [];

const runStep = (): string[] =>
  steps(jobLines()).find((s) =>
    s.some(
      (l) => !isComment(l) && /bun\s+apps\/desktop\/scripts\/ci\/rerun-unacquired\.ts/.test(l),
    ),
  ) ?? [];

describe("the rerun workflow's trigger (AC-G8NX8B.1)", () => {
  it("exists", () => {
    expect(read(WORKFLOW), ".github/workflows/rerun-unacquired.yml is missing").not.toBe("");
  });

  it("runs on workflow_run of exactly the CI and Release workflows", () => {
    const lines = src();
    const wr = lines.findIndex((l) => !isComment(l) && /^\s+workflow_run:\s*$/.test(l));
    expect(wr, "no `workflow_run:` trigger").toBeGreaterThanOrEqual(0);
    const block = blockAfter(lines, wr);
    const wfAt = block.findIndex((l) => /^\s*workflows:/.test(l) && !isComment(l));
    expect(wfAt, "no `workflows:` under workflow_run").toBeGreaterThanOrEqual(0);
    expect(listOf(block, wfAt).sort()).toEqual(["CI", "Release"]);
  });

  it("names workflows that exist under those names", () => {
    const names = ["ci.yml", "release.yml"].map(
      (f) =>
        /^name:\s*(.+)$/m.exec(read(join(REPO_ROOT, ".github/workflows", f)))?.[1]?.trim() ?? "",
    );
    expect(names.map(unquote)).toEqual(["CI", "Release"]);
  });

  it("fires only on completed", () => {
    const lines = src();
    const wr = lines.findIndex((l) => !isComment(l) && /^\s+workflow_run:\s*$/.test(l));
    const block = wr < 0 ? [] : blockAfter(lines, wr);
    const tAt = block.findIndex((l) => /^\s*types:/.test(l) && !isComment(l));
    expect(tAt, "no `types:` under workflow_run").toBeGreaterThanOrEqual(0);
    expect(listOf(block, tAt)).toEqual(["completed"]);
  });

  it("has no other trigger", () => {
    const lines = src();
    const onAt = lines.findIndex((l) => /^["']?on["']?:\s*$/.test(l));
    expect(onAt, "no top-level `on:` block").toBeGreaterThanOrEqual(0);
    const block = blockAfter(lines, onAt).filter((l) => l.trim() !== "" && !isComment(l));
    const ind = Math.min(...block.map(indentOf));
    const events = block
      .filter((l) => indentOf(l) === ind)
      .map((l) => l.trim().replace(/:.*$/, ""));
    expect(events).toEqual(["workflow_run"]);
  });

  it("runs its job only on a failed or cancelled run below attempt 3", () => {
    const job = jobLines();
    const at = keyAt(job, "if", jobIndent(job));
    expect(at, "the job has no `if:`").toBeGreaterThanOrEqual(0);
    const cond = norm(valueOf(job, at));
    expect(cond).toContain("github.event.workflow_run.conclusion=='failure'");
    expect(cond).toContain("github.event.workflow_run.conclusion=='cancelled'");
    expect(cond).toContain("github.event.workflow_run.run_attempt<3");
    expect(cond).not.toMatch(/conclusion=='(success|skipped|neutral|timed_out|action_required)'/);
  });

  it("has exactly one job", () => {
    const lines = src();
    const at = keyAt(lines, "jobs", 0);
    const body = at < 0 ? [] : blockAfter(lines, at);
    const keyed = body.filter((l) => /^\s+[\w-]+:\s*$/.test(l) && !isComment(l));
    const ind = keyed.length === 0 ? -1 : Math.min(...keyed.map(indentOf));
    expect(keyed.filter((l) => indentOf(l) === ind)).toHaveLength(1);
  });
});

describe("the rerun workflow is locked down (AC-G8NX8B.3)", () => {
  it("grants nothing at the top level", () => {
    const lines = src();
    const at = keyAt(lines, "permissions", 0);
    expect(at, "no top-level `permissions:`").toBeGreaterThanOrEqual(0);
    expect(inlineAt(lines, at)).toBe("{}");
  });

  it("gives its job only actions: write and checks: read", () => {
    const job = jobLines();
    const at = keyAt(job, "permissions", jobIndent(job));
    expect(at, "the job has no `permissions:` block").toBeGreaterThanOrEqual(0);
    expect(mapping(blockAfter(job, at))).toEqual({ actions: "write", checks: "read" });
  });

  it("checks out without persisted credentials", () => {
    const step = stepKeys(checkoutStep());
    expect(step.length, "no actions/checkout step").toBeGreaterThan(0);
    const w = step.findIndex((l) => /^\s*with:\s*$/.test(l));
    expect(w, "the checkout step has no `with:`").toBeGreaterThanOrEqual(0);
    expect(mapping(blockAfter(step, w))["persist-credentials"]).toBe("false");
  });

  it("checks out the default branch: no ref, repository or token taken from the run", () => {
    const step = stepKeys(checkoutStep());
    expect(step.length, "no actions/checkout step").toBeGreaterThan(0);
    const w = step.findIndex((l) => /^\s*with:\s*$/.test(l));
    const inputs = w < 0 ? {} : mapping(blockAfter(step, w));
    expect(Object.keys(inputs)).not.toContain("ref");
    expect(Object.keys(inputs)).not.toContain("repository");
  });

  it("never names the triggering run's head commit, branch, repository or pull requests", () => {
    const text = noComments(src());
    expect(text).not.toBe("");
    expect(text).not.toMatch(/head_sha|head_branch|head_repository|pull_requests/);
  });

  it("installs no packages", () => {
    const text = noComments(src());
    expect(text).not.toBe("");
    expect(text).not.toMatch(
      /bun\s+(install|i|add)\b|\bnpm\b|\bnpx\b|\bbunx\b|js-install\.sh|yarn|pnpm/,
    );
  });

  it("runs the rerun script with Bun", () => {
    expect(
      runStep().length,
      "no step runs bun apps/desktop/scripts/ci/rerun-unacquired.ts",
    ).toBeGreaterThan(0);
  });

  it("puts no ${{ }} expression inside any run script", () => {
    const scripts = runScripts(src());
    expect(scripts.length, "no run: scripts found").toBeGreaterThan(0);
    expect(scripts.filter((s) => s.includes("${{"))).toEqual([]);
  });

  it("hands the run id, attempt and token to the script through env", () => {
    const step = stepKeys(runStep());
    const e = step.findIndex((l) => /^\s*env:\s*$/.test(l));
    expect(e, "the rerun step has no `env:`").toBeGreaterThanOrEqual(0);
    const env = Object.fromEntries(
      Object.entries(mapping(blockAfter(step, e))).map(([k, v]) => [k, norm(v)]),
    );
    expect(env.RUN_ID).toBe("${{github.event.workflow_run.id}}");
    expect(env.RUN_ATTEMPT).toBe("${{github.event.workflow_run.run_attempt}}");
    expect(env.GITHUB_TOKEN).toMatch(/^\$\{\{(github\.token|secrets\.GITHUB_TOKEN)\}\}$/);
  });

  it("pins every action to a full commit SHA", () => {
    const uses = src()
      .filter((l) => !isComment(l))
      .map((l) => /uses:\s*([^\s#]+)/.exec(l)?.[1])
      .filter((v): v is string => v !== undefined);
    expect(uses.length, "no `uses:` lines").toBeGreaterThan(0);
    expect(uses.filter((u) => !/@[0-9a-f]{40}$/.test(u))).toEqual([]);
  });

  const hasActionlint = spawnSync("actionlint", ["-version"]).status === 0;
  it.skipIf(!hasActionlint)("passes actionlint (skipped: actionlint not installed)", () => {
    expect(existsSync(WORKFLOW), "workflow missing").toBe(true);
    const r = spawnSync("actionlint", [WORKFLOW], { cwd: REPO_ROOT, encoding: "utf8" });
    expect(r.status, `${r.stdout}${r.stderr}`).toBe(0);
  });
});

describe("the testing spec documents the rerun workflow (AC-G8NX8B.5)", () => {
  const spec = (): string => read(TESTING_SPEC);
  /** The paragraph(s) around the first mention of the workflow. */
  const section = (): string => {
    const text = spec();
    const at = text.indexOf("rerun-unacquired");
    return at < 0 ? "" : text.slice(Math.max(0, at - 1500), at + 2500);
  };

  it("names the rerun-unacquired workflow", () => {
    expect(spec()).toContain("rerun-unacquired");
  });

  it("says what it does: reruns jobs that never got a runner", () => {
    expect(section()).toMatch(/rerun/i);
    expect(section()).toMatch(/not acquired|never (got|get|gets) a runner|no runner/i);
  });

  it("says why it is safe for pull requests from forks", () => {
    expect(section()).toMatch(/fork/i);
  });

  it("says the live rerun is only seen once the workflow is on main", () => {
    expect(section()).toMatch(/\bon main\b|after (the )?merge|merged to main|default branch/i);
  });
});
