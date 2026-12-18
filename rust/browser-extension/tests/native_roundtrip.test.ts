import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { access, mkdtemp, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  buildRequest,
  isValidResponseEnvelope,
  MAX_INBOUND_BYTES,
  type RequestEnvelope,
  type ResponseEnvelope,
} from "../src/protocol.ts";

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const targetDir =
  process.env.CARGO_TARGET_DIR || path.resolve(rootDir, "..", "target");
const binExt = process.platform === "win32" ? ".exe" : "";
const hostBin = path.join(targetDir, "debug", `jd-browser-host${binExt}`);
const cliBin = path.join(targetDir, "debug", `jd-cli${binExt}`);

function encodeFrame(message: unknown): Buffer {
  const body = Buffer.from(JSON.stringify(message), "utf8");
  const header = Buffer.alloc(4);
  header.writeUInt32LE(body.length, 0);
  return Buffer.concat([header, body]);
}

function decodeFrames(buffer: Buffer): ResponseEnvelope[] {
  const out: ResponseEnvelope[] = [];
  let offset = 0;
  while (offset + 4 <= buffer.length) {
    const len = buffer.readUInt32LE(offset);
    offset += 4;
    assert.ok(offset + len <= buffer.length, "truncated response frame");
    const parsed: unknown = JSON.parse(buffer.subarray(offset, offset + len).toString("utf8"));
    assert.ok(isValidResponseEnvelope(parsed));
    out.push(parsed);
    offset += len;
  }
  return out;
}

async function runHost(
  args: string[],
  input: Buffer
): Promise<{ code: number | null; stdout: Buffer; stderr: string }> {
  return new Promise((resolve, reject) => {
    const child = spawn(hostBin, args, { stdio: ["pipe", "pipe", "pipe"] });
    const stdoutChunks: Buffer[] = [];
    const stderrChunks: Buffer[] = [];
    child.stdout.on("data", (chunk: Buffer) => stdoutChunks.push(chunk));
    child.stderr.on("data", (chunk: Buffer) => stderrChunks.push(chunk));
    child.on("error", reject);
    child.on("close", (code) => {
      resolve({
        code,
        stdout: Buffer.concat(stdoutChunks),
        stderr: Buffer.concat(stderrChunks).toString("utf8"),
      });
    });
    child.stdin.end(input);
  });
}

test("framed Node-to-Rust Native Messaging round trip against temporary jd-cli state", async () => {
  await access(hostBin);
  await access(cliBin);
  const stateDir = await mkdtemp(path.join(os.tmpdir(), "jd-ext-roundtrip-"));
  try {
    const requests: RequestEnvelope[] = [
      buildRequest({ op: "ping" }, "n-1"),
      buildRequest(
        {
          op: "submit_links",
          items: [{ url: "https://example.test/files/sample.zip" }],
          intent: "download",
          target: "linkgrabber",
          package: "Samples - example.org",
          page_url: "https://example.test/",
        },
        "n-2"
      ),
      buildRequest(
        {
          op: "submit_links",
          items: [{ url: "https://media.example.test/video.mp4" }],
          intent: "media",
          target: "linkgrabber",
        },
        "n-3"
      ),
      buildRequest({ op: "status" }, "n-4"),
    ];
    const input = Buffer.concat(requests.map((req) => encodeFrame(req)));
    const result = await runHost(
      [
        "--state",
        stateDir,
        "--cli",
        cliBin,
        "/tmp/manifest.json",
        "jdownloader-companion@jdownloader-rs.local",
      ],
      input
    );
    assert.equal(result.code, 0, result.stderr);
    const responses = decodeFrames(result.stdout);
    assert.equal(responses.length, 4);
    assert.equal(responses[0]?.payload.kind, "pong");
    assert.equal(responses[1]?.payload.kind, "submitted");
    if (responses[1]?.payload.kind === "submitted") {
      assert.equal(responses[1].payload.accepted, true);
      assert.equal(responses[1].payload.package, "Samples");
    }
    assert.equal(responses[2]?.payload.kind, "submitted");
    if (responses[2]?.payload.kind === "submitted") {
      assert.equal(responses[2].payload.intent, "media");
      assert.ok(responses[2].payload.notice);
    }
    assert.equal(responses[3]?.payload.kind, "status");
    if (responses[3]?.payload.kind === "status") {
      assert.equal(responses[3].payload.grabbed_links.length, 2);
    }

    const oversizedHeader = Buffer.alloc(4);
    oversizedHeader.writeUInt32LE(MAX_INBOUND_BYTES + 1, 0);
    const oversized = await runHost(
      [
        "--state",
        stateDir,
        "--cli",
        cliBin,
        "/tmp/manifest.json",
        "jdownloader-companion@jdownloader-rs.local",
      ],
      oversizedHeader
    );
    assert.notEqual(oversized.code, 0);
    const errFrames = decodeFrames(oversized.stdout);
    assert.equal(errFrames.length, 1);
    assert.equal(errFrames[0]?.ok, false);
  } finally {
    await rm(stateDir, { recursive: true, force: true });
  }
});
