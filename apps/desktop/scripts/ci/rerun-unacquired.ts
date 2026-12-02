/**
 * FR G8NX8B: a CI job that never gets a runner turns the run red until someone reruns it.
 *
 * Reruns a run's failed jobs only when every failed, cancelled or timed-out job never got a
 * runner: no runner, no steps and a failure annotation that begins "The job was not acquired
 * by Runner". Anything else (a real failure, a job a person cancelled) reruns nothing.
 * The decision and its reason go to the job summary either way.
 *
 * No packages: only node: built-ins and the global fetch. Inputs come from the environment:
 * GITHUB_TOKEN, GITHUB_REPOSITORY, GITHUB_API_URL (optional), RUN_ID, RUN_ATTEMPT,
 * GITHUB_STEP_SUMMARY (optional).
 */

import { appendFileSync } from "node:fs";

/** The start of the failure annotation GitHub writes on a job no runner ever picked up. */
export const NOT_ACQUIRED = "The job was not acquired by Runner";

/** Attempts at or above this number are never rerun. */
export const MAX_ATTEMPT = 3;

export type Job = {
  id: number;
  name: string;
  status: string;
  conclusion: string | null;
  runner_name?: string | null;
  steps?: unknown[] | null;
};

export type Annotation = { annotation_level: string; message: string; title?: string };

export type Decision = { rerun: boolean; reason: string; jobs: string[] };

const RED = new Set(["failure", "cancelled", "timed_out"]);

const isRed = (j: Job): boolean => j.conclusion !== null && RED.has(j.conclusion);

/** The red jobs that never got a runner and ran no steps. */
export function unacquiredCandidates(jobs: Job[]): Job[] {
  return jobs.filter((j) => isRed(j) && !j.runner_name && (j.steps ?? []).length === 0);
}

const notAcquired = (anns: Annotation[] | undefined): boolean =>
  (anns ?? []).some((a) => a.annotation_level === "failure" && a.message.startsWith(NOT_ACQUIRED));

/** Pure decision over one attempt's jobs and the annotations of its runner-less jobs. */
export function decide(input: {
  runAttempt: number;
  jobs: Job[];
  annotations: Record<string, Annotation[]>;
}): Decision {
  const red = input.jobs.filter(isRed);
  const names = red.map((j) => j.name);
  if (red.length === 0) {
    return { rerun: false, reason: "No job failed, was cancelled or timed out.", jobs: [] };
  }
  if (input.runAttempt >= MAX_ATTEMPT) {
    return {
      rerun: false,
      reason: `Attempt ${input.runAttempt} reached the cap: runs are rerun only on attempts below ${MAX_ATTEMPT}.`,
      jobs: names,
    };
  }
  const candidates = new Set(unacquiredCandidates(red).map((j) => j.id));
  const other = red.filter(
    (j) => !candidates.has(j.id) || !notAcquired(input.annotations[String(j.id)]),
  );
  if (other.length > 0) {
    return {
      rerun: false,
      reason: `Not rerun: ${other.length} red job(s) did not fail for want of a runner (${other
        .map((j) => j.name)
        .join(", ")}).`,
      jobs: names,
    };
  }
  return {
    rerun: true,
    reason: `Every red job (${red.length}) was never acquired by a runner; rerunning the failed jobs.`,
    jobs: names,
  };
}

type Env = Record<string, string | undefined>;

/** Reads the run's attempt, decides, reruns when the decision says so, and writes the summary. */
export async function main(env: Env, fetchFn: typeof fetch): Promise<Decision> {
  const token = env.GITHUB_TOKEN;
  if (!token) throw new Error("GITHUB_TOKEN is not set");
  const repo = env.GITHUB_REPOSITORY ?? "";
  if (!/^[\w.-]+\/[\w.-]+$/.test(repo)) throw new Error(`bad GITHUB_REPOSITORY: "${repo}"`);
  const runId = env.RUN_ID ?? "";
  if (!/^\d+$/.test(runId)) throw new Error(`bad RUN_ID: "${runId}"`);
  const attemptText = env.RUN_ATTEMPT ?? "";
  if (!/^\d+$/.test(attemptText)) throw new Error(`bad RUN_ATTEMPT: "${attemptText}"`);
  const attempt = Number(attemptText);
  const api = (env.GITHUB_API_URL || "https://api.github.com").replace(/\/+$/, "");
  const base = `${api}/repos/${repo}`;

  const call = async (method: string, url: string): Promise<Response> => {
    const res = await fetchFn(url, {
      method,
      headers: {
        Accept: "application/vnd.github+json",
        Authorization: `Bearer ${token}`,
        "X-GitHub-Api-Version": "2022-11-28",
      },
    });
    if (!res.ok) throw new Error(`${method} ${url} answered ${res.status}`);
    return res;
  };
  const get = async <T>(url: string): Promise<T> => (await (await call("GET", url)).json()) as T;

  const jobs: Job[] = [];
  for (let page = 1; ; page++) {
    const body = await get<{ total_count: number; jobs: Job[] }>(
      `${base}/actions/runs/${runId}/attempts/${attempt}/jobs?per_page=100&page=${page}`,
    );
    jobs.push(...body.jobs);
    if (body.jobs.length === 0 || jobs.length >= body.total_count) break;
  }

  const annotations: Record<string, Annotation[]> = {};
  for (const j of unacquiredCandidates(jobs)) {
    annotations[String(j.id)] = await get<Annotation[]>(
      `${base}/check-runs/${j.id}/annotations?per_page=100`,
    );
  }

  // A person may rerun the run at any moment; a run that has moved on is left alone.
  const movedOn = async (): Promise<string | null> => {
    const run = await get<{ run_attempt: number; status: string }>(`${base}/actions/runs/${runId}`);
    return run.run_attempt !== attempt || run.status !== "completed"
      ? `Not rerun: the run is now on attempt ${run.run_attempt} with status "${run.status}", not attempt ${attempt} completed.`
      : null;
  };
  let decision = decide({ runAttempt: attempt, jobs, annotations });
  if (decision.rerun) {
    let reason = await movedOn();
    if (!reason) {
      try {
        await call("POST", `${base}/actions/runs/${runId}/rerun-failed-jobs`);
      } catch (err) {
        // Refused because someone restarted the run between the check and the POST: not an error.
        reason = await movedOn();
        if (!reason) throw err;
      }
    }
    if (reason) decision = { rerun: false, reason, jobs: decision.jobs };
  }

  if (env.GITHUB_STEP_SUMMARY) {
    const lines = [
      `### Rerun unacquired jobs: run ${runId} attempt ${attempt}`,
      "",
      `**Decision:** ${decision.rerun ? "rerun the failed jobs" : "no rerun"}`,
      "",
      `**Reason:** ${decision.reason}`,
      "",
      ...decision.jobs.map((n) => `- ${n}`),
      "",
    ];
    appendFileSync(env.GITHUB_STEP_SUMMARY, lines.join("\n"));
  }
  return decision;
}

if ((import.meta as ImportMeta & { main?: boolean }).main) {
  try {
    const d = await main(process.env, fetch);
    console.log(`${d.rerun ? "rerun" : "no rerun"}: ${d.reason}`);
  } catch (err) {
    console.error(err instanceof Error ? err.message : err);
    process.exit(1);
  }
}
