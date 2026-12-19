#!/usr/bin/env node
const { spawnSync } = require("node:child_process");
const { join } = require("node:path");
const result = spawnSync(join(__dirname, "so-tools.exe"), process.argv.slice(2), {
  stdio: "inherit",
});
if (result.error) console.error(result.error.message);
process.exitCode = result.status ?? 1;
