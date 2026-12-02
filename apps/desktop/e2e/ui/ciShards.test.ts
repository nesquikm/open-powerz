/**
 * FR 9QTPNR: the UI suite runs in shards that fit CI's clock, the frame-rate and memory
 * tests run once per OS with one worker, and a cancelled job still keeps its report.
 *
 * AC-9QTPNR.1: the e2e-ui job is four Playwright shards per OS.
 * AC-9QTPNR.2: the @perf tests and the WebKit memory test run once per OS, outside the
 * shards, each with one worker; the shards leave @perf out.
 * AC-9QTPNR.3: every UI job uploads its report on failure or cancellation, named apart.
 * AC-9QTPNR.6: Windows runs only the chromium project (the app's WebView2 is Chromium);
 * macOS and Linux run both.
 * AC-9QTPNR.7: both UI jobs cache the browsers per OS and Playwright version, and bound
 * the download with its own time limit and one retry.
 *
 * FR RHBR2B: macOS's UI suites (the four shards and the frame-rate and memory run) are one
 * job, `e2e-ui-macos`, with five matrix entries and at most two runners at once, so CI
 * never queues more macOS jobs than GitHub's free plan runs (five, release runs included).
 * Each entry keeps its old check name, commands, limit, cache and report.
 */

import { spawnSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const WORKFLOW = readFileSync(
  new URL("../../../../.github/workflows/ci.yml", import.meta.url),
  "utf8",
);
const LINES = WORKFLOW.split(/\r?\n/);
const SHARDS = 4;
/** The frame-rate tests' tag, as helpers.ts declares it (read as text: helpers.ts loads
 * Playwright, which does not run under Vitest). */
const PERF_TAG = /export const PERF_TAG = "(@[\w-]+)";/.exec(
  readFileSync(new URL("./helpers.ts", import.meta.url), "utf8"),
)?.[1];
/** AC-RHBR2B.1: macOS runs its UI suites in e2e-ui-macos, not in these two jobs. */
const OSES = ["ubuntu-24.04", "windows-latest"];
const MACOS_JOB = "e2e-ui-macos";
/** AC-9QTPNR.6: Windows runs the engine the app ships there, WebView2 (Chromium). */
const WINDOWS_CHROMIUM_ONLY = "${{ runner.os == 'Windows' && '--project=chromium' || '' }}";

/** The lines of the top-level job `name` (two-space indent), up to the next job. */
function job(name: string): string[] {
  const start = LINES.findIndex((l) => l === `  ${name}:`);
  if (start < 0) throw new Error(`no job ${name}`);
  const rest = LINES.slice(start + 1);
  const end = rest.findIndex((l) => /^ {2}[\w-]+:\s*$/.test(l));
  return end < 0 ? rest : rest.slice(0, end);
}

/** The `run:` line of the step named `name` in `lines`, trimmed. */
function runOf(lines: string[], name: string): string {
  const at = lines.findIndex((l) => l.trim() === `- name: ${name}`);
  if (at < 0) throw new Error(`no step ${name}`);
  const run = lines.slice(at + 1).find((l) => /^\s+run:/.test(l));
  return (run ?? "").trim();
}

/** The `if:` line of the step named `name` in `lines`, or "" when it has none. */
function ifOf(lines: string[], name: string): string {
  const at = lines.findIndex((l) => l.trim() === `- name: ${name}`);
  if (at < 0) throw new Error(`no step ${name}`);
  const body: string[] = [];
  for (const l of lines.slice(at + 1)) {
    if (/^\s+- /.test(l)) break;
    body.push(l);
  }
  return (body.find((l) => /^\s+if:/.test(l)) ?? "").trim();
}

/** The entries of the job's `matrix.include` list, each as its keys and unquoted values. */
function matrixInclude(lines: string[]): Record<string, string>[] {
  const at = lines.findIndex((l) => l.trim() === "include:");
  if (at < 0) return [];
  const indent = lines[at]!.search(/\S/);
  const entries: Record<string, string>[] = [];
  for (const l of lines.slice(at + 1)) {
    if (l.trim() === "" || l.trim().startsWith("#")) continue;
    if (l.search(/\S/) <= indent) break;
    const item = /^\s*- (.*)$/.exec(l);
    if (item) entries.push({});
    const pair = /^([\w-]+):\s*(.*)$/.exec((item ? item[1]! : l).trim());
    const entry = entries[entries.length - 1];
    if (pair && entry) entry[pair[1]!] = pair[2]!.replace(/^(["'])(.*)\1$/, "$2");
  }
  return entries;
}

function matrixList(lines: string[], key: string): string[] {
  const line = lines.find((l) => new RegExp(`^\\s+${key}:\\s*\\[`).test(l)) ?? "";
  const m = /\[(.*)\]/.exec(line);
  return m ? m[1]!.split(",").map((s) => s.trim()) : [];
}

it("finds the frame-rate tag in helpers.ts", () => {
  expect(PERF_TAG).toBe("@perf");
});

describe("CI: the UI suite in shards (AC-9QTPNR.1)", () => {
  const shards = job("e2e-ui");

  it("runs four shards on Linux and Windows, each within 30 minutes (AC-RHBR2B.1)", () => {
    expect(matrixList(shards, "os")).toEqual(OSES);
    expect(matrixList(shards, "shard")).toEqual(["1", "2", "3", "4"]);
    expect(shards).toContain("    timeout-minutes: 30");
  });

  it("hands each job its own shard and leaves the frame-rate tests out", () => {
    const run = runOf(shards, "UI e2e");
    expect(run).toContain(`--shard=\${{ matrix.shard }}/${SHARDS}`);
    expect(run).toContain(`--grep-invert ${PERF_TAG}`);
  });

  it("runs only the chromium project on Windows, both projects elsewhere (AC-9QTPNR.6)", () => {
    expect(runOf(shards, "UI e2e")).toContain(WINDOWS_CHROMIUM_ONLY);
  });

  it("names each shard's job by OS and shard", () => {
    expect(shards.find((l) => /^\s+name:/.test(l))?.trim()).toBe(
      `name: e2e-ui (\${{ matrix.os }}, \${{ matrix.shard }}/${SHARDS})`,
    );
  });
});

describe("CI: the frame-rate and memory tests once per OS (AC-9QTPNR.2)", () => {
  const perf = job("e2e-ui-perf");

  it("is one job per OS, Linux and Windows only, with no shard axis (AC-RHBR2B.1)", () => {
    expect(matrixList(perf, "os")).toEqual(OSES);
    expect(matrixList(perf, "shard")).toEqual([]);
  });

  it("runs the @perf tests alone with one worker, Chromium only on Windows", () => {
    expect(runOf(perf, "UI frame rate")).toBe(
      `run: bun run e2e:ui --grep ${PERF_TAG} --workers=1 ${WINDOWS_CHROMIUM_ONLY}`,
    );
  });

  it("runs the WebKit memory test with one worker, not on Windows, and only there", () => {
    expect(runOf(perf, "UI memory (WebKit)")).toBe(
      "run: bun run e2e:ui memory.spec.ts --project=webkit --workers=1",
    );
    expect(ifOf(perf, "UI memory (WebKit)")).toContain("runner.os != 'Windows'");
    // Not on browsers whose setup failed (AC-9QTPNR.7).
    expect(ifOf(perf, "UI memory (WebKit)")).toContain("steps.ready.outcome == 'success'");
    expect(job("e2e-ui").join("\n")).not.toContain("memory.spec.ts");
  });

  it("tags every frame-rate test, and only those, with @perf", () => {
    const dir = new URL("./", import.meta.url);
    const tagged = readdirSync(dir)
      .filter((f) => f.endsWith(".spec.ts"))
      .filter((f) => readFileSync(new URL(f, dir), "utf8").includes("tag: PERF_TAG"))
      .sort();
    expect(tagged).toEqual(["dash-anchor.spec.ts", "hidden-chart.spec.ts"]);
  });
});

describe("CI: a cut-off job keeps its report (AC-9QTPNR.3)", () => {
  for (const [name, artifact] of [
    ["e2e-ui", "playwright-report-${{ matrix.os }}-${{ matrix.shard }}"],
    ["e2e-ui-perf", "playwright-report-perf-${{ matrix.os }}"],
  ] as const) {
    it(`${name} uploads on failure or cancellation, under its own name`, () => {
      const lines = job(name);
      expect(ifOf(lines, "Upload Playwright report")).toBe("if: failure() || cancelled()");
      expect(lines.map((l) => l.trim())).toContain(`name: ${artifact}`);
    });
  }

  it(`${MACOS_JOB} uploads on failure or cancellation, under each entry's old name (AC-RHBR2B.3)`, () => {
    const lines = job(MACOS_JOB);
    expect(ifOf(lines, "Upload Playwright report")).toBe("if: failure() || cancelled()");
    expect(stepOf(lines, "Upload Playwright report")).toContain("name: ${{ matrix.artifact }}");
    expect(matrixInclude(lines).map((e) => e.artifact)).toEqual([
      "playwright-report-macos-latest-1",
      "playwright-report-macos-latest-2",
      "playwright-report-macos-latest-3",
      "playwright-report-macos-latest-4",
      "playwright-report-perf-macos-latest",
    ]);
  });
});

/** The lines of the step named `name` in `lines`, up to the next step. */
function stepOf(lines: string[], name: string): string[] {
  const at = lines.findIndex((l) => l.trim() === `- name: ${name}`);
  if (at < 0) throw new Error(`no step ${name}`);
  const body: string[] = [];
  for (const l of lines.slice(at + 1)) {
    if (/^\s+- /.test(l)) break;
    body.push(l.trim());
  }
  return body;
}

describe("CI: the browsers are cached and their download bounded (AC-9QTPNR.7)", () => {
  // AC-RHBR2B.3: the macOS job keeps the same cache and bounded download.
  for (const name of ["e2e-ui", "e2e-ui-perf", MACOS_JOB]) {
    it(`${name} caches the browsers per OS and exact Playwright version`, () => {
      const lines = job(name);
      expect(runOf(lines, "Playwright version")).toContain("@playwright/test@");
      const cache = stepOf(lines, "Playwright browser cache");
      expect(cache.some((l) => /^uses: actions\/cache@[0-9a-f]{40} # v4/.test(l))).toBe(true);
      expect(cache).toContain(
        "key: playwright-${{ runner.os }}-${{ steps.playwright.outputs.version }}",
      );
      for (const path of [
        "~/.cache/ms-playwright",
        "~/Library/Caches/ms-playwright",
        "~/AppData/Local/ms-playwright",
      ]) {
        expect(cache).toContain(path);
      }
    });

    it(`${name} gives the download its own time limit and one retry`, () => {
      const lines = job(name);
      const first = stepOf(lines, "Playwright browsers");
      const retry = stepOf(lines, "Playwright browsers (retry)");
      expect(first).toContain("if: steps.browser-cache.outputs.cache-hit != 'true'");
      expect(first).toContain("continue-on-error: true");
      expect(first).toContain("timeout-minutes: 8");
      expect(retry).toContain(
        "if: steps.browser-cache.outputs.cache-hit != 'true' && steps.browsers.outcome == 'failure'",
      );
      expect(retry).toContain("timeout-minutes: 8");
    });

    it(`${name} marks the browsers ready only after a setup that worked`, () => {
      const ready = stepOf(job(name), "Browsers ready");
      expect(ready).toContain("id: ready");
      expect(
        ready.some((l) => l.startsWith("if:")),
        "runs only on success",
      ).toBe(false);
    });
  }

  for (const name of ["e2e-ui", "e2e-ui-perf"]) {
    it(`${name} waits for the prep job and installs its .deb files offline`, () => {
      const lines = job(name);
      expect(lines).toContain("    needs: playwright-linux-deps");
      expect(lines.join("\n")).not.toContain("--with-deps");
      expect(lines.join("\n")).not.toContain("playwright-deps.sh download");
      const restore = stepOf(lines, "Playwright system package cache (Linux)");
      expect(restore.some((l) => /^uses: actions\/cache\/restore@[0-9a-f]{40} # v4/.test(l))).toBe(
        true,
      );
      expect(restore).toContain("path: ~/.cache/playwright-debs");
      expect(restore).toContain("key: ${{ needs.playwright-linux-deps.outputs.key }}");
      const miss = stepOf(lines, "Playwright system package cache miss (Linux)").join("\n");
      expect(miss).toContain("steps.package-cache.outputs.cache-hit != 'true'");
      expect(miss).toContain("playwright-linux-deps job");
      expect(miss).toContain("exit 1");
      expect(stepOf(lines, "Playwright system package install (Linux)")).toContain(
        "run: ../../.github/scripts/playwright-deps.sh install",
      );
      const check = stepOf(lines, "Playwright system package check (Linux)");
      expect(check).toContain("if: runner.os == 'Linux'");
      expect(check).toContain("run: ../../.github/scripts/playwright-deps.sh check");
    });
  }
});

describe("CI: one job fetches Linux's system packages (AC-9QTPNR.7)", () => {
  const prep = job("playwright-linux-deps");

  it("runs once, on Linux, with a generous limit, and hands its key on", () => {
    expect(prep).toContain("    runs-on: ubuntu-24.04");
    expect(prep).toContain("    timeout-minutes: 40");
    expect(prep).toContain("      missing: ${{ steps.packages.outputs.missing }}");
    expect(prep).toContain("      key: ${{ steps.packages.outputs.key }}");
    expect(prep.join("\n")).not.toContain("strategy:");
  });

  it("lists, looks the cache up, downloads on a miss and saves", () => {
    expect(runOf(prep, "Playwright system packages")).toBe(
      'run: ../../.github/scripts/playwright-deps.sh list >> "$GITHUB_OUTPUT"',
    );
    const lookup = stepOf(prep, "Playwright system package cache");
    expect(lookup).toContain("lookup-only: true");
    expect(lookup).toContain("key: ${{ steps.packages.outputs.key }}");
    const download = stepOf(prep, "Playwright system package download");
    expect(download).toContain("continue-on-error: true");
    expect(download).toContain("timeout-minutes: 20");
    const save = stepOf(prep, "Playwright system package cache save");
    expect(save.some((l) => /^uses: actions\/cache\/save@[0-9a-f]{40} # v4/.test(l))).toBe(true);
    expect(save).toContain("key: ${{ steps.packages.outputs.key }}");
  });

  it("clears a killed apt's locks before its one retry", () => {
    const retry = stepOf(prep, "Playwright system package download (retry)");
    expect(retry).toContain("timeout-minutes: 15");
    const script = retry.join("\n");
    expect(script.indexOf("playwright-deps.sh unlock")).toBeGreaterThan(-1);
    expect(script.indexOf("playwright-deps.sh unlock")).toBeLessThan(
      script.indexOf("playwright-deps.sh download"),
    );
  });
});

describe("CI: macOS's UI suites share one capped job (FR RHBR2B)", () => {
  const SHARD_RUN = `run: bun run e2e:ui --shard=\${{ matrix.shard }}/${SHARDS} --grep-invert ${PERF_TAG}`;

  it("is one job of five entries, at most two at once, on macOS (AC-RHBR2B.1)", () => {
    const lines = job(MACOS_JOB);
    expect(lines).toContain("    runs-on: macos-latest");
    expect(lines.map((l) => l.trim())).toContain("max-parallel: 2");
    expect(lines.map((l) => l.trim())).toContain("fail-fast: false");
    expect(matrixInclude(lines)).toHaveLength(5);
  });

  it("splits the five entries into the four shards and the frame-rate run (AC-RHBR2B.1)", () => {
    const entries = matrixInclude(job(MACOS_JOB));
    expect(entries.map((e) => [e.suite, e.shard ?? ""])).toEqual([
      ["shard", "1"],
      ["shard", "2"],
      ["shard", "3"],
      ["shard", "4"],
      ["perf", ""],
    ]);
  });

  it("has no macOS job but the gate's macOS leg and the capped job (AC-RHBR2B.2)", () => {
    const from = LINES.indexOf("jobs:");
    const jobs = LINES.slice(from + 1)
      .map((l) => /^ {2}([\w-]+):\s*$/.exec(l)?.[1])
      .filter((n): n is string => n !== undefined);
    const onMac = jobs.filter((n) =>
      job(n).some((l) => !l.trim().startsWith("#") && l.includes("macos")),
    );
    expect(onMac.sort()).toEqual([MACOS_JOB, "gate"].sort());
    expect(matrixList(job("gate"), "os").filter((os) => os.startsWith("macos"))).toEqual([
      "macos-latest",
    ]);
  });

  it("runs at most three macOS jobs in CI, five with the release workflow's two (AC-RHBR2B.2)", () => {
    const release = readFileSync(
      new URL("../../../../.github/workflows/release.yml", import.meta.url),
      "utf8",
    );
    // release.yml's desktop and cli jobs each list macOS as an `include` entry of the
    // form `- os: macos-latest`; a release matrix written another way needs this updated.
    const releaseMac = release.split(/\r?\n/).filter((l) => /^\s+(- )?os: macos-/.test(l));
    expect(releaseMac, "macOS entries in release.yml's desktop and cli matrices").toHaveLength(2);
    const gateMac = matrixList(job("gate"), "os").filter((os) => os.startsWith("macos")).length;
    const cap = Number(
      /^max-parallel:\s*(\d+)$/.exec(
        job(MACOS_JOB)
          .map((l) => l.trim())
          .find((l) => l.startsWith("max-parallel:")) ?? "",
      )?.[1] ?? NaN,
    );
    expect(gateMac + cap).toBe(3);
    expect(gateMac + cap + releaseMac.length).toBeLessThanOrEqual(5);
  });

  it("names each entry with its old check name (AC-RHBR2B.3)", () => {
    const lines = job(MACOS_JOB);
    expect(lines.find((l) => /^\s+name:/.test(l))?.trim()).toBe("name: ${{ matrix.name }}");
    expect(matrixInclude(lines).map((e) => e.name)).toEqual([
      "e2e-ui (macos-latest, 1/4)",
      "e2e-ui (macos-latest, 2/4)",
      "e2e-ui (macos-latest, 3/4)",
      "e2e-ui (macos-latest, 4/4)",
      "e2e-ui-perf (macos-latest)",
    ]);
  });

  it("gives every entry 30 minutes (AC-RHBR2B.3)", () => {
    expect(job(MACOS_JOB)).toContain("    timeout-minutes: 30");
  });

  it("runs a shard entry's shard with both projects, @perf left out (AC-RHBR2B.3)", () => {
    const lines = job(MACOS_JOB);
    expect(runOf(lines, "UI e2e")).toBe(SHARD_RUN);
    expect(ifOf(lines, "UI e2e")).toBe("if: matrix.suite == 'shard'");
  });

  it("runs the frame-rate tests with one worker on the perf entry only (AC-RHBR2B.3)", () => {
    const lines = job(MACOS_JOB);
    expect(runOf(lines, "UI frame rate")).toBe(
      `run: bun run e2e:ui --grep ${PERF_TAG} --workers=1`,
    );
    expect(ifOf(lines, "UI frame rate")).toBe("if: matrix.suite == 'perf'");
  });

  it("then runs the WebKit memory test with one worker, perf entry only (AC-RHBR2B.3)", () => {
    const lines = job(MACOS_JOB);
    expect(runOf(lines, "UI memory (WebKit)")).toBe(
      "run: bun run e2e:ui memory.spec.ts --project=webkit --workers=1",
    );
    expect(ifOf(lines, "UI memory (WebKit)")).toBe(
      "if: ${{ !cancelled() && matrix.suite == 'perf' && steps.ready.outcome == 'success' }}",
    );
    expect(stepOf(lines, "UI memory (WebKit)")).toContain('MEMORY_TEST: "1"');
    const names = lines.map((l) => l.trim());
    expect(names.indexOf("- name: UI frame rate")).toBeGreaterThan(-1);
    expect(names.indexOf("- name: UI memory (WebKit)")).toBeGreaterThan(
      names.indexOf("- name: UI frame rate"),
    );
  });

  it("does not wait for the Linux-only package prep job (AC-RHBR2B.4)", () => {
    // Comment lines are left out: the comment block above the next job falls inside
    // job()'s span, and a comment may name the prep job without depending on it.
    const lines = job(MACOS_JOB).filter((l) => !l.trim().startsWith("#"));
    expect(lines.some((l) => /^\s+needs:/.test(l))).toBe(false);
    expect(lines.join("\n")).not.toContain("playwright-linux-deps");
  });
});

describe("CI: the cap is documented and the workflow stays sound (AC-RHBR2B.5)", () => {
  it("the testing spec says why the macOS lane is capped, citing GitHub's limit", () => {
    const spec = readFileSync(
      new URL("../../../../specs/testing-spec.md", import.meta.url),
      "utf8",
    );
    expect(spec).toContain(MACOS_JOB);
    expect(spec).toContain("max-parallel");
    expect(spec).toContain("docs.github.com/en/actions/reference/limits");
  });

  it("pins every action in ci.yml to a full commit SHA", () => {
    const uses = LINES.filter((l) => /^\s+(- )?uses:/.test(l));
    expect(uses.length).toBeGreaterThan(0);
    expect(uses.filter((l) => !/@[0-9a-f]{40}( |$)/.test(l))).toEqual([]);
  });

  const hasActionlint = spawnSync("actionlint", ["-version"]).status === 0;
  it.skipIf(!hasActionlint)("passes actionlint (skipped where actionlint is not installed)", () => {
    const r = spawnSync(
      "actionlint",
      [fileURLToPath(new URL("../../../../.github/workflows/ci.yml", import.meta.url))],
      { encoding: "utf8" },
    );
    expect(r.stdout + r.stderr).toBe("");
    expect(r.status).toBe(0);
  });
});

const DEPS_SCRIPT = fileURLToPath(
  new URL("../../../../.github/scripts/playwright-deps.sh", import.meta.url),
);

/** The script's `parse` on `input`: its stdout lines and exit status. */
function parseDryRun(input: string): { lines: string[]; status: number } {
  const r = spawnSync("bash", [DEPS_SCRIPT, "parse"], { input, encoding: "utf8" });
  return { lines: r.stdout.split("\n").filter((l) => l !== ""), status: r.status ?? -1 };
}

describe.skipIf(process.platform === "win32")(
  "CI: the system package list comes from Playwright's dry run (AC-9QTPNR.7)",
  () => {
    it("lists the missing packages, sorted", () => {
      const out = parseDryRun(
        "Missing system dependencies (3):\n  libwoff1\n  gstreamer1.0-libav\n  libavif16\n",
      );
      expect(out).toEqual({
        lines: ["gstreamer1.0-libav", "libavif16", "libwoff1"],
        status: 0,
      });
    });

    it("lists nothing when everything is installed", () => {
      expect(parseDryRun("All system dependencies are installed.\n")).toEqual({
        lines: [],
        status: 0,
      });
    });

    it("refuses output it does not recognise", () => {
      expect(parseDryRun("something else\n").status).not.toBe(0);
    });

    it("keeps the cache key per runner image, Playwright version and list", () => {
      const text = readFileSync(DEPS_SCRIPT, "utf8");
      expect(text).toContain("${ImageOS:-unknown}-${ImageVersion:-unknown}");
      expect(text).toContain("bunx playwright --version");
      expect(text).toContain('sha256sum "${LIST}"');
    });
  },
);
