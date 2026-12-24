import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const appSource = await readFile(new URL("../src/App.svelte", import.meta.url), "utf8");
const packageJson = JSON.parse(
  await readFile(new URL("../package.json", import.meta.url), "utf8"),
);
const tauriConfig = JSON.parse(
  await readFile(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8"),
);

test("About uses the packaged Tauri version instead of a hardcoded prerelease", () => {
  assert.match(appSource, /import\s*\{\s*getVersion\s*\}\s*from\s*["']@tauri-apps\/api\/app["']/);
  assert.match(appSource, /getVersion\(\)/);
  assert.match(appSource, /AppCord\{appVersion/);
  assert.doesNotMatch(appSource, /AppCord\s+\d+\.\d+\.\d+(?:[- ]Beta(?:\.|\s*)?\d+)?/i);
});

test("frontend and Tauri package versions agree", () => {
  assert.equal(packageJson.version, tauriConfig.version);
});
