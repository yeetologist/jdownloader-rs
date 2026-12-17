import { copyFile, mkdir, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { stripTypeScriptTypes } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const srcDir = path.join(rootDir, "src");
const uiDir = path.join(rootDir, "ui");
const manifestsDir = path.join(rootDir, "manifests");
const distDir = path.join(rootDir, "dist");

const targets = [
  { name: "chromium", manifest: "chromium-mv3.json" },
  { name: "firefox", manifest: "firefox-mv3.json" },
];

async function compileSources(outDir) {
  const entries = await readdir(srcDir);
  for (const entry of entries) {
    if (!entry.endsWith(".ts")) {
      continue;
    }
    const source = await readFile(path.join(srcDir, entry), "utf8");
    const stripped = stripTypeScriptTypes(source, { mode: "strip" });
    const rewritten = stripped.replaceAll(/from\s+["'](\.[^"']+)\.ts["']/g, 'from "$1.js"');
    const outName = entry.replace(/\.ts$/, ".js");
    await writeFile(path.join(outDir, outName), rewritten, "utf8");
  }
}

async function copyUiAssets(outDir) {
  const entries = await readdir(uiDir);
  for (const entry of entries) {
    await copyFile(path.join(uiDir, entry), path.join(outDir, entry));
  }
}

async function build() {
  await rm(distDir, { recursive: true, force: true });
  for (const target of targets) {
    const outDir = path.join(distDir, target.name);
    await mkdir(outDir, { recursive: true });
    await compileSources(outDir);
    await copyUiAssets(outDir);
    await copyFile(
      path.join(manifestsDir, target.manifest),
      path.join(outDir, "manifest.json")
    );
  }
  console.log("Built extension bundles: dist/chromium and dist/firefox");
}

await build();
