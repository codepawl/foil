import { listen } from "#platform";
import { loadFoil } from "./index.mjs";

listen(async ({ method, input }, send) => {
  try {
    const foil = await loadFoil();
    const result = foil[method](input);
    const layouts = Array.isArray(result) ? result : [result];
    const transfer = layouts.flatMap(layout => layout.uvs ? [layout.uvs.buffer, layout.faceUvs.buffer] : []);
    send(result, transfer);
  } catch (error) {
    send({ error: error.message });
  }
});
