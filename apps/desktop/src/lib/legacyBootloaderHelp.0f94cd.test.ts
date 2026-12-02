// FR 0F94CD (AC .2, .3): the old-bootloader path was flashed on one real meter with
// bootloader 2.1, so the UI copy of the engine's refusal and the mock backend's connect
// refusal say so instead of "tested only in simulation". That the UI copy equals the
// engine text is pinned by legacyBootloaderHelp.bkse70.test.ts.
import { describe, expect, it } from "vitest";
import type { DeviceListing } from "./backend";
import { LEGACY_BOOTLOADER_HELP } from "./deviceDetails";
import { MockBackend } from "./mockBackend";

const TESTED = "tested on one real meter with bootloader 2.1";
const STALE = "tested only in simulation";
const CAVEAT = "a retry after a failed run and a start from the application are not yet verified";

async function connectRefusal(): Promise<string> {
  const backend = new MockBackend("legacy-bootloader");
  const meter: DeviceListing | undefined = (await backend.listDevices()).find(
    (d) => d.mode === "legacy_bootloader",
  );
  if (meter === undefined) throw new Error("the mock lists no old-bootloader meter");
  const connected = Symbol("connected");
  // The mock rejects with the backend's IPC error shape ({ kind, message, hint }), not an Error.
  const err: unknown = await backend
    .connect(meter.id, 50, () => {})
    .then(
      () => connected,
      (e: unknown) => e,
    );
  if (err === connected) throw new Error("the mock connected to the old-bootloader meter");
  const message = (err as { message?: unknown } | null)?.message;
  if (typeof message !== "string") throw new Error(`no message on the refusal: ${String(err)}`);
  return message;
}

describe("old-bootloader texts after the field run (0F94CD)", () => {
  it("the UI copy of the refusal says tested on one real meter with bootloader 2.1 (AC .2)", () => {
    expect(LEGACY_BOOTLOADER_HELP).toContain(TESTED);
  });

  it("the UI copy of the refusal no longer says tested only in simulation (AC .2)", () => {
    expect(LEGACY_BOOTLOADER_HELP).not.toContain(STALE);
  });

  it("the mock connect refusal says tested on one real meter with bootloader 2.1 (AC .3)", async () => {
    expect(await connectRefusal()).toContain(
      `An experimental update, ${TESTED} (${CAVEAT}), is available from the CLI`,
    );
  });

  it("the mock connect refusal no longer says tested only in simulation (AC .3)", async () => {
    expect(await connectRefusal()).not.toContain(STALE);
  });

  it("the UI copy of the refusal names both open questions (PR #24 review)", () => {
    expect(LEGACY_BOOTLOADER_HELP).toContain(CAVEAT);
  });
});
