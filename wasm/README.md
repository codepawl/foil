# @codepawl/foil

`foil` generates UVs, packs existing islands and optimizes existing UVs. The package includes WebAssembly and TypeScript declarations.

## Three.js

The adapter returns a new indexed `BufferGeometry`. It keeps the original `uv` channel and writes to `uv1` by default.

```js
import { unwrap, pack, optimize } from "@codepawl/foil/three";

const atlas = await unwrap(mesh.geometry, { resolution: 2048, marginPx: 4, worker: true });
const packed = await pack(mesh.geometry, { sourceChannel: "uv", channel: "uv2" });
const relaxed = await optimize(mesh.geometry, { sourceChannel: "uv", channel: "uv3" });
```

Install `three` alongside this package for the adapter. TypeScript projects also need matching `@types/three` declarations.

- `unwrap` chooses seams and packs the result. Pass `forcedSeams` as vertex index pairs or `faceGroups` as one polygon ID per triangle.
- `pack` fits existing islands into one texture. It keeps their shapes.
- `optimize` adjusts UVs inside each island. It keeps the boundary fixed.

For unwrapping, use a margin of at least one pixel and a resolution of at least 64.
Packing rounds the gutter to an even number of cells on a 1024 grid, between 2 and 16 cells.

The adapter processes all triangles, including triangles outside the draw range. It copies vertex attributes, morph targets, material groups and the draw range. It splits vertices at new UV seams. It accepts indexed and nonindexed geometry with Float32 positions, including interleaved attributes. Convert half floats to Float32 before use. Instancing and indirect draws need a regular geometry first.

Choose `uv`, `uv1`, `uv2` or `uv3` for either channel. If the output channel already exists, select another channel or set `overwrite: true`. Overwriting `uv` in the result can invalidate existing tangents. Recompute them before normal mapping.

`worker: true` runs the solver in a separate worker for each call. Leave the input unchanged until the promise resolves. The default runs the solver on the calling thread. Browser builds need a bundler that handles module workers and `new URL` assets.

## Typed arrays

The core entry point works without Three.js.

```js
import { loadFoil } from "@codepawl/foil";

const foil = await loadFoil();
const mesh = {
  positions: new Float32Array([0,0,0, 1,0,0, 0,1,0]),
  faces: new Uint32Array([0,1,2]),
};
const { uvs, faceUvs, stats } = foil.unwrapAndPack(mesh);
const cornerUvs = new Float32Array([0,0, 1,0, 0,1]);
const packed = foil.packUvs({ ...mesh, cornerUvs });
const relaxed = foil.optimizeUvs({ ...mesh, cornerUvs });
```

Each `faceUvs` entry indexes one pair in `uvs`. The entries follow the same corner order as `faces`. Each input corner needs two numbers in `cornerUvs`. For a custom loader, pass bytes or a compiled WebAssembly module to `loadFoilWasm` or `loadFoilWasmSync`.
