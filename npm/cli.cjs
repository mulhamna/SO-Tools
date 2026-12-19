#!/usr/bin/env node
const { spawnSync } = require("node:child_process");
const { join } = require("node:path");
const args = process.argv.slice(2);
const executables = { x64: "so-tools.exe", ia32: "so-tools-x86.exe", arm64: "so-tools-arm64.exe" };
const executable = executables[process.arch];
if (!executable) {
  console.error(`Arsitektur Node.js tidak didukung: ${process.arch}`);
  process.exit(1);
}
const binary = join(__dirname, executable);
const options = { stdio: "inherit" };
let result;
if (args.length === 1 && args[0] === "update") {
  result = spawnSync("cmd.exe", ["/d", "/c", "npm install -g @mulham28/so-tools@latest --registry=https://registry.npmjs.org"], options);
  if (result.status === 0) result = spawnSync(binary, ["--refresh-installed"], options);
} else {
  result = spawnSync(binary, args, options);
}
if (result.error) console.error(result.error.message);
process.exitCode = result.status ?? 1;
