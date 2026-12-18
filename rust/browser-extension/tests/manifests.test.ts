import assert from "node:assert/strict";
import { access, readFile } from "node:fs/promises";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const FORBIDDEN_PERMISSIONS = [
  "cookies",
  "history",
  "tabs",
  "webRequest",
  "webRequestBlocking",
  "<all_urls>",
  "http://*/*",
  "https://*/*",
  "clipboardRead",
];

for (const target of ["chromium", "firefox"] as const) {
  test(`built ${target} manifest enforces least-privilege permissions and ships all assets`, async () => {
    const bundleDir = path.join(rootDir, "dist", target);
    const raw = await readFile(path.join(bundleDir, "manifest.json"), "utf8");
    const manifest = JSON.parse(raw) as {
      manifest_version: number;
      permissions: string[];
      optional_permissions: string[];
      background: { service_worker?: string; scripts?: string[] };
      action: { default_popup: string };
      browser_specific_settings?: { gecko?: { id?: string } };
    };

    assert.equal(manifest.manifest_version, 3);
    assert.ok(manifest.permissions.includes("nativeMessaging"));
    assert.ok(manifest.permissions.includes("contextMenus"));
    assert.ok(manifest.permissions.includes("activeTab"));
    assert.deepEqual(manifest.optional_permissions, ["downloads"]);
    for (const forbidden of FORBIDDEN_PERMISSIONS) {
      assert.equal(
        manifest.permissions.includes(forbidden),
        false,
        `${target} manifest must not request ${forbidden}`
      );
    }

    if (target === "chromium") {
      assert.equal(manifest.background.service_worker, "background.js");
    } else {
      assert.deepEqual(manifest.background.scripts, ["background.js"]);
      assert.equal(
        manifest.browser_specific_settings?.gecko?.id,
        "jdownloader-companion@jdownloader-rs.local"
      );
    }

    for (const asset of [
      "background.js",
      "popup.js",
      "collector_ui.js",
      "protocol.js",
      "collector.js",
      "handoff.js",
      "browser_api.js",
      "page_extract.js",
      "popup.html",
      "collector.html",
      "styles.css",
    ]) {
      await access(path.join(bundleDir, asset));
    }
  });
}
