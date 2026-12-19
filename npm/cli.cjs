#!/usr/bin/env node
const { spawnSync } = require("node:child_process");
const { join } = require("node:path");
const args = process.argv.slice(2);
const binary = join(__dirname, "so-tools.exe");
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
