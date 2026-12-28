import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const root = process.cwd();
const cargoTomlPath = path.join(root, "src-tauri/Cargo.toml");
const opaqueConfPath = path.join(root, "src-tauri/tauri.opaque.conf.json");

const originalCargoToml = fs.readFileSync(cargoTomlPath, "utf8");
const opaqueConf = fs.readFileSync(opaqueConfPath, "utf8");
const strippedCargoToml = originalCargoToml.replace(', "macos-private-api"', "");

if (strippedCargoToml === originalCargoToml) {
  console.error('Could not find `, "macos-private-api"` in src-tauri/Cargo.toml.');
  process.exit(1);
}

const extraArgs = process.argv.slice(2);
let status = 1;
try {
  fs.writeFileSync(cargoTomlPath, strippedCargoToml, "utf8");
  const result = spawnSync(
    "cargo",
    ["check", "--manifest-path", "src-tauri/Cargo.toml", ...extraArgs],
    {
      cwd: root,
      stdio: "inherit",
      env: {
        ...process.env,
        TAURI_CONFIG: opaqueConf,
      },
    },
  );
  status = result.status ?? 1;
} finally {
  fs.writeFileSync(cargoTomlPath, originalCargoToml, "utf8");
}

process.exit(status);
