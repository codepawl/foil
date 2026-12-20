import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { loadFoilWasm, loadFoilWasmSync } from "./foil.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "..");
const WASM_PATH = resolve(ROOT, "target/wasm32-unknown-unknown/release/foil_wasm.wasm");

function parseObj(objText) {
  const rawPositions = [];
  const rawFaces = [];
  for (const line of objText.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (trimmed.startsWith("v ")) {
      const parts = trimmed.split(/\s+/);
      rawPositions.push(Number(parts[1]), Number(parts[2]), Number(parts[3]));
    } else if (trimmed.startsWith("f ")) {
      const tokens = trimmed
        .slice(2)
        .trim()
        .split(/\s+/)
        .map((token) => Number.parseInt(token.split("/")[0], 10) - 1);
      for (let corner = 1; corner + 1 < tokens.length; corner++) {
        rawFaces.push(tokens[0], tokens[corner], tokens[corner + 1]);
      }
    }
  }
  return {
    positions: new Float32Array(rawPositions),
    faces: new Uint32Array(rawFaces),
  };
}

function triangleArea3d(positions, vertexA, vertexB, vertexC) {
  const ax = positions[vertexA * 3];
  const ay = positions[vertexA * 3 + 1];
  const az = positions[vertexA * 3 + 2];
  const abx = positions[vertexB * 3] - ax;
  const aby = positions[vertexB * 3 + 1] - ay;
  const abz = positions[vertexB * 3 + 2] - az;
  const acx = positions[vertexC * 3] - ax;
  const acy = positions[vertexC * 3 + 1] - ay;
  const acz = positions[vertexC * 3 + 2] - az;
  const crossX = aby * acz - abz * acy;
  const crossY = abz * acx - abx * acz;
  const crossZ = abx * acy - aby * acx;
  return 0.5 * Math.hypot(crossX, crossY, crossZ);
}

function assertValidUvResult(positions, faces, result, label) {
  assert.equal(result.faceUvs.length, faces.length);
  assert.ok(result.uvs.length >= 6);
  for (let uvCoordIndex = 0; uvCoordIndex < result.uvs.length; uvCoordIndex++) {
    const value = result.uvs[uvCoordIndex];
    assert.ok(Number.isFinite(value), `${label}: Non-finite UV coordinate at index ${uvCoordIndex}`);
    assert.ok(value >= -1e-5 && value <= 1.00001, `${label}: UV coordinate out of [0,1]: ${value}`);
  }

  let flipped = 0;
  const faceCount = faces.length / 3;
  for (let faceIndex = 0; faceIndex < faceCount; faceIndex++) {
    const posA = faces[faceIndex * 3];
    const posB = faces[faceIndex * 3 + 1];
    const posC = faces[faceIndex * 3 + 2];
    if (triangleArea3d(positions, posA, posB, posC) <= 1e-12) {
      continue;
    }
    const uvA = result.faceUvs[faceIndex * 3];
    const uvB = result.faceUvs[faceIndex * 3 + 1];
    const uvC = result.faceUvs[faceIndex * 3 + 2];
    const u0 = result.uvs[uvA * 2];
    const v0 = result.uvs[uvA * 2 + 1];
    const u1 = result.uvs[uvB * 2];
    const v1 = result.uvs[uvB * 2 + 1];
    const u2 = result.uvs[uvC * 2];
    const v2 = result.uvs[uvC * 2 + 1];
    const signedDoubleArea = (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0);
    if (signedDoubleArea <= 0.0) {
      flipped += 1;
    }
  }
  assert.equal(flipped, 0, `${label} produced ${flipped} flipped triangles in WASM`);
}

function makeSubdividedTorus(majorSteps, minorSteps) {
  const majorRadius = 1.0;
  const minorRadius = 0.35;
  const positions = new Float32Array(majorSteps * minorSteps * 3);
  const faces = new Uint32Array(majorSteps * minorSteps * 2 * 3);

  let posOffset = 0;
  for (let majorIndex = 0; majorIndex < majorSteps; majorIndex++) {
    const theta = (2.0 * Math.PI * majorIndex) / majorSteps;
    for (let minorIndex = 0; minorIndex < minorSteps; minorIndex++) {
      const phi = (2.0 * Math.PI * minorIndex) / minorSteps;
      const radial = majorRadius + minorRadius * Math.cos(phi);
      positions[posOffset++] = radial * Math.cos(theta);
      positions[posOffset++] = radial * Math.sin(theta);
      positions[posOffset++] = minorRadius * Math.sin(phi);
    }
  }

  let faceOffset = 0;
  for (let majorIndex = 0; majorIndex < majorSteps; majorIndex++) {
    const nextMajor = (majorIndex + 1) % majorSteps;
    for (let minorIndex = 0; minorIndex < minorSteps; minorIndex++) {
      const nextMinor = (minorIndex + 1) % minorSteps;
      const vert00 = majorIndex * minorSteps + minorIndex;
      const vert10 = nextMajor * minorSteps + minorIndex;
      const vert11 = nextMajor * minorSteps + nextMinor;
      const vert01 = majorIndex * minorSteps + nextMinor;
      faces[faceOffset++] = vert00;
      faces[faceOffset++] = vert10;
      faces[faceOffset++] = vert11;
      faces[faceOffset++] = vert00;
      faces[faceOffset++] = vert11;
      faces[faceOffset++] = vert01;
    }
  }
  return { positions, faces };
}

test("foil-wasm unwraps spot and fandisk cleanly with 0 flips", async () => {
  const wasmBytes = await readFile(WASM_PATH);
  const { unwrapAndPack } = await loadFoilWasm(wasmBytes);

  for (const [meshName, maxCharts] of [
    ["spot", 40],
    ["fandisk", 25],
  ]) {
    const objText = await readFile(resolve(ROOT, `data/meshes/${meshName}.obj`), "utf8");
    const { positions, faces } = parseObj(objText);
    const startMs = performance.now();
    const result = unwrapAndPack({
      positions,
      faces,
      marginPx: 4,
      resolution: 1024,
      sdLimit: 4.2,
    });
    const elapsedMs = performance.now() - startMs;

    assertValidUvResult(positions, faces, result, meshName);
    assert.ok(
      result.stats.chart_count <= maxCharts,
      `${meshName} produced ${result.stats.chart_count} charts > ${maxCharts}`,
    );

    console.log(
      `[WASM] ${meshName}: charts=${result.stats.chart_count}, uvs=${result.uvs.length / 2}, flipped=0, time=${elapsedMs.toFixed(1)}ms`,
    );
  }
});

test("foil-wasm honors forcedSeams and synchronous loading", async () => {
  const wasmBytes = await readFile(WASM_PATH);
  const { unwrapAndPack } = loadFoilWasmSync(wasmBytes);

  const positions = new Float32Array([
    0, 0, 0,
    1, 0, 0,
    2, 0, 0,
    0, 1, 0,
    1, 1, 0,
    2, 1, 0,
    0, 2, 0,
    1, 2, 0,
    2, 2, 0,
  ]);
  const faces = new Uint32Array([
    0, 1, 4, 0, 4, 3,
    1, 2, 5, 1, 5, 4,
    3, 4, 7, 3, 7, 6,
    4, 5, 8, 4, 8, 7,
  ]);
  const forcedSeams = new Uint32Array([1, 4, 4, 7]);
  const result = unwrapAndPack({ positions, faces, forcedSeams });

  assertValidUvResult(positions, faces, result, "forced-plane");
  assert.ok(
    result.stats.chart_count >= 2,
    `Expected >= 2 charts from forced center seam, got ${result.stats.chart_count}`,
  );
});

test("artist settings preserve defaults and split symmetric halves into separate islands", async () => {
  const { unwrapAndPack } = loadFoilWasmSync(await readFile(WASM_PATH));
  const mesh = {
    positions: new Float32Array([-1,0,0, 0,-1,0, 0,1,0, 1,0,0]),
    faces: new Uint32Array([0,1,2, 3,2,1]),
  };
  const original = unwrapAndPack(mesh);
  assert.equal(original.stats.chart_count, 1);
  const balanced = unwrapAndPack({ ...mesh, preset: "balanced", front: "auto", symmetry: "off" });
  assert.deepEqual(balanced.uvs, original.uvs);
  assert.deepEqual(balanced.faceUvs, original.faceUvs);

  for (const preset of ["fewer-islands", "low-stretch", "compact"]) {
    const result = unwrapAndPack({ ...mesh, preset, front: "-z", symmetry: "x" });
    assertValidUvResult(mesh.positions, mesh.faces, result, preset);
    assert.equal(result.stats.chart_count, 2);
    assert.notEqual(result.faceUvs[1], result.faceUvs[5]);
    assert.notEqual(result.faceUvs[2], result.faceUvs[4]);
    const uv = expandCorners(result);
    const reflectionSum = uv[0] + uv[6];
    for (const [left, right] of [[0,3], [1,5], [2,4]]) {
      assert.ok(Math.abs(uv[2 * left] + uv[2 * right] - reflectionSum) < 1e-6);
      assert.ok(Math.abs(uv[2 * left + 1] - uv[2 * right + 1]) < 1e-6);
    }
  }
});

test("foil-wasm handles 50,000-triangle torus in fast mode with 0 flips", async () => {
  const wasmBytes = await readFile(WASM_PATH);
  const { unwrapAndPack } = await loadFoilWasm(wasmBytes);
  // 250 * 100 * 2 = 50,000 triangles, 25,000 vertices.
  const { positions, faces } = makeSubdividedTorus(250, 100);
  assert.equal(faces.length / 3, 50000);

  const startMs = performance.now();
  const result = unwrapAndPack({
    positions,
    faces,
    marginPx: 4,
    resolution: 1024,
    sdLimit: 4.2,
    raysPerEdge: 12,
    fast: true,
  });
  const elapsedMs = performance.now() - startMs;

  assertValidUvResult(positions, faces, result, "torus-50k");
  console.log(
    `[WASM 50k fast] tris=50000, charts=${result.stats.chart_count}, uvs=${result.uvs.length / 2}, flipped=0, time=${elapsedMs.toFixed(1)}ms`,
  );
});

test("packUvs moves two existing islands into the atlas without joining their seam", async () => {
  const { packUvs } = await loadFoilWasm(await readFile(WASM_PATH));
  const positions = new Float32Array([0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0]);
  const faces = new Uint32Array([0, 1, 2, 0, 2, 3]);
  const cornerUvs = new Float32Array([2, 0, 3, 0, 3, 1, 4, 0, 5, 1, 4, 1]);
  const original = cornerUvs.slice();
  const result = packUvs({ positions, faces, cornerUvs, marginPx: 8, resolution: 512 });

  assert.deepEqual(cornerUvs, original);
  assertValidUvResult(positions, faces, result, "packed square");
  assert.equal(result.stats.chart_count, 2);
  assert.notEqual(result.faceUvs[0], result.faceUvs[3]);
  assert.notEqual(result.faceUvs[2], result.faceUvs[4]);
});

test("optimizeUvs moves the interior toward the center and preserves the UV tile", async () => {
  const { optimizeUvs } = loadFoilWasmSync(await readFile(WASM_PATH));
  const positions = [0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0, 0.5, 0.5, 0];
  const faces = [0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4];
  const points = [[2, 0], [3, 0], [3, 1], [2, 1], [2.65, 0.4]];
  const cornerUvs = Float32Array.from(faces.flatMap((vertex) => points[vertex]));
  const pinnedCorners = new Uint8Array(faces.length);
  pinnedCorners[2] = 1;
  const pinned = optimizeUvs({ positions, faces, cornerUvs, pinnedCorners });
  assert.deepEqual(expandCorners(pinned), cornerUvs);
  const result = optimizeUvs({ positions, faces, cornerUvs });

  assert.equal(result.stats.chart_count, 1);
  assert.equal(result.faceUvs.length, faces.length);
  for (const [corner, vertex] of faces.entries()) {
    const offset = result.faceUvs[corner] * 2;
    const uv = result.uvs.subarray(offset, offset + 2);
    if (vertex === 4) {
      assert.ok(Math.hypot(uv[0] - 2.5, uv[1] - 0.5) < 0.01);
    } else {
      assert.deepEqual(Array.from(uv), points[vertex]);
    }
  }
});

test("packUvs and optimizeUvs reject malformed buffers and recover after Rust errors", async () => {
  const { packUvs, optimizeUvs, unwrapAndPack } = loadFoilWasmSync(await readFile(WASM_PATH));
  const mesh = {
    positions: [0, 0, 0, 1, 0, 0, 0, 1, 0],
    faces: [0, 1, 2],
    cornerUvs: [0, 0, 1, 0, 0, 1],
  };
  assert.throws(() => unwrapAndPack({ ...mesh, raysPerEdge: -1 }), /raysPerEdge/);
  assert.throws(() => unwrapAndPack({ ...mesh, marginPx: 0 }), /marginPx/);
  assert.throws(() => unwrapAndPack({ ...mesh, resolution: 32 }), /resolution/);
  assert.throws(() => unwrapAndPack({ ...mesh, sdLimit: NaN }), /sdLimit/);
  assert.throws(() => unwrapAndPack({ ...mesh, preset: "invalid" }), /preset/);
  assert.throws(() => unwrapAndPack({ ...mesh, front: "left" }), /front/);
  assert.throws(() => unwrapAndPack({ ...mesh, symmetry: true }), /symmetry/);
  assert.throws(() => unwrapAndPack({ ...mesh, faceGroups: [1, 2] }), /faceGroups/);
  for (const operation of [packUvs, optimizeUvs]) {
    assert.throws(() => operation({ ...mesh, cornerUvs: [0, 0] }), /cornerUvs/);
    assert.throws(() => operation({ ...mesh, cornerUvs: [0, 0, 1, 0, NaN, 1] }), /finite/);
    assert.throws(() => operation({ ...mesh, faces: [0, 1, 1.5] }), /integer/);
    assert.throws(() => operation({ ...mesh, faces: [0, 1, 3] }), /outside/);
    assert.throws(() => operation({ ...mesh, resolution: 0 }), /resolution/);
    assert.throws(() => operation({ ...mesh, marginPx: -1 }), /marginPx/);
    assert.throws(() => operation({ ...mesh, cornerUvs: [0, 0, 0, 0, 0, 0] }), /area/);
    assertValidUvResult(mesh.positions, mesh.faces, operation(mesh), "valid triangle");
  }
});

function expandCorners({ uvs, faceUvs }) {
  return Float32Array.from({ length: 2 * faceUvs.length }, (_, axis) =>
    uvs[2 * faceUvs[Math.floor(axis / 2)] + (axis % 2)]);
}

const square = {
  positions: [0,0,0, 1,0,0, 1,1,0, 0,1,0],
  faces: [0,1,2, 0,2,3],
};

const squareUvs = { ...square, cornerUvs: [0,0, 1,0, 1,1, 0,0, 1,1, 0,1] };

test("UV tools reject malformed JSON and oversized buffers before reading past the allocation", async () => {
  const { instance } = await WebAssembly.instantiate(await readFile(WASM_PATH));
  const { memory, uv_tools_json, alloc_bytes, free_bytes } = instance.exports;
  const pointer = alloc_bytes(1);
  new Uint8Array(memory.buffer)[pointer] = 123; // Incomplete JSON object.
  for (const length of [0, 1, 64 * 1024 * 1024 + 1]) {
    const output = uv_tools_json(pointer, length);
    const header = new DataView(memory.buffer, output, 20);
    assert.equal(header.getUint32(4, true), 1);
    assert.equal(header.getUint32(0, true), 20 + header.getUint32(16, true));
    free_bytes(output, header.getUint32(0, true));
  }
  free_bytes(pointer, 1);
});

test("diagnostics map stretch, overlap and winding to the source triangles", async () => {
  const foil = loadFoilWasmSync(await readFile(WASM_PATH));
  const report = foil.diagnoseUvs({ ...squareUvs, resolution: 512 });
  assert.equal(report.islandCount, 1);
  assert.equal(report.overlapPairs, 0);
  assert.equal(report.closePairs, 0);
  assert.equal(report.density, 512);
  assert.equal(report.faces.length, 2);
  for (const face of report.faces) {
    assert.equal(face.stretch, 1);
    assert.equal(face.flags, 0);
    assert.equal(face.density, report.density);
  }
  const stretched = foil.diagnoseUvs({
    ...square, cornerUvs: [0,0, 1,0, 1,0.25, 0,0, 1,0.25, 0,0.25], stretchLimit: 2,
  });
  assert.ok(stretched.faces.every(face => (face.flags & 32) && Math.abs(face.stretch - 4) < 1e-6));
  const overlap = foil.diagnoseUvs({ ...square, cornerUvs: [0,0, 1,0, 1,1, 0,0, 1,1, 1,0] });
  assert.equal(overlap.overlapPairs, 1);
  assert.ok(overlap.faces.every(face => face.flags & 4));
  assert.ok(overlap.faces[1].flags & 1);
});

test("packAtlas keeps each mesh separate at a fixed density across a UDIM row break", async () => {
  const foil = await loadFoilWasm(await readFile(WASM_PATH));
  const input = { meshes: [squareUvs, squareUvs], density: 768, resolution: 1024, tileStart: 1010 };
  assert.throws(() => foil.packAtlas(input), /density/i);
  const packed = foil.packAtlas({ ...input, tileCount: 2 });
  assert.equal(packed.length, 2);
  const tiles = new Set();
  for (const result of packed) {
    assert.ok(result.uvs instanceof Float32Array);
    assert.ok(result.faceUvs instanceof Uint32Array);
    const cornerUvs = expandCorners(result);
    const report = foil.diagnoseUvs({ ...square, cornerUvs });
    assert.ok(Math.abs(report.density - 768) < 0.002);
    for (let index = 0; index < cornerUvs.length; index += 2) {
      tiles.add(1001 + Math.floor(cornerUvs[index]) + 10 * Math.floor(cornerUvs[index + 1]));
    }
  }
  assert.deepEqual(tiles, new Set([1010, 1011]));
});

test("painted seams reject conflicts without affecting subsequent calls", async () => {
  const foil = loadFoilWasmSync(await readFile(WASM_PATH));
  const protectedEdges = new Uint32Array([0,2]);
  assert.throws(() => foil.unwrapPainted({ ...square, protectedEdges, forcedSeams: [2,0] }), /conflict/i);
  assert.throws(() => foil.unwrapPainted({ ...square, protectedEdges, symmetry: "x" }), /symmetry/i);
  const result = foil.unwrapPainted({ ...square, protectedEdges });
  assertValidUvResult(square.positions, square.faces, result, "protected diagonal");
  assert.equal(result.faceUvs[0], result.faceUvs[3]);
  assert.equal(result.faceUvs[2], result.faceUvs[4]);
  const preferred = foil.unwrapPainted({ ...square, preferredEdges: [2,0] });
  assertValidUvResult(square.positions, square.faces, preferred, "preferred diagonal");
});

test("UV tools reject invalid counts, masks, controls and oversized input", async () => {
  const foil = loadFoilWasmSync(await readFile(WASM_PATH));
  assert.throws(() => foil.packAtlas({ meshes: [] }), /meshes/);
  assert.throws(() => foil.packAtlas({ meshes: Array(1025).fill(squareUvs) }), /meshes/);
  assert.throws(() => foil.packAtlas({ meshes: [squareUvs], tileStart: 1999, tileCount: 2 }), /UDIM/);
  assert.throws(() => foil.packAtlas({ meshes: [squareUvs], density: -1 }), /density/);
  assert.throws(() => foil.cleanupUvs({ ...squareUvs, maxFaces: 129 }), /128/);
  assert.throws(() => foil.cleanupUvs({ ...squareUvs, selectedFaces: [1,2] }), /selectedFaces/);
  assert.throws(() => foil.straightenUvs(squareUvs), /faceGroups/);
  assert.throws(() => foil.unwrapPainted({ ...square, preferredEdges: [0] }), /preferredEdges/);
  assert.throws(() => foil.unwrapPainted({ ...square, protectedEdges: [-1,2] }), /protectedEdges/);
  assert.throws(() => foil.diagnoseUvs({ ...squareUvs, faces: { length: 6_000_003 } }), /triangles/);
  assert.throws(() => foil.diagnoseUvs(square), /cornerUvs/);
  assert.throws(() => foil.diagnoseUvs({ ...squareUvs, tinyPx: NaN }), /tinyPx/);
  assert.throws(() => foil.unwrapAndPack({ ...square, protectedEdges: [0,2] }), /unwrapPainted/);
  assert.throws(() => foil.packUvs({ ...squareUvs, density: 10 }), /packAtlas/);
  assert.equal(foil.diagnoseUvs(squareUvs).faces.length, 2);
});

test("material IDs split shared edges only where the material changes", async () => {
  const foil = loadFoilWasmSync(await readFile(WASM_PATH));
  const cornerUvs = [0,0, 1,0, 1,1, 0,0, 1,1, 0,1];
  for (const operation of [foil.unwrapAndPack, foil.packUvs, foil.optimizeUvs]) {
    const same = operation({ ...square, cornerUvs, materialIds: [7, 7] });
    const split = operation({ ...square, cornerUvs, materialIds: new Uint32Array([7, 9]) });
    assert.equal(same.stats.chart_count, 1);
    assert.equal(split.stats.chart_count, 2);
    assert.notEqual(split.faceUvs[0], split.faceUvs[3]);
    assert.notEqual(split.faceUvs[2], split.faceUvs[4]);
    assertValidUvResult(square.positions, square.faces, split, "material split");
  }
});

test("pinned and unselected triangles keep their coordinates during unwrap and pack", async () => {
  const foil = loadFoilWasmSync(await readFile(WASM_PATH));
  const cornerUvs = new Float32Array([0.05,0.05, 0.2,0.05, 0.2,0.2, 2,0, 3,1, 2,1]);
  for (const operation of [foil.unwrapAndPack, foil.packUvs]) {
    for (const mask of [{ selectedFaces: [0,1] }, { pinnedCorners: [0,1,0, 0,0,0] }]) {
      const result = operation({ ...square, cornerUvs, ...mask });
      const output = expandCorners(result);
      assert.deepEqual(output.slice(0, 6), cornerUvs.slice(0, 6));
      assert.notDeepEqual(output.slice(6), cornerUvs.slice(6));
      assertValidUvResult(square.positions, square.faces, result, "partial edit");
    }
  }
  const joined = new Float32Array([0,0, 1,0, 1,1, 0,0, 1,1, 0,1]);
  const pinned = foil.packUvs({ ...square, cornerUvs: joined, pinnedCorners: [0,1,0, 0,0,0] });
  assert.deepEqual(expandCorners(pinned), joined);
});

test("packing with lockRotation keeps a diagonal edge pointing in the same direction", async () => {
  const { packUvs } = loadFoilWasmSync(await readFile(WASM_PATH));
  const triangle = {
    positions: square.positions,
    faces: [0,1,2],
    cornerUvs: [2,0, 3,2, 2,1],
  };
  const result = packUvs({ ...triangle, lockRotation: true, marginPx: 0, resolution: 32 });
  assertValidUvResult(triangle.positions, triangle.faces, result, "locked rotation");
  const [u, v, x, y] = expandCorners(result);
  assert.ok(x > u);
  assert.ok(Math.abs((y - v) - 2 * (x - u)) < 1e-6);
});

test("reject invalid masks, material IDs and missing source UVs before reading WASM memory", async () => {
  const { unwrapAndPack, packUvs, optimizeUvs } = loadFoilWasmSync(await readFile(WASM_PATH));
  const cornerUvs = [0,0, 1,0, 1,1, 0,0, 1,1, 0,1];
  assert.throws(() => unwrapAndPack({ ...square, selectedFaces: [1,0] }), /cornerUvs/);
  assert.throws(() => unwrapAndPack({ ...square, pinnedCorners: [1,0,0, 0,0,0] }), /cornerUvs/);
  for (const operation of [unwrapAndPack, packUvs, optimizeUvs]) {
    const mesh = { ...square, cornerUvs };
    assert.throws(() => operation({ ...mesh, pinnedCorners: [1,1] }), /pinnedCorners/);
    assert.throws(() => operation({ ...mesh, pinnedCorners: [0,0,256, 0,0,0] }), /pinnedCorners/);
    assert.throws(() => operation({ ...mesh, selectedFaces: [0,0.5] }), /selectedFaces/);
    assert.throws(() => operation({ ...mesh, selectedFaces: [1] }), /selectedFaces/);
    assert.throws(() => operation({ ...mesh, materialIds: [1] }), /materialIds/);
    assert.throws(() => operation({ ...mesh, materialIds: [-1,1] }), /materialIds/);
    assert.throws(() => operation({ ...mesh, lockRotation: "false" }), /lockRotation/);
  }
  assert.throws(() => optimizeUvs({ ...square, cornerUvs, lockRotation: true }), /lockRotation/);
  assert.throws(() => unwrapAndPack({ ...square, cornerUvs, selectedFaces: [0,0] }), /select/i);
  assert.throws(() => unwrapAndPack({
    ...square, cornerUvs, selectedFaces: [0,1], faceGroups: [4,4],
  }), /polygon/i);
  const result = unwrapAndPack({ ...square, selectedFaces: [1,1], pinnedCorners: new Uint8Array(6) });
  assert.deepEqual(result.uvs, unwrapAndPack(square).uvs);
});

test("mirror packing preserves the gutter after Float32 conversion", async () => {
  const { unwrapAndPack } = loadFoilWasmSync(await readFile(WASM_PATH));
  const positions = [];
  const faces = [];
  for (const [width, height] of [[1,1], [3,1.75], [5,2.5]]) {
    const index = positions.length / 3;
    const y = index / 2;
    for (const side of [-1, 1]) {
      positions.push(side,y,0, side,y + height,0, side * (1 + width),y,0);
    }
    faces.push(index,index + 1,index + 2, index + 3,index + 5,index + 4);
  }
  const result = unwrapAndPack({ positions, faces, symmetry: "x" });
  assertValidUvResult(positions, faces, result, "paired triangles");
  assert.ok(result.stats.pack_scale > 0.60);
  for (let pair = 0; pair < faces.length; pair += 6) {
    for (const [left, right] of [[0,3], [1,5], [2,4]]) {
      const a = 2 * result.faceUvs[pair + left];
      const b = 2 * result.faceUvs[pair + right];
      assert.equal(result.uvs[a + 1], result.uvs[b + 1]);
      assert.ok(result.uvs[b] - result.uvs[a] >= 4 / 1024);
    }
  }
});
