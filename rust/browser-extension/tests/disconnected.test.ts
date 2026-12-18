import assert from "node:assert/strict";
import test from "node:test";
import { sendNativeRequest } from "../src/browser_api.ts";
import { buildRequest, PROTOCOL_VERSION } from "../src/protocol.ts";

test("sendNativeRequest handles disconnected host and malformed replies gracefully", async () => {
  const disconnectedApi = {
    runtime: {
      sendNativeMessage: async () => {
        throw new Error("Specified native messaging host not found.");
      },
    },
  } as unknown as Parameters<typeof sendNativeRequest>[1];

  const r1 = await sendNativeRequest(buildRequest({ op: "ping" }, "d-1"), disconnectedApi);
  assert.equal(r1.connected, false);
  assert.equal(r1.response, null);
  assert.match(r1.error ?? "", /not found/i);

  const malformedApi = {
    runtime: {
      sendNativeMessage: async () => ({ unexpected: true }),
    },
  } as unknown as Parameters<typeof sendNativeRequest>[1];

  const r2 = await sendNativeRequest(buildRequest({ op: "ping" }, "d-2"), malformedApi);
  assert.equal(r2.connected, false);
  assert.equal(r2.response, null);
  assert.match(r2.error ?? "", /Malformed/i);

  const okApi = {
    runtime: {
      sendNativeMessage: async () => ({
        version: PROTOCOL_VERSION,
        id: "d-3",
        ok: true,
        payload: {
          kind: "pong",
          host_version: "0.1.0",
          capabilities: { supported: ["linkgrabber"], unavailable: ["media_pipeline"] },
        },
      }),
    },
  } as unknown as Parameters<typeof sendNativeRequest>[1];

  const r3 = await sendNativeRequest(buildRequest({ op: "ping" }, "d-3"), okApi);
  assert.equal(r3.connected, true);
  assert.equal(r3.response?.ok, true);
});
