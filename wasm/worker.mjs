import { listen } from "#platform";
import { loadFoil } from "./index.mjs";

listen(async ({ method, input }, send) => {
  try {
    const foil = await loadFoil();
    const result = foil[method](input);
    send(result, [result.uvs.buffer, result.faceUvs.buffer]);
  } catch (error) {
    send({ error: error.message });
  }
});
