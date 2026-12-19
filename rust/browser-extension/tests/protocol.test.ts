import assert from "node:assert/strict";
import test from "node:test";
import {
  buildRequest,
  cleanupPackageName,
  hasCapability,
  isValidResponseEnvelope,
  PROTOCOL_VERSION,
  validateAttentionId,
  validateHttpUrl,
} from "../src/protocol.ts";

test("validateHttpUrl accepts clean http/https and rejects unsafe schemes or credentials", () => {
  assert.equal(
    validateHttpUrl("https://example.test/files/a.zip"),
    "https://example.test/files/a.zip"
  );
  assert.equal(
    validateHttpUrl("/dl/item.bin", "https://example.test/page/"),
    "https://example.test/dl/item.bin"
  );
  assert.equal(validateHttpUrl("javascript:alert(1)"), null);
  assert.equal(validateHttpUrl("file:///etc/passwd"), null);
  assert.equal(validateHttpUrl("data:text/plain;base64,QQ=="), null);
  assert.equal(validateHttpUrl("https://user:pass@example.test/a.bin"), null);
  assert.equal(validateHttpUrl("https://example.test/a.bin\nrm -rf /"), null);
});

test("cleanupPackageName strips trailing domain suffix and rejects path traversal", () => {
  assert.equal(cleanupPackageName("Ubuntu ISO - example.org"), "Ubuntu ISO");
  assert.equal(cleanupPackageName("Clean Package"), "Clean Package");
  assert.equal(cleanupPackageName("../escape"), null);
  assert.equal(cleanupPackageName("nested/path"), null);
  assert.equal(cleanupPackageName("   "), null);
});

test("buildRequest and isValidResponseEnvelope enforce protocol version and shape", () => {
  const req = buildRequest({ op: "ping" }, "req-1");
  assert.deepEqual(req, {
    version: PROTOCOL_VERSION,
    id: "req-1",
    request: { op: "ping" },
  });
  assert.equal(
    isValidResponseEnvelope({
      version: PROTOCOL_VERSION,
      id: "req-1",
      ok: true,
      payload: {
        kind: "pong",
        host_version: "0.1.0",
        capabilities: { supported: ["linkgrabber"], unavailable: ["media_pipeline"] },
      },
    }),
    true
  );
  assert.equal(isValidResponseEnvelope({ version: 99, id: "x", ok: true, payload: { kind: "pong" } }), false);
  assert.equal(isValidResponseEnvelope(null), false);
  assert.equal(
    hasCapability(
      { supported: ["linkgrabber"], unavailable: ["media_pipeline"] },
      "media_pipeline"
    ),
    false
  );
  assert.equal(
    hasCapability(
      { supported: ["linkgrabber"], unavailable: ["media_pipeline"] },
      "linkgrabber"
    ),
    true
  );
});

test("validateAttentionId accepts job/link ids and rejects traversal or arbitrary commands", () => {
  assert.equal(validateAttentionId("job:1"), true);
  assert.equal(validateAttentionId("link:42"), true);
  assert.equal(validateAttentionId("job:0"), false);
  assert.equal(validateAttentionId("../etc/passwd"), false);
  assert.equal(validateAttentionId("job:1;rm -rf /"), false);
  assert.equal(validateAttentionId(""), false);
});
