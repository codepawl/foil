import { readBinary } from "#platform";
import { loadFoilWasm } from "./foil.mjs";

export { loadFoilWasm, loadFoilWasmSync } from "./foil.mjs";

let engine;

export function loadFoil() {
  engine ??= readBinary().then(loadFoilWasm).catch(error => {
    engine = undefined;
    throw error;
  });
  return engine;
}
