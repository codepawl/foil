import { loadFoil, type UvResult } from "@codepawlhq/foil";
import { unwrap, optimize, pack } from "@codepawlhq/foil/three";
import { PlaneGeometry, type BufferGeometry } from "three";

const input = new PlaneGeometry();
const result: BufferGeometry = await unwrap(input, { channel: "uv1", worker: true });
await optimize(result, { sourceChannel: "uv1", channel: "uv2" });
await pack(input, { resolution: 512, marginPx: 8 });
// @ts-expect-error A UV channel cannot replace positions.
await unwrap(input, { channel: "position" });

const foil = await loadFoil();
const triangle = { positions: [0,0,0, 1,0,0, 0,1,0], faces: [0,1,2] };
const atlas: UvResult = foil.unwrapAndPack(triangle);
const cornerUvs = new Float32Array(6);
foil.packUvs({ ...triangle, cornerUvs });
foil.optimizeUvs({ ...triangle, cornerUvs });
// @ts-expect-error Existing UVs are required for packing.
foil.packUvs(triangle);
