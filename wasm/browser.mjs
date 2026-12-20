export async function readBinary() {
  const response = await fetch(new URL("./foil.wasm", import.meta.url));
  if (!response.ok) {
    throw new Error(`Loading foil.wasm failed (HTTP ${response.status}). Check the asset URL.`);
  }
  return response.arrayBuffer();
}

export function listen(run) {
  self.onmessage = event => run(event.data, (message, transfer) => self.postMessage(message, transfer));
}
