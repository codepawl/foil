import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const source = fileURLToPath(new URL(".", import.meta.url));
const consumer = mkdtempSync(join(tmpdir(), "foil-consumer-"));
const npm = process.env.npm_execpath;

function runNpm(cwd, ...args) {
  if (npm) {
    execFileSync(process.execPath, [npm, ...args], { cwd, stdio: "inherit" });
  } else {
    execFileSync("npm", args, { cwd, stdio: "inherit", shell: process.platform === "win32" });
  }
}

try {
  runNpm(source, "pack", "--pack-destination", consumer);
  const archive = readdirSync(consumer).find(file => file.endsWith(".tgz"));
  runNpm(consumer, "install", "--ignore-scripts", "--no-audit", "--no-fund", "--no-save",
    "./" + archive, "three@0.187.0", "@types/three@0.187.0", "typescript@5.9.3");
  for (const file of ["consumer.mts", "consumer.mjs"]) {
    copyFileSync(join(source, "test", file), join(consumer, file));
  }
  const options = { cwd: consumer, stdio: "inherit" };
  execFileSync(process.execPath, ["node_modules/typescript/bin/tsc", "--strict", "--noEmit",
    "--module", "NodeNext", "--target", "ES2022", "consumer.mts"], options);
  execFileSync(process.execPath, ["--test", "consumer.mjs"], options);
} finally {
  rmSync(consumer, { recursive: true, force: true });
}
