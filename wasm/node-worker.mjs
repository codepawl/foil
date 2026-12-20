import { Worker } from "node:worker_threads";

export function runWorker(request, transfer) {
  return new Promise((resolve, reject) => {
    const worker = new Worker(new URL("./worker.mjs", import.meta.url), { workerData: request, transferList: transfer });
    worker.once("message", resolve);
    worker.once("error", reject);
    worker.once("exit", code => reject(new Error(`foil worker exited before sending a result (code ${code}).`)));
  });
}
