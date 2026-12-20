export function runWorker(request, transfer) {
  return new Promise((resolve, reject) => {
    const worker = new Worker(new URL("./worker.mjs", import.meta.url), { type: "module" });
    worker.onmessage = event => {
      worker.terminate();
      resolve(event.data);
    };
    worker.onerror = event => {
      worker.terminate();
      reject(new Error(event.message || "Cannot start foil worker. Check the worker URL."));
    };
    try {
      worker.postMessage(request, transfer);
    } catch (error) {
      worker.terminate();
      reject(error);
    }
  });
}
