/**
 * FR G8NX8B: a CI job that never gets a runner turns the run red until someone reruns it.
 *
 * AC-G8NX8B.2: the script reruns the run's failed jobs only when the run has at least one
 * failed, cancelled or timed-out job and every one of them has no runner, no steps and a
 * failure annotation that begins "The job was not acquired by Runner"; otherwise it reruns
 * nothing. Before the rerun it checks that the run is still on the same attempt and
 * completed. Either way it writes its decision and reason to the job summary.
 * AC-G8NX8B.4: the decision runs against job and annotation data saved from GitHub's API
 * (fixtures/run-<id>-attempt-<n>.json).
 *
 * `main()` runs against a fake fetch that serves those fixtures and records every call.
 */

import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import {
  type Annotation,
  decide,
  type Job,
  main,
  MAX_ATTEMPT,
  NOT_ACQUIRED,
  unacquiredCandidates,
} from "./rerun-unacquired";

type Fixture = {
  run: { id: number; status: string; conclusion: string | null; run_attempt: number };
  total_count: number;
  jobs: Job[];
  annotations: Record<string, Annotation[]>;
};

const FIXTURES = fileURLToPath(new URL("./fixtures/", import.meta.url));
const load = (runId: number, attempt: number): Fixture =>
  JSON.parse(
    readFileSync(join(FIXTURES, `run-${runId}-attempt-${attempt}.json`), "utf8"),
  ) as Fixture;

const decideFixture = (f: Fixture, runAttempt = f.run.run_attempt) =>
  decide({ runAttempt, jobs: f.jobs, annotations: f.annotations });

describe("constants", () => {
  it("names the not-acquired annotation prefix and the attempt cap", () => {
    expect(NOT_ACQUIRED).toBe("The job was not acquired by Runner");
    expect(MAX_ATTEMPT).toBe(3);
  });
});

describe("unacquiredCandidates picks the red jobs that never got a runner (AC-G8NX8B.2)", () => {
  it("returns only the cancelled job with no runner and no steps in run 46866301401", () => {
    const f = load(46866301401, 1);
    expect(unacquiredCandidates(f.jobs).map((j) => j.id)).toEqual([143408995892]);
  });

  it("returns the four runner-less cancelled jobs of run 46875286196 attempt 2, not the ones that ran", () => {
    const f = load(46875286196, 2);
    expect(
      unacquiredCandidates(f.jobs)
        .map((j) => j.id)
        .sort(),
    ).toEqual([143465570173, 143465570574, 143465570599, 143465570859].sort());
  });

  it("includes a timed-out job and a null runner_name, and skips a successful runner-less job", () => {
    const jobs: Job[] = [
      {
        id: 1,
        name: "a",
        status: "completed",
        conclusion: "timed_out",
        runner_name: null,
        steps: [],
      },
      { id: 2, name: "b", status: "completed", conclusion: "success", runner_name: "", steps: [] },
      { id: 3, name: "c", status: "completed", conclusion: "failure", runner_name: "", steps: [] },
      { id: 4, name: "d", status: "completed", conclusion: "skipped", runner_name: "", steps: [] },
    ];
    expect(unacquiredCandidates(jobs).map((j) => j.id)).toEqual([1, 3]);
  });

  it("returns nothing for a successful run", () => {
    expect(unacquiredCandidates(load(46875286196, 1).jobs)).toEqual([]);
  });
});

describe("decide against the saved runs (AC-G8NX8B.4)", () => {
  it("reruns run 46866301401 attempt 1, whose only red job never got a runner", () => {
    const d = decideFixture(load(46866301401, 1));
    expect(d.rerun).toBe(true);
    expect(d.jobs).toEqual(["e2e-ui (macos-latest, 1/4)"]);
    expect(d.reason.trim()).not.toBe("");
  });

  it("does not rerun run 46840975318 attempt 3: the attempt cap is reached", () => {
    const d = decideFixture(load(46840975318, 3));
    expect(d.rerun).toBe(false);
    expect(d.reason.trim()).not.toBe("");
  });

  it("does not rerun run 46840975318 attempt 4: the attempt cap is reached", () => {
    expect(decideFixture(load(46840975318, 4)).rerun).toBe(false);
  });

  it("would rerun run 46840975318 attempt 3's jobs on attempt 1: only a never-acquired job is red", () => {
    const d = decideFixture(load(46840975318, 3), 1);
    expect(d.rerun).toBe(true);
    expect(d.jobs).toEqual(["e2e-ui (macos-latest, 2/4)"]);
  });

  it("would rerun run 46840975318 attempt 4's jobs on attempt 1: only a never-acquired job is red", () => {
    const d = decideFixture(load(46840975318, 4), 1);
    expect(d.rerun).toBe(true);
    expect(d.jobs).toEqual(["e2e-ui (macos-latest, 4/4)"]);
  });

  it("does not rerun run 46875286196 attempt 2: beside the unacquired jobs, an install failed and a person cancelled jobs", () => {
    const d = decideFixture(load(46875286196, 2));
    expect(d.rerun).toBe(false);
    expect(d.reason.trim()).not.toBe("");
  });

  it("does not rerun run 46875286196 attempt 2 even on attempt 1", () => {
    expect(decideFixture(load(46875286196, 2), 1).rerun).toBe(false);
  });

  it("does not rerun run 46840975318 attempt 2: beside the unacquired gate, tests failed", () => {
    expect(decideFixture(load(46840975318, 2), 1).rerun).toBe(false);
    expect(decideFixture(load(46840975318, 2)).rerun).toBe(false);
  });

  it("does not rerun a successful run", () => {
    const d = decideFixture(load(46875286196, 1));
    expect(d.rerun).toBe(false);
    expect(d.reason.trim()).not.toBe("");
  });
});

describe("decide on edge cases (AC-G8NX8B.2)", () => {
  const job = (over: Partial<Job> = {}): Job => ({
    id: 7,
    name: "gate (macos-latest)",
    status: "completed",
    conclusion: "cancelled",
    runner_name: "",
    steps: [],
    ...over,
  });
  const notAcquired: Annotation = {
    annotation_level: "failure",
    message: "The job was not acquired by Runner of type hosted even after multiple attempts",
  };

  it("reruns a lone timed-out job with no runner and the not-acquired failure annotation", () => {
    const d = decide({
      runAttempt: 2,
      jobs: [job({ conclusion: "timed_out" })],
      annotations: { "7": [notAcquired] },
    });
    expect(d.rerun).toBe(true);
    expect(d.jobs).toEqual(["gate (macos-latest)"]);
  });

  it("does not rerun when the not-acquired message is only a warning", () => {
    const d = decide({
      runAttempt: 1,
      jobs: [job()],
      annotations: { "7": [{ ...notAcquired, annotation_level: "warning" }] },
    });
    expect(d.rerun).toBe(false);
  });

  it("does not rerun a runner-less job with no annotations at all", () => {
    expect(decide({ runAttempt: 1, jobs: [job()], annotations: {} }).rerun).toBe(false);
  });

  it("does not rerun when the red job had steps", () => {
    const d = decide({
      runAttempt: 1,
      jobs: [job({ steps: [{ name: "Set up job" }] })],
      annotations: { "7": [notAcquired] },
    });
    expect(d.rerun).toBe(false);
  });

  it("does not rerun when the red job had a runner", () => {
    const d = decide({
      runAttempt: 1,
      jobs: [job({ runner_name: "GitHub Actions 1" })],
      annotations: { "7": [notAcquired] },
    });
    expect(d.rerun).toBe(false);
  });

  it("does not rerun when no job is red", () => {
    const d = decide({ runAttempt: 1, jobs: [job({ conclusion: "success" })], annotations: {} });
    expect(d.rerun).toBe(false);
    expect(d.reason.trim()).not.toBe("");
  });

  it("does not rerun on attempt 3 even when every red job was never acquired", () => {
    const d = decide({ runAttempt: 3, jobs: [job()], annotations: { "7": [notAcquired] } });
    expect(d.rerun).toBe(false);
  });
});

// ---- main() against a fake GitHub API ----

const API = "https://api.example.test";
const REPO = "owner/repo";
const TOKEN = "test-token-123";

type Call = { method: string; url: string; auth: string | null };

/** A fake fetch serving one fixture; `current` overrides the run's live state. */
function fakeApi(
  f: Fixture,
  opts: {
    current?: { run_attempt?: number; status?: string };
    jobs?: Job[];
    annotations?: Record<string, Annotation[]>;
    failOn?: RegExp;
    /** The POST is refused because a person restarted the run just before it. */
    restartedBeforePost?: boolean;
  } = {},
) {
  const calls: Call[] = [];
  let restarted = false;
  const allJobs = opts.jobs ?? f.jobs;
  const annotations = opts.annotations ?? f.annotations;
  const runId = f.run.id;
  const json = (body: unknown, status = 200) =>
    new Response(JSON.stringify(body), {
      status,
      headers: { "content-type": "application/json" },
    });
  const fetchFn = (async (input: string | URL | Request, init?: RequestInit) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    const method = (init?.method ?? "GET").toUpperCase();
    const headers = new Headers(init?.headers);
    calls.push({ method, url, auth: headers.get("authorization") });
    if (opts.failOn?.test(url)) return json({ message: "boom" }, 500);
    const u = new URL(url);
    const p = u.pathname;
    const jobsPath = `/repos/${REPO}/actions/runs/${runId}/attempts/${f.run.run_attempt}/jobs`;
    const annRe = new RegExp(`^/repos/${REPO}/check-runs/(\\d+)/annotations$`);
    if (method === "GET" && p === jobsPath) {
      const page = Number(u.searchParams.get("page") ?? "1");
      const per = Number(u.searchParams.get("per_page") ?? "30");
      const slice = allJobs.slice((page - 1) * per, page * per);
      return json({ total_count: allJobs.length, jobs: slice });
    }
    const ann = method === "GET" ? annRe.exec(p) : null;
    if (ann) return json(annotations[ann[1] ?? ""] ?? []);
    if (method === "GET" && p === `/repos/${REPO}/actions/runs/${runId}`)
      return json(
        restarted
          ? { ...f.run, run_attempt: f.run.run_attempt + 1, status: "queued" }
          : { ...f.run, ...opts.current },
      );
    if (method === "POST" && p === `/repos/${REPO}/actions/runs/${runId}/rerun-failed-jobs`) {
      if (opts.restartedBeforePost) {
        restarted = true;
        return json({ message: "This workflow is already running" }, 403);
      }
      return new Response(null, { status: 201 });
    }
    return json({ message: `unexpected ${method} ${url}` }, 404);
  }) as typeof fetch;
  return { fetchFn, calls };
}

const isPost = (c: Call) => c.method === "POST";
const isRerun = (c: Call) => c.method === "POST" && c.url.endsWith("/rerun-failed-jobs");
const isAnnotations = (c: Call) => /\/check-runs\/\d+\/annotations/.test(c.url);

describe("main() against a fake GitHub API (AC-G8NX8B.2)", () => {
  let dir: string;
  let summary: string;

  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "rerun-unacquired-"));
    summary = join(dir, "summary.md");
    writeFileSync(summary, "");
  });
  afterEach(() => rmSync(dir, { recursive: true, force: true }));

  const envFor = (f: Fixture, attempt = f.run.run_attempt) => ({
    GITHUB_TOKEN: TOKEN,
    GITHUB_REPOSITORY: REPO,
    GITHUB_API_URL: API,
    RUN_ID: String(f.run.id),
    RUN_ATTEMPT: String(attempt),
    GITHUB_STEP_SUMMARY: summary,
  });

  it("posts rerun-failed-jobs for run 46866301401 attempt 1", async () => {
    const f = load(46866301401, 1);
    const { fetchFn, calls } = fakeApi(f);
    const r = await main(envFor(f), fetchFn);
    expect(r.rerun).toBe(true);
    expect(r.jobs).toEqual(["e2e-ui (macos-latest, 1/4)"]);
    expect(calls.filter(isRerun).map((c) => c.url)).toEqual([
      `${API}/repos/${REPO}/actions/runs/46866301401/rerun-failed-jobs`,
    ]);
  });

  it("reads the attempt's jobs and checks the run is still on that attempt before the rerun", async () => {
    const f = load(46866301401, 1);
    const { fetchFn, calls } = fakeApi(f);
    await main(envFor(f), fetchFn);
    const urls = calls.map((c) => `${c.method} ${c.url.split("?")[0]}`);
    const jobsAt = urls.indexOf(
      `GET ${API}/repos/${REPO}/actions/runs/46866301401/attempts/1/jobs`,
    );
    const runAt = urls.indexOf(`GET ${API}/repos/${REPO}/actions/runs/46866301401`);
    const postAt = urls.indexOf(
      `POST ${API}/repos/${REPO}/actions/runs/46866301401/rerun-failed-jobs`,
    );
    expect(jobsAt).toBeGreaterThanOrEqual(0);
    expect(runAt).toBeGreaterThan(jobsAt);
    expect(postAt).toBeGreaterThan(runAt);
  });

  it("sends the token as a Bearer authorization on every call", async () => {
    const f = load(46866301401, 1);
    const { fetchFn, calls } = fakeApi(f);
    await main(envFor(f), fetchFn);
    expect(calls.length).toBeGreaterThan(0);
    expect(calls.filter((c) => c.auth !== `Bearer ${TOKEN}`)).toEqual([]);
  });

  it("fetches annotations only for the jobs that never got a runner", async () => {
    const f = load(46875286196, 2);
    const { fetchFn, calls } = fakeApi(f);
    await main(envFor(f), fetchFn);
    const ids = calls
      .filter(isAnnotations)
      .map((c) => /\/check-runs\/(\d+)\/annotations/.exec(c.url)?.[1])
      .sort();
    expect(ids).toEqual(["143465570173", "143465570574", "143465570599", "143465570859"].sort());
  });

  it("makes no POST for run 46875286196 attempt 2 (a real failure and person-cancelled jobs)", async () => {
    const f = load(46875286196, 2);
    const { fetchFn, calls } = fakeApi(f);
    const r = await main(envFor(f), fetchFn);
    expect(r.rerun).toBe(false);
    expect(calls.filter(isPost)).toEqual([]);
  });

  it("makes no POST for run 46840975318 attempt 2 (failed tests beside the unacquired job)", async () => {
    const f = load(46840975318, 2);
    const { fetchFn, calls } = fakeApi(f);
    const r = await main(envFor(f), fetchFn);
    expect(r.rerun).toBe(false);
    expect(calls.filter(isPost)).toEqual([]);
  });

  it("makes no POST for run 46840975318 attempt 3 (the attempt cap)", async () => {
    const f = load(46840975318, 3);
    const { fetchFn, calls } = fakeApi(f);
    const r = await main(envFor(f), fetchFn);
    expect(r.rerun).toBe(false);
    expect(calls.filter(isPost)).toEqual([]);
  });

  it("makes no POST for a successful run", async () => {
    const f = load(46875286196, 1);
    const { fetchFn, calls } = fakeApi(f);
    const r = await main(envFor(f), fetchFn);
    expect(r.rerun).toBe(false);
    expect(calls.filter(isPost)).toEqual([]);
  });

  it("makes no POST when the run has moved on to a newer attempt", async () => {
    const f = load(46866301401, 1);
    const { fetchFn, calls } = fakeApi(f, { current: { run_attempt: 2, status: "in_progress" } });
    const r = await main(envFor(f), fetchFn);
    expect(r.rerun).toBe(false);
    expect(r.reason.trim()).not.toBe("");
    expect(calls.filter(isPost)).toEqual([]);
  });

  it("makes no POST when the run is on the same attempt but no longer completed", async () => {
    const f = load(46866301401, 1);
    const { fetchFn, calls } = fakeApi(f, { current: { status: "in_progress" } });
    const r = await main(envFor(f), fetchFn);
    expect(r.rerun).toBe(false);
    expect(calls.filter(isPost)).toEqual([]);
  });

  it("writes the decision's reason to the job summary when it reruns", async () => {
    const f = load(46866301401, 1);
    const { fetchFn } = fakeApi(f);
    const r = await main(envFor(f), fetchFn);
    const text = readFileSync(summary, "utf8");
    expect(text).toContain(r.reason);
    expect(text).toContain("e2e-ui (macos-latest, 1/4)");
  });

  it("writes the decision's reason to the job summary when it does not rerun", async () => {
    const f = load(46875286196, 2);
    const { fetchFn } = fakeApi(f);
    const r = await main(envFor(f), fetchFn);
    expect(readFileSync(summary, "utf8")).toContain(r.reason);
  });

  it("appends to the summary instead of overwriting it", async () => {
    writeFileSync(summary, "earlier step output\n");
    const f = load(46875286196, 1);
    const { fetchFn } = fakeApi(f);
    await main(envFor(f), fetchFn);
    expect(readFileSync(summary, "utf8").startsWith("earlier step output\n")).toBe(true);
  });

  it("pages through more than 100 jobs and finds an unacquired job on page 2", async () => {
    const f = load(46866301401, 1);
    const ok = (i: number): Job => ({
      id: 1000 + i,
      name: `ok ${i}`,
      status: "completed",
      conclusion: "success",
      runner_name: `GitHub Actions ${i}`,
      steps: [{}],
    });
    const lost: Job = {
      id: 9999,
      name: "lost (macos-latest)",
      status: "completed",
      conclusion: "cancelled",
      runner_name: "",
      steps: [],
    };
    const jobs = [...Array.from({ length: 120 }, (_, i) => ok(i)), lost];
    const { fetchFn, calls } = fakeApi(f, {
      jobs,
      annotations: {
        "9999": [
          {
            annotation_level: "failure",
            message:
              "The job was not acquired by Runner of type hosted even after multiple attempts",
          },
        ],
      },
    });
    const r = await main(envFor(f), fetchFn);
    expect(r.jobs).toEqual(["lost (macos-latest)"]);
    expect(r.rerun).toBe(true);
    const pages = calls
      .filter((c) => c.url.includes("/jobs?"))
      .map((c) => new URL(c.url).searchParams.get("page"));
    expect(pages).toEqual(["1", "2"]);
    expect(
      calls.filter((c) => c.url.includes("/jobs?")).every((c) => c.url.includes("per_page=100")),
    ).toBe(true);
  });

  it("throws on a non-2xx API answer", async () => {
    const f = load(46866301401, 1);
    const { fetchFn } = fakeApi(f, { failOn: /\/jobs/ });
    await expect(main(envFor(f), fetchFn)).rejects.toThrow();
  });

  it("reports no rerun, without an error, when a person restarted the run just before the POST", async () => {
    const f = load(46866301401, 1);
    const { fetchFn, calls } = fakeApi(f, { restartedBeforePost: true });
    const r = await main(envFor(f), fetchFn);
    expect(r.rerun).toBe(false);
    expect(r.reason).toMatch(/attempt 2/);
    expect(calls.filter((c) => c.method === "POST")).toHaveLength(1);
    expect(readFileSync(summary, "utf8")).toMatch(/no rerun/);
  });

  it("throws when the rerun POST is refused and the run has not moved on", async () => {
    const f = load(46866301401, 1);
    const { fetchFn } = fakeApi(f, { failOn: /rerun-failed-jobs/ });
    await expect(main(envFor(f), fetchFn)).rejects.toThrow();
  });

  it("throws without a token, and calls nothing", async () => {
    const f = load(46866301401, 1);
    const { fetchFn, calls } = fakeApi(f);
    await expect(main({ ...envFor(f), GITHUB_TOKEN: undefined }, fetchFn)).rejects.toThrow();
    expect(calls).toEqual([]);
  });

  it("throws without a repository", async () => {
    const f = load(46866301401, 1);
    const { fetchFn } = fakeApi(f);
    await expect(main({ ...envFor(f), GITHUB_REPOSITORY: "" }, fetchFn)).rejects.toThrow();
  });

  it("throws on a non-numeric RUN_ID", async () => {
    const f = load(46866301401, 1);
    const { fetchFn, calls } = fakeApi(f);
    await expect(main({ ...envFor(f), RUN_ID: "1; rm -rf /" }, fetchFn)).rejects.toThrow();
    expect(calls).toEqual([]);
  });

  it("throws on a non-numeric RUN_ATTEMPT", async () => {
    const f = load(46866301401, 1);
    const { fetchFn, calls } = fakeApi(f);
    await expect(main({ ...envFor(f), RUN_ATTEMPT: "one" }, fetchFn)).rejects.toThrow();
    expect(calls).toEqual([]);
  });

  it("defaults the API base to https://api.github.com", async () => {
    const f = load(46875286196, 1);
    const { fetchFn, calls } = fakeApi(f);
    const env: Record<string, string | undefined> = { ...envFor(f) };
    delete env.GITHUB_API_URL;
    await main(env, fetchFn);
    expect(calls[0]?.url.startsWith("https://api.github.com/repos/owner/repo/")).toBe(true);
  });
});
