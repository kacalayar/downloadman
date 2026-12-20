import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const srcDir = path.join(__dirname, "src");
const manifestsDir = path.join(__dirname, "manifests");
const distDir = path.join(__dirname, "dist");

const targets = ["chrome", "firefox"];

function copyRecursive(from, to) {
  fs.mkdirSync(to, { recursive: true });
  for (const entry of fs.readdirSync(from, { withFileTypes: true })) {
    const srcPath = path.join(from, entry.name);
    const dstPath = path.join(to, entry.name);
    if (entry.isDirectory()) {
      copyRecursive(srcPath, dstPath);
    } else {
      fs.copyFileSync(srcPath, dstPath);
    }
  }
}

for (const target of targets) {
  const out = path.join(distDir, target);
  fs.rmSync(out, { recursive: true, force: true });
  copyRecursive(srcDir, out);

  const manifestSrc = path.join(manifestsDir, `${target}.json`);
  const manifestRaw = fs.readFileSync(manifestSrc, "utf8");
  const parsed = JSON.parse(manifestRaw);

  if (parsed.manifest_version !== 3) {
    throw new Error(`${target} manifest must be Manifest V3`);
  }

  fs.writeFileSync(path.join(out, "manifest.json"), JSON.stringify(parsed, null, 2) + "\n");
  console.log(`Built extension/${path.relative(__dirname, out)} (${parsed.name} v${parsed.version})`);
}
