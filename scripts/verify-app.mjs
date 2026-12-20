import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { DEFAULT_PREFS, shouldIntercept } from "../extension/src/rules.js";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function read(rel) {
  return fs.readFileSync(path.join(root, rel), "utf8");
}

// 1. Tauri v2 Windows WebView2 deadlock guard:
//    Any #[tauri::command] that opens a window MUST be `async fn`.
const commandsRs = read("src-tauri/src/commands.rs");
const commandBlocks = commandsRs.split("#[tauri::command]").slice(1);
for (const block of commandBlocks) {
  const sigMatch = block.match(/pub\s+(async\s+)?fn\s+(\w+)/);
  assert.ok(sigMatch, `Could not parse command signature in block: ${block.slice(0, 80)}`);
  const [, isAsync, name] = sigMatch;
  const callsWindowOpen =
    /open_new_download_window|open_progress_window|WebviewWindowBuilder/.test(block);
  if (callsWindowOpen) {
    assert.ok(
      isAsync,
      `Tauri command '${name}' opens a WebviewWindow and MUST be 'pub async fn' to prevent Windows WebView2 deadlock!`,
    );
  }
}
console.log(`OK: Verified ${commandBlocks.length} Tauri command signatures (zero sync window-creation deadlocks)`);

// 2. Tray menu UI-thread deadlock guard:
const trayRs = read("src-tauri/src/tray.rs");
const addUrlSection = trayRs.match(/"add_url"\s*=>\s*\{([\s\S]*?)\}/);
assert.ok(addUrlSection, "Could not locate 'add_url' tray menu handler");
assert.ok(
  addUrlSection[1].includes("async_runtime::spawn"),
  "Tray 'add_url' handler MUST spawn window creation off the UI thread!",
);
console.log("OK: Tray 'add_url' spawns window creation off UI thread");

// 3. Tauri startup Tokio runtime guard:
const libRs = read("src-tauri/src/lib.rs");
assert.ok(
  libRs.includes("async_runtime::block_on") && libRs.includes("DownloadManager::open"),
  "DownloadManager::open MUST execute inside tauri::async_runtime::block_on during .setup()",
);
console.log("OK: DownloadManager::open runs inside Tauri async runtime");

// 4. Frontend invoke() <-> Rust generate_handler! parity check:
const tauriTs = read("src/lib/tauri.ts");
const invokes = [...tauriTs.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z0-9_]+)"/g)].map((m) => m[1]);
assert.ok(invokes.length >= 15, "Expected at least 15 invoke() commands in src/lib/tauri.ts");
const handlerMatch = libRs.match(/generate_handler!\[([\s\S]*?)\]/);
assert.ok(handlerMatch, "Could not locate generate_handler![] in src-tauri/src/lib.rs");
const registered = new Set(
  [...handlerMatch[1].matchAll(/commands::([a-z0-9_]+)/g)].map((m) => m[1]),
);
for (const cmd of invokes) {
  assert.ok(registered.has(cmd), `Frontend invokes '${cmd}' which is missing from generate_handler![]`);
}
console.log(`OK: All ${invokes.length} frontend invoke() calls match registered Rust commands`);

// 5. Capabilities coverage check:
const caps = JSON.parse(read("src-tauri/capabilities/default.json"));
for (const needed of ["main", "new-download", "new-download-*", "progress-*"]) {
  assert.ok(caps.windows.includes(needed), `capabilities/default.json missing window pattern '${needed}'`);
}
assert.ok(caps.permissions.includes("core:window:allow-close"), "Missing core:window:allow-close permission");
console.log("OK: Tauri capabilities cover all dynamic window labels");

// 6. Browser extension rules.js scenario tests:
const prefs = { ...DEFAULT_PREFS, excludedHosts: ["skip.example.com"] };
assert.equal(shouldIntercept({ url: "https://cdn.example.com/app.zip", fileSize: 1024 }, prefs), true);
assert.equal(shouldIntercept({ url: "http://cdn.example.com/movie.mkv", fileSize: 0 }, prefs), true);
assert.equal(shouldIntercept({ url: "https://cdn.example.com/doc.pdf", fileSize: 500 }, prefs), true);
assert.equal(shouldIntercept({ url: "https://cdn.example.com/page.html", fileSize: 500 }, prefs), false);
assert.equal(shouldIntercept({ url: "ftp://cdn.example.com/app.zip", fileSize: 1024 }, prefs), false);
assert.equal(shouldIntercept({ url: "https://skip.example.com/app.zip", fileSize: 1024 }, prefs), false);
assert.equal(shouldIntercept({ url: "https://sub.skip.example.com/app.zip", fileSize: 1024 }, prefs), false);
assert.equal(shouldIntercept({ url: "https://cdn.example.com/app.zip", fileSize: 1024 }, { ...prefs, enabled: false }), false);
assert.equal(shouldIntercept({ url: "https://cdn.example.com/app.zip", fileSize: 100 }, { ...prefs, minSizeBytes: 1024 }), false);
assert.equal(shouldIntercept({ url: "https://cdn.example.com/download?id=1", filename: "archive.7z", fileSize: 2048 }, prefs), true);
assert.equal(shouldIntercept({ url: "https://old.example.com/x", finalUrl: "https://cdn.example.com/setup.exe" }, prefs), true);
assert.equal(shouldIntercept({ url: "not-a-valid-url" }, prefs), false);
console.log("OK: Browser extension shouldIntercept() passed 12/12 scenarios");

// 7. Verify video sniffer content script is bundled in both built extensions:
for (const target of ["chrome", "firefox"]) {
  const manifestPath = path.join(root, `extension/dist/${target}/manifest.json`);
  const contentPath = path.join(root, `extension/dist/${target}/content.js`);
  assert.ok(fs.existsSync(contentPath), `Missing ${contentPath}`);
  const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
  assert.ok(
    Array.isArray(manifest.content_scripts) && manifest.content_scripts.length > 0,
    `${target} manifest missing content_scripts for video button`,
  );
  assert.ok(manifest.permissions.includes("webRequest"), `${target} manifest missing webRequest`);
}
console.log("OK: Chrome & Firefox extension packages include floating video button & webRequest sniffer");
