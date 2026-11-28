import fs from "node:fs";
import path from "node:path";

const root = process.cwd();
const errors = [];

function readText(relPath) {
  return fs.readFileSync(path.join(root, relPath), "utf8");
}

function checkVersionParity() {
  const pkg = JSON.parse(readText("package.json"));
  const tauriConf = JSON.parse(readText("src-tauri/tauri.conf.json"));
  const cargoToml = readText("src-tauri/Cargo.toml");
  const cargoMatch = /^version\s*=\s*"([^"]+)"/m.exec(cargoToml);

  const versions = {
    "package.json": pkg.version,
    "src-tauri/tauri.conf.json": tauriConf.version,
    "src-tauri/Cargo.toml": cargoMatch?.[1] ?? "<missing>",
  };

  const unique = new Set(Object.values(versions));
  if (unique.size !== 1) {
    const details = Object.entries(versions)
      .map(([file, ver]) => `${file}=${ver}`)
      .join(", ");
    errors.push(
      `Version mismatch across release manifests (${details}). Update all three files together.`,
    );
  }
}

checkVersionParity();

if (errors.length > 0) {
  for (const err of errors) {
    console.error(`check-repo FAIL: ${err}`);
  }
  process.exit(1);
}

console.log("check-repo ok: release manifests are in sync.");
