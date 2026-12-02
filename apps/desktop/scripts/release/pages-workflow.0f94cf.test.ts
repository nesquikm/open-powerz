/**
 * FR 0F94CF: the release's Pages deploy could not find the artifact it had just uploaded.
 *
 * AC-0F94CF.1: pages-deploy.yml builds and uploads the site in one job and deploys it in
 * another job that needs the first; no job both uploads the Pages artifact and deploys it.
 * AC-0F94CF.2: the artifact name carries the run attempt, the build job publishes it as an
 * output, and the deploy step takes `artifact_name` from that output.
 * AC-0F94CF.3: only the deploy job has `pages: write`, `id-token: write`, the
 * `github-pages` environment and the `pages` concurrency group; the build job has
 * `contents: read` only.
 * AC-0F94CF.4: both callers still call the same shared workflow with the same
 * permissions, the PR dry run still skips the deploy, every action is SHA-pinned, and
 * actionlint passes.
 *
 * Line-based structural checks (no YAML library), in the style of pages-workflow.test.ts.
 */

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const REPO_ROOT = fileURLToPath(new URL("../../../../", import.meta.url));
const WORKFLOWS = join(REPO_ROOT, ".github/workflows");
const SHARED = "pages-deploy.yml";

const read = (name: string): string => {
  const p = join(WORKFLOWS, name);
  return existsSync(p) ? readFileSync(p, "utf8") : "";
};
const linesOf = (name: string): string[] => read(name).split(/\r?\n/);

const indentOf = (line: string): number => line.length - line.trimStart().length;
const isComment = (line: string): boolean => line.trim().startsWith("#");
const noComments = (src: string[]): string => src.filter((l) => !isComment(l)).join("\n");
const unquote = (s: string): string => s.trim().replace(/^["']|["']$/g, "");

/** The lines of the YAML block opened by the key on line `i` of `src`. */
function blockAfter(src: string[], i: number): string[] {
  const base = indentOf(src[i] ?? "");
  const out: string[] = [];
  for (const line of src.slice(i + 1)) {
    if (line.trim() !== "" && indentOf(line) <= base) break;
    out.push(line);
  }
  return out;
}

/** The block of the top-level key `key:`, or []. */
function topBlock(src: string[], key: string): string[] {
  const at = src.findIndex((l) => new RegExp(`^["']?${key}["']?:\\s*$`).test(l));
  return at < 0 ? [] : blockAfter(src, at);
}

type Job = { id: string; lines: string[] };

/** The jobs as { id, lines }. */
function jobs(src: string[]): Job[] {
  const body = topBlock(src, "jobs");
  const keyed = body.filter((l) => /^\s+[\w-]+:\s*$/.test(l) && !isComment(l));
  if (keyed.length === 0) return [];
  const jobIndent = Math.min(...keyed.map(indentOf));
  const out: Job[] = [];
  body.forEach((l, k) => {
    const m = /^\s+([\w-]+):\s*$/.exec(l);
    if (m && indentOf(l) === jobIndent) out.push({ id: m[1] ?? "", lines: blockAfter(body, k) });
  });
  return out;
}

/** The direct child block `key:` of a job (at the job's first key indent), or []. */
function jobKeyBlock(jobLines: string[], key: string): string[] {
  const keyed = jobLines.filter((l) => l.trim() !== "" && !isComment(l));
  if (keyed.length === 0) return [];
  const ind = Math.min(...keyed.map(indentOf));
  const at = jobLines.findIndex(
    (l) => indentOf(l) === ind && new RegExp(`^\\s*${key}:\\s*$`).test(l),
  );
  return at < 0 ? [] : blockAfter(jobLines, at);
}

/** The inline value of a direct job key (`key: value`), or null. */
function jobKeyInline(jobLines: string[], key: string, raw = false): string | null {
  const keyed = jobLines.filter((l) => l.trim() !== "" && !isComment(l));
  if (keyed.length === 0) return null;
  const ind = Math.min(...keyed.map(indentOf));
  const line = jobLines.find(
    (l) => indentOf(l) === ind && new RegExp(`^\\s*${key}:\\s*\\S`).test(l),
  );
  if (!line) return null;
  const value = line.replace(new RegExp(`^\\s*${key}:\\s*`), "");
  return raw ? value.trim() : unquote(value);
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

/** The steps of a job, each as its lines (starting with the `- ` line). */
function steps(jobLines: string[]): string[][] {
  const block = jobKeyBlock(jobLines, "steps");
  const starts = block
    .map((l, i) => ({ l, i }))
    .filter(({ l }) => /^\s*-\s/.test(l) && !isComment(l));
  if (starts.length === 0) return [];
  const ind = Math.min(...starts.map(({ l }) => indentOf(l)));
  const tops = starts.filter(({ l }) => indentOf(l) === ind).map(({ i }) => i);
  return tops.map((s, k) => block.slice(s, tops[k + 1] ?? block.length));
}

const stepUses = (step: string[], action: string): boolean =>
  step.some((l) => !isComment(l) && new RegExp(`uses:\\s*${action}@`).test(l));

/** The `with:` inputs of a step. */
function withOf(step: string[]): Record<string, string> {
  const at = step.findIndex((l) => /^\s*with:\s*$/.test(l));
  return at < 0 ? {} : mapping(blockAfter(step, at));
}

const uploads = (j: Job): boolean =>
  steps(j.lines).some((s) => stepUses(s, "actions/upload-pages-artifact"));
const deploys = (j: Job): boolean =>
  steps(j.lines).some((s) => stepUses(s, "actions/deploy-pages"));

/** The jobs a job needs (`needs: x`, `needs: [x, y]` or a list block). */
function needsOf(jobLines: string[]): string[] {
  const inline = jobKeyInline(jobLines, "needs");
  if (inline !== null)
    return inline
      .replace(/[[\]]/g, "")
      .split(",")
      .map((s) => s.trim())
      .filter((s) => s !== "");
  return jobKeyBlock(jobLines, "needs")
    .map((l) => /^\s*-\s*([\w-]+)/.exec(l)?.[1])
    .filter((v): v is string => v !== undefined);
}

/** The concurrency group of a job (inline or `group:`), or null. */
function concurrencyOf(jobLines: string[]): string | null {
  const inline = jobKeyInline(jobLines, "concurrency");
  if (inline !== null) return inline;
  const g = mapping(jobKeyBlock(jobLines, "concurrency")).group;
  return g ?? null;
}

/** The environment name of a job (inline or `name:`), or null. */
function environmentOf(jobLines: string[]): string | null {
  const inline = jobKeyInline(jobLines, "environment");
  if (inline !== null) return inline;
  const n = mapping(jobKeyBlock(jobLines, "environment")).name;
  return n ?? null;
}

const sharedJobs = (): Job[] => jobs(linesOf(SHARED));
const buildJob = (): Job | undefined => sharedJobs().find((j) => uploads(j) && !deploys(j));
const deployJob = (): Job | undefined => sharedJobs().find((j) => deploys(j) && !uploads(j));

const uploadStep = (): string[] =>
  steps(buildJob()?.lines ?? []).find((s) => stepUses(s, "actions/upload-pages-artifact")) ?? [];
const deployStep = (): string[] =>
  steps(deployJob()?.lines ?? []).find((s) => stepUses(s, "actions/deploy-pages")) ?? [];

const norm = (s: string): string => s.replace(/\s+/g, "");

describe("the shared Pages workflow splits build and deploy (AC-0F94CF.1)", () => {
  it("Regression: no job both uploads the Pages artifact and deploys it", () => {
    const both = sharedJobs()
      .filter((j) => uploads(j) && deploys(j))
      .map((j) => j.id);
    expect(read(SHARED), `${SHARED} is missing`).not.toBe("");
    expect(both).toEqual([]);
  });

  it("has a job that builds the site and uploads it without deploying", () => {
    const j = buildJob();
    expect(j, "no job uploads the Pages artifact without also deploying it").toBeDefined();
    expect(noComments(j?.lines ?? [])).toMatch(/build:pages/);
  });

  it("deploys in a separate job that needs the build job", () => {
    const b = buildJob();
    const d = deployJob();
    expect(d, "no job deploys without also uploading").toBeDefined();
    expect(b, "no build-only job").toBeDefined();
    expect(d?.id).not.toBe(b?.id);
    expect(needsOf(d?.lines ?? [])).toContain(b?.id);
  });
});

describe("the Pages artifact is named per run attempt (AC-0F94CF.2)", () => {
  it("names the uploaded artifact after the run attempt", () => {
    const name = withOf(uploadStep()).name ?? "";
    expect(name, "upload-pages-artifact has no `name:` input").not.toBe("");
    expect(name).toMatch(/\$\{\{\s*github\.run_attempt\s*\}\}/);
  });

  it("publishes the artifact name as a build-job output", () => {
    const outs = mapping(jobKeyBlock(buildJob()?.lines ?? [], "outputs"));
    const upName = withOf(uploadStep()).name ?? "";
    expect(upName, "upload-pages-artifact has no `name:` input").not.toBe("");
    const matching = Object.entries(outs).filter(([, v]) => {
      if (norm(v) === norm(upName)) return true;
      // An output read from a step output that is itself built from the run attempt.
      const m = /steps\.([\w-]+)\.outputs\.[\w-]+/.exec(v);
      if (!m) return false;
      const src = steps(buildJob()?.lines ?? []).find((s) =>
        s.some((l) => new RegExp(`^\\s*-?\\s*id:\\s*["']?${m[1]}["']?\\s*$`).test(l)),
      );
      return src !== undefined && /github\.run_attempt/.test(noComments(src));
    });
    expect(
      matching.map(([k]) => k),
      `build job outputs: ${JSON.stringify(outs)}`,
    ).toHaveLength(1);
  });

  it("deploys the artifact named by the build job's output", () => {
    const b = buildJob();
    const outs = mapping(jobKeyBlock(b?.lines ?? [], "outputs"));
    const artifact = withOf(deployStep()).artifact_name ?? "";
    const m = /^\$\{\{\s*needs\.([\w-]+)\.outputs\.([\w-]+)\s*\}\}$/.exec(artifact);
    expect(m, `deploy-pages artifact_name is "${artifact}"`).not.toBeNull();
    expect(m?.[1]).toBe(b?.id);
    expect(Object.keys(outs)).toContain(m?.[2]);
  });
});

describe("only the deploy job holds the Pages rights (AC-0F94CF.3)", () => {
  it("gives the deploy job pages: write and id-token: write", () => {
    const perms = mapping(jobKeyBlock(deployJob()?.lines ?? [], "permissions"));
    expect(perms.pages).toBe("write");
    expect(perms["id-token"]).toBe("write");
  });

  it("puts the deploy job in the github-pages environment", () => {
    expect(environmentOf(deployJob()?.lines ?? [])).toBe("github-pages");
  });

  it("puts the deploy job in the pages concurrency group", () => {
    expect(concurrencyOf(deployJob()?.lines ?? [])).toBe("pages");
  });

  it("gives the build job contents: read and nothing else", () => {
    const b = buildJob();
    expect(b, "no build-only job").toBeDefined();
    expect(mapping(jobKeyBlock(b?.lines ?? [], "permissions"))).toEqual({ contents: "read" });
  });

  it("keeps the environment and concurrency group off the build job", () => {
    const b = buildJob();
    expect(b, "no build-only job").toBeDefined();
    expect(environmentOf(b?.lines ?? [])).toBeNull();
    expect(concurrencyOf(b?.lines ?? [])).toBeNull();
  });

  it("keeps the shared workflow's top-level permissions read-only", () => {
    expect(mapping(topBlock(linesOf(SHARED), "permissions"))).toEqual({ contents: "read" });
  });
});

describe("the callers are unchanged (AC-0F94CF.4)", () => {
  const callerPerms = { contents: "read", pages: "write", "id-token": "write" };
  const releasePages = () => jobs(linesOf("release.yml")).find((j) => j.id === "pages");
  const manualPages = () => jobs(linesOf("pages.yml")).find((j) => j.id === "pages");

  it("the release's pages job calls the shared workflow with the same permissions", () => {
    const j = releasePages();
    expect(jobKeyInline(j?.lines ?? [], "uses")).toBe(`./.github/workflows/${SHARED}`);
    expect(mapping(jobKeyBlock(j?.lines ?? [], "permissions"))).toEqual(callerPerms);
  });

  it("the manual Pages workflow calls the shared workflow with the same permissions", () => {
    const j = manualPages();
    expect(jobKeyInline(j?.lines ?? [], "uses")).toBe(`./.github/workflows/${SHARED}`);
    expect(mapping(jobKeyBlock(j?.lines ?? [], "permissions"))).toEqual(callerPerms);
  });

  it("the PR dry run still skips the release's pages job", () => {
    expect(jobKeyInline(releasePages()?.lines ?? [], "if", true)).toMatch(
      /github\.event_name\s*!=\s*'pull_request'/,
    );
  });

  it("pins every remote action of the shared workflow to a full commit SHA", () => {
    const uses = linesOf(SHARED).filter((l) => /^\s*-?\s*uses:/.test(l) && !isComment(l));
    const offenders = uses.filter(
      (l) => !/uses:\s*[\w.-]+\/[\w./-]+@[0-9a-f]{40}\s+#\s+\S/.test(l),
    );
    expect(uses.length).toBeGreaterThan(0);
    expect(offenders).toEqual([]);
  });

  const actionlint = (() => {
    try {
      execFileSync("actionlint", ["-version"], { stdio: "pipe" });
      return true;
    } catch {
      return false;
    }
  })();

  it.skipIf(!actionlint)("passes actionlint (actionlint not installed: skipped)", () => {
    const paths = ["release.yml", "pages.yml", SHARED].map((f) => join(WORKFLOWS, f));
    let out = "";
    try {
      execFileSync("actionlint", paths, { cwd: REPO_ROOT, stdio: "pipe" });
    } catch (e) {
      out = String((e as { stdout?: Buffer }).stdout ?? e);
    }
    expect(out).toBe("");
  });
});
