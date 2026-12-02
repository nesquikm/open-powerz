# Testing Specification

## 1. Test Framework
- **Runner:** Rust built-in harness via `cargo test --workspace --locked`; Vitest 5 (`bun run test`) for TypeScript
- **Mocking:** hand-written fake transports implementing the protocol crate's transport trait; no mocking crate. Vitest `vi.fn()` / `vi.mock()` for the Tauri `invoke` boundary in UI logic tests
- **Coverage:** `cargo llvm-cov` for Rust (when coverage is wired into CI); Vitest v8 coverage for TS

## 2. Test Structure

**Layout policy: `src/`-co-located** — tests live next to the source they exercise (toolkit default).

- **Rust:** unit tests in a `#[cfg(test)] mod tests` at the bottom of each module; cross-module
  tests in `crates/<crate>/tests/*.rs`; byte-vector fixtures in `crates/powerz-protocol/tests/vectors/`.
- **TypeScript:** each `apps/desktop/src/lib/<module>.ts` has a sibling `<module>.test.ts`.

```
crates/powerz-protocol/src/
└── lib.rs              # + #[cfg(test)] mod tests (one per module as modules land)
apps/desktop/src/lib/
├── backend.ts, mockBackend.ts, session.svelte.ts, format.ts, theme.ts, shortcuts.ts, … (+ *.test.ts)
└── components/          # Svelte components (covered by the Playwright UI suite)
```

Planned: a `tests` directory inside the protocol crate holding integration tests and a
`vectors` folder of our own hex fixture files rewritten from device logs.

## 3. Conventions

### Naming
- Rust: test fns named for the behavior (`parses_adc_section_of_44_bytes`); files `*.rs` under `tests/`
- TS: `*.test.ts`; `describe` per function, `it` states the expected behavior

### What to Test
- Every decoder and frame builder against byte vectors from the vendor docs' worked examples and our own device captures (tag each vector with its source: `[doc]`, `[device]`)
- Malformed input: truncated sections, unknown attributes, wrong lengths (must return errors, never panic)
- Session logic (one request in flight, timeouts, reconnect) with fake transports
- Unit conversion and formatting in the UI layer

### What NOT to Test
- Tauri/WebView internals, third-party crates, generated files under `src-tauri/gen/`
- Real hardware in CI. Device tests are manual, run through the CLI, and their logs become fixtures

### End-to-end and hardware-in-the-loop
- **Simulator e2e (in the gate):** the `powerz` binary is run with `assert_cmd` against the
  `powerz-sim` demo device on Linux, macOS and Windows; human-readable output is
  snapshot-tested with `insta`.
- **HIL (opt-in):** the same flows against a real meter run only with `POWERZ_HIL=1`, using
  only the safe command set in `docs/protocol.md`; CI never sets it.
- **Desktop real-app e2e:** WebdriverIO + `tauri-driver` drives the built app (with the `e2e`
  Cargo feature: test hooks, no save dialog) against the demo device — connect, live values,
  chart, record, export, CSV checks. Runs in CI in the `e2e-app` job on ubuntu-24.04 (xvfb,
  WebKitGTK WebDriver) and windows-latest (Edge WebDriver matching the installed WebView2).
  **Not on macOS:** `tauri-driver` has no macOS support, because WKWebView offers no
  WebDriver.
- **`e2e` Cargo feature (in the gate):** the `gate` job on all three OSes also runs
  `cargo clippy -p open-powerz-desktop --all-targets --features e2e --locked -- -D warnings` and
  `cargo test -p open-powerz-desktop --features e2e --locked --lib --test e2e_save`, so the
  e2e-only code is linted and its save-path tests run even where `e2e-app` does not (macOS).
  The e2e app build writes its web UI to `apps/desktop/dist-e2e-app/` (never `dist/`); on a
  failure the `e2e-app` job uploads the WebdriverIO and `tauri-driver` logs
  (`apps/desktop/e2e-app-logs/`).
- **Desktop UI e2e:** Playwright runs the web build (`VITE_BACKEND=mock`, a scripted backend)
  in Chromium and WebKit: UI flows and every shortcut; layout (no horizontal
  scroll or readout overflow/overlap from 900×600 to 2560×1440, a one-row top bar at 900 px in
  every state); Tab order and visible focus rings; live chart scrolling, the hover readout and
  the zero-based axes toggle; a 100 ms pan bound over a 10M-sample history (Chromium only); and
  an axe scan (no serious or critical violations) in both themes at 900 and 1600 px. Runs in
  CI in the `e2e-ui` job on ubuntu-24.04, macos-latest and windows-latest with Playwright's bundled
  browsers (`bunx playwright install [--with-deps] chromium webkit`, never `channel: chrome`), as
  four shards per OS; the HTML report and traces are uploaded as an artifact when a job fails or
  is cancelled (FR 9QTPNR).
  On macOS the four shards and the frame-rate/memory run are one `e2e-ui-macos` job of five
  matrix entries with `max-parallel: 2`; each entry keeps its old check name
  (`e2e-ui (macos-latest, N/4)`, `e2e-ui-perf (macos-latest)`), commands, limit and report, and
  `e2e-ui` / `e2e-ui-perf` run on Linux and Windows only. GitHub's free plan runs at most five
  macOS jobs at once across the account (https://docs.github.com/en/actions/reference/limits),
  and its macOS arm64 runners are scarce, so jobs queued past that were cancelled as "not
  acquired". The gate's macOS leg plus two UI lanes is three, which leaves room for the release
  workflow's two macOS jobs (FR RHBR2B). The cap holds per run, not per account: two CI runs at
  once (two PRs, or a PR beside a push to main) can still ask for six.
  Each OS's projects stand in for the engine the app ships there: on macOS the webkit project
  stands in for WKWebView and on Linux for WebKitGTK, so both run both projects; on Windows the
  app renders with WebView2, which is Chromium, so Windows runs the chromium project only.
  Playwright's Windows WebKit (the WinCairo port) is an engine no user of the app gets, and its
  font metrics and layout differ from the shipped engines (FR 9QTPNR).
  The frame-rate tests (tagged `@perf`) run outside the shards, in the `e2e-ui-perf` job (on
  macOS its `e2e-ui-macos` entry), once per OS with one worker. Each compares the median of
  streaming windows against the median of the same page's idle windows (the mock's stream
  held), interleaved in time; where the idle median
  cannot reach the 50 fps bound only that half is skipped, with an annotation (FR 9QTPNQ).
  On WebKit on CI runners (no GPU, so CPU rendering, on Linux and macOS) the 1000 SPS Meter test
  and the hidden-tab tests' frame-rate half record their result rather than failing: the build
  before shows the same cost under CPU pressure (SX1VTC Notes). On the macOS runner both
  browsers record, because its frame pacing swings more than any 5% bound (idle medians from
  26.8 to 55.4 fps within one job). Chromium on the Linux and Windows runners asserts, the
  path-call bound always holds, and on a developer machine everything asserts.
  Before each release, run the `@perf` specs on a developer Mac in both browsers
  (`bun run e2e:ui --grep @perf --workers=1`): that is the only place macOS frame rates are
  asserted.
- **Required checks:** the `e2e-app` and UI jobs are separate from the `gate` job and have no
  `continue-on-error`, so a failure turns the pull request red. Branch protection on `main` must
  list every `gate (*)`, `e2e-app (*)` and `e2e-ui (*)` check as required. The `e2e-ui-macos`
  job reports no check of its own: its entries keep their `e2e-ui (macos-latest, N/4)` and
  `e2e-ui-perf (macos-latest)` names, so the list does not change (FR RHBR2B).
  That is a repo setting, not something the workflow file can enforce.
- **CI reruns and retries:** every JS install goes through `.github/scripts/js-install.sh`:
  three tries, with the cache cleared and a 10 s, then 20 s wait between them; a frozen-lockfile
  mismatch fails at once (FR G8NX8A). Bun gives up on a download idle for 30 s
  (`BUN_CONFIG_HTTP_IDLE_TIMEOUT`), a try still running after 180 s (`JS_INSTALL_TRY_LIMIT`) is
  killed and retried, and the step limit is 12 minutes so all three tries fit (FR 04Y21Q). The `rerun-unacquired` workflow runs on `workflow_run`
  when a CI or Release run completes failed or cancelled below attempt 3. It reruns the failed
  jobs only when every failed, cancelled or timed-out job never got a runner: no runner, no
  steps, and GitHub's "The job was not acquired by Runner" failure annotation. A job a person
  cancelled while it was queued has no such annotation and is not rerun. A rerun of a
  `max-parallel` matrix keeps its cap (seen on run 46875286196, attempt 3) (FR G8NX8B).
  Pull requests from forks: the workflow runs with the base repository's token, but from
  main's copy of the file; it checks out only main, never the pull request's code, installs
  nothing, and reads only data GitHub writes (runner, steps, annotations). A job cannot forge a
  "not acquired" annotation, because a job that ran has a runner. Rerunning a fork's run
  reruns it with the fork's own read-only token (FR G8NX8B).
  Only seen after merge: `workflow_run` fires only from the file on main, so the first live
  rerun shows once it is on main; whether a rerun started by the workflow's token fires
  `workflow_run` again (for a second rerun) is also only seen then (FR G8NX8B).
- **Desktop HIL:** with `POWERZ_HIL=1`, a backend test drives the app's session worker against
  a real meter (connect, sane values, 50 and 1000 SPS with zero gaps, record, export, CSV byte
  parity with `powerz stream`); never in CI. Unplug/replug on hardware is a manual checklist
  item in `.github/pull_request_template.md` ("Manual hardware checks").
- **macOS real-device app e2e (manual):** with no `tauri-driver` on macOS, the real app is run
  by hand (`bun run dev`, or the debug build from `bun run --cwd apps/desktop tauri build --debug --no-bundle`)
  against an attached KM003C, safe command set only: connect, live values, 1000 SPS with
  the temperature (with its "Updated once a second" tooltip, or "—" when the firmware reports
  none), record and export, light and dark at ~900 and ~1600 px.
  The screenshots are listed in the PR / milestone report next to the demo-device ones.
- **Memory soak (manual, macOS):** the real app streams at 50 SPS for one hour with its window
  visible; the web content process RSS is noted after 2 minutes of warm-up and at the end, and
  must grow by less than 50 MB (FR 4NSVC9). A 10-minute 1000 SPS demo run uses the same
  measure. Both figures go in the PR's manual hardware checks.
  In CI, the `e2e-ui-perf (*)` checks run the WebKit memory bound (`memory.spec.ts`, `MEMORY_TEST=1`)
  as a step of their own with one worker, on Linux (the `e2e-ui-perf` job) and macOS (its
  `e2e-ui-macos` entry) (FR RHBR2B).
- **Web edition (wasm + browser):** `crates/powerz-wasm/tests/` checks the wasm builders and
  decoders against the native session's frames and decodes (parity, byte vectors) and the demo
  meter; `crates/powerz-protocol/tests/wasm_split.rs` and `crates/powerz-sim/tests/wasm_build.rs`
  check the wasm32 builds and the transport-feature split. In Vitest, the browser backend, the
  driver and the transports run against hand-written fake WebUSB / WebHID objects and the demo
  transport; `wasm.smoke.test.ts` loads the built wasm in Node, so `bun run build:wasm` must run
  before `bun run test` (the gate chain does). The driver's closed-command-set test records
  every frame it sends.
- **Pages build e2e (local only):** `bun run --cwd apps/desktop e2e:pages --workers=1` runs
  Playwright (Chromium and WebKit) against `dist-pages` served under `/open-powerz/`: the site
  loads, the demo meter streams, and browsers without WebUSB/WebHID get the not-supported
  screen. Run `bun run build:pages` first. No CI job or deploy runs it yet; run it before a
  release.
- **Visual checks (blocking):** `/dev-process-toolkit:visual-check` screenshots for every UI
  FR — light and dark, ~900 and ~1600 px wide, demo device streaming and no device — read
  and fixed before the FR is done.
- **Future (Linux CI):** expose the simulator as a real USB device (dummy_hcd + FunctionFS
  gadget, or USB/IP) so the nusb bulk path is tested end to end.

## 4. Coverage Targets
| Layer   | Target | Minimum |
|---------|--------|---------|
| `powerz-protocol` decode/framing | >=90%  | 80%     |
| Desktop backend (batch, history, stats, recording) | >=85% | 75% |
| Overall | >=75%  | 65%     |

## 5. Test Data
Byte-vector fixtures written in our own files (hex text plus a comment naming the source and
firmware version). Serial numbers and UIDs in device captures are redacted before they are committed.
