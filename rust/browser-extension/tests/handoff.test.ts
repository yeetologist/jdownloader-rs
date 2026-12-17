import assert from "node:assert/strict";
import test from "node:test";
import { processDownloadHandoff, type HandoffEnvironment } from "../src/handoff.ts";
import { PROTOCOL_VERSION } from "../src/protocol.ts";

function baseEnv(overrides: Partial<HandoffEnvironment> = {}): {
  env: HandoffEnvironment;
  cancelled: number[];
  sent: number;
} {
  const state = { cancelled: [] as number[], sent: 0 };
  const env: HandoffEnvironment = {
    isEnabled: async () => true,
    hasDownloadsPermission: async () => true,
    confirmHandoff: async () => true,
    sendNative: async (req) => {
      state.sent += 1;
      return {
        version: PROTOCOL_VERSION,
        id: req.id,
        ok: true,
        payload: {
          kind: "submitted",
          accepted: true,
          accepted_count: 1,
          duplicate_count: 0,
          intent: "download",
          target: "queue",
          handoff_download_id: 77,
        },
      };
    },
    cancelBrowserDownload: async (id) => {
      state.cancelled.push(id);
    },
    ...overrides,
  };
  return { env, cancelled: state.cancelled, get sent() { return state.sent; } };
}

test("handoff skips when disabled or permission missing and never cancels", async () => {
  const disabled = baseEnv({ isEnabled: async () => false });
  const r1 = await processDownloadHandoff(
    { id: 77, url: "https://example.test/file.bin", state: "in_progress" },
    disabled.env
  );
  assert.equal(r1.status, "skipped");
  assert.equal(disabled.cancelled.length, 0);

  const noPerm = baseEnv({ hasDownloadsPermission: async () => false });
  const r2 = await processDownloadHandoff(
    { id: 77, url: "https://example.test/file.bin", state: "in_progress" },
    noPerm.env
  );
  assert.equal(r2.status, "skipped");
  assert.equal(noPerm.cancelled.length, 0);
});

test("handoff never cancels browser download when declined, disconnected, or rejected", async () => {
  const declined = baseEnv({ confirmHandoff: async () => false });
  const r1 = await processDownloadHandoff(
    { id: 77, url: "https://example.test/file.bin", state: "in_progress" },
    declined.env
  );
  assert.equal(r1.status, "declined");
  assert.equal(declined.cancelled.length, 0);

  const disconnected = baseEnv({
    sendNative: async () => {
      throw new Error("Native host has exited");
    },
  });
  const r2 = await processDownloadHandoff(
    { id: 77, url: "https://example.test/file.bin", state: "in_progress" },
    disconnected.env
  );
  assert.equal(r2.status, "fallback");
  assert.equal(disconnected.cancelled.length, 0);

  const rejected = baseEnv({
    sendNative: async (req) => ({
      version: PROTOCOL_VERSION,
      id: req.id,
      ok: true,
      payload: {
        kind: "submitted",
        accepted: false,
        accepted_count: 0,
        duplicate_count: 0,
        intent: "download",
        target: "queue",
        handoff_download_id: 77,
      },
    }),
  });
  const r3 = await processDownloadHandoff(
    { id: 77, url: "https://example.test/file.bin", state: "in_progress" },
    rejected.env
  );
  assert.equal(r3.status, "fallback");
  assert.equal(rejected.cancelled.length, 0);
});

test("handoff cancels browser download ONLY after confirmed host acceptance", async () => {
  const accepted = baseEnv();
  const res = await processDownloadHandoff(
    { id: 77, url: "https://example.test/file.bin", filename: "file.bin", state: "in_progress" },
    accepted.env
  );
  assert.deepEqual(res, { status: "handed_off", downloadId: 77 });
  assert.deepEqual(accepted.cancelled, [77]);
});
