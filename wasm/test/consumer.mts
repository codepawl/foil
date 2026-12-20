import { loadFoil, type UvResult } from "@codepawlhq/foil";
import { unwrap, optimize, pack } from "@codepawlhq/foil/three";
import { PlaneGeometry, type BufferGeometry } from "three";

const input = new PlaneGeometry();
const result: BufferGeometry = await unwrap(input, {
  channel: "uv1", worker: true, preset: "fewer-islands", front: "-z",
});
await optimize(result, { sourceChannel: "uv1", channel: "uv2" });
await pack(input, { resolution: 512, marginPx: 8 });
// @ts-expect-error A UV channel cannot replace positions.
await unwrap(input, { channel: "position" });

const foil = await loadFoil();
const triangle = { positions: [0,0,0, 1,0,0, 0,1,0], faces: [0,1,2] };
const atlas: UvResult = foil.unwrapAndPack({ ...triangle, preset: "low-stretch", symmetry: "off" });
// @ts-expect-error Symmetry accepts an axis or "off".
await unwrap(input, { symmetry: true });
// @ts-expect-error Only unwrap accepts a preset.
await pack(input, { preset: "compact" });
const cornerUvs = new Float32Array(6);
foil.packUvs({ ...triangle, cornerUvs });
foil.optimizeUvs({ ...triangle, cornerUvs });
// @ts-expect-error Existing UVs are required for packing.
foil.packUvs(triangle);
const pinnedCorners = new Uint8Array([0, 1, 0]);
const selectedFaces = [0, 1] as const;
await unwrap(input, { selectedFaces, sourceChannel: "uv", splitByMaterial: true, worker: true });
await pack(input, { materialIds: new Uint16Array([1, 2]), lockRotation: true });
await optimize(input, { selectedFaces, splitByMaterial: true });
foil.unwrapAndPack({ ...triangle, cornerUvs, pinnedCorners, materialIds: [1] });
foil.packUvs({ ...triangle, cornerUvs, lockRotation: true, pinnedCorners });
foil.optimizeUvs({ ...triangle, cornerUvs, pinnedCorners });
// @ts-expect-error Use sourceChannel with the Three.js adapter.
await unwrap(input, { cornerUvs });
// @ts-expect-error Optimization has no packing step.
await optimize(input, { lockRotation: true });
// @ts-expect-error The pin mask contains numbers.
foil.optimizeUvs({ ...triangle, cornerUvs, pinnedCorners: [false, true, false] });
