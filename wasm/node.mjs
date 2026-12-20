import { readFile } from "node:fs/promises";
import { workerData, parentPort } from "node:worker_threads";

export function readBinary() {
  return readFile(new URL("./foil.wasm", import.meta.url));
}

export function listen(run) {
  run(workerData, (message, transfer) => parentPort.postMessage(message, transfer));
}
