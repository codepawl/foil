import { copyFile } from "node:fs/promises";

const modulePath = "../target/wasm32-unknown-unknown/release/foil_wasm.wasm";
await copyFile(new URL(modulePath, import.meta.url), new URL("./foil.wasm", import.meta.url));
await copyFile(new URL("../LICENSE", import.meta.url), new URL("./LICENSE", import.meta.url));
