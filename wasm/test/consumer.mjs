import assert from "node:assert/strict";
import test from "node:test";
import * as THREE from "three";
import { loadFoil } from "@codepawlhq/foil";
import { unwrap, pack, optimize } from "@codepawlhq/foil/three";

function compareCorners(source, output) {
  assert.ok(output.index);
  assert.deepEqual(output.groups, source.groups);
  assert.deepEqual(output.drawRange, source.drawRange);
  assert.equal(output.morphTargetsRelative, source.morphTargetsRelative);
  assert.equal(output.index.count, source.index?.count ?? source.attributes.position.count);
  assert.ok(output.attributes.uv1.array.every(value => Number.isFinite(value) && value >= 0 && value <= 1));
  const channels = geometry => [
    ...Object.values(geometry.attributes).filter(attribute => attribute !== geometry.attributes.uv1),
    ...Object.values(geometry.morphAttributes).flat(),
  ];
  const attributes = channels(output);
  for (const [channel, original] of channels(source).entries()) {
    const remapped = attributes[channel];
    assert.equal(remapped.normalized, original.normalized);
    assert.equal(remapped.array.constructor, original.array.constructor);
    for (let corner = 0; corner < output.index.count; corner++) {
      const vertex = source.index ? source.index.getX(corner) : corner;
      const target = output.index.getX(corner);
      for (let axis = 0; axis < original.itemSize; axis++) {
        assert.equal(remapped.getComponent(target, axis), original.getComponent(vertex, axis));
      }
    }
  }
}

test("unwrap splits a forced seam, keeps attributes and transfers no source buffers", async () => {
  const source = new THREE.PlaneGeometry();
  source.setAttribute("color", new THREE.Uint8BufferAttribute(Array.from({ length: 12 }, (_, i) => i), 3, true));
  source.setAttribute("skinIndex", new THREE.Uint16BufferAttribute(Array.from({ length: 16 }, (_, i) => i), 4));
  source.setAttribute("skinWeight", new THREE.Float32BufferAttribute(Array(16).fill(0.25), 4));
  source.morphTargetsRelative = true;
  source.morphAttributes.position = [source.attributes.normal.clone()];
  const options = { forcedSeams: new Uint32Array([1, 2]) };
  const direct = await unwrap(source, options);
  const threaded = await unwrap(source, { ...options, worker: true });
  assert.equal(source.hasAttribute("uv1"), false);
  assert.equal(source.attributes.position.count, 4);
  assert.equal(source.attributes.position.array.length, 12);
  assert.equal(options.forcedSeams.length, 2);
  assert.equal(direct.attributes.position.count, 6);
  compareCorners(source, threaded);
  assert.deepEqual(threaded.attributes.uv1.array, direct.attributes.uv1.array);
  assert.deepEqual(threaded.index.array, direct.index.array);
});

test("direct and worker unwrap both apply symmetry and validate artist settings", async () => {
  const source = new THREE.BufferGeometry();
  source.setAttribute("position", new THREE.Float32BufferAttribute([
    -1,0,0, 0,-1,0, 0,1,0, 1,0,0,
  ], 3));
  source.setIndex([0,1,2, 3,2,1]);
  const options = { preset: "fewer-islands", symmetry: "x", front: "z" };
  const direct = await unwrap(source, options);
  const threaded = await unwrap(source, { ...options, worker: true });
  assert.equal(direct.attributes.position.count, 6);
  compareCorners(source, threaded);
  assert.deepEqual(threaded.attributes.uv1.array, direct.attributes.uv1.array);
  assert.deepEqual(threaded.index.array, direct.index.array);
  await assert.rejects(unwrap(source, { worker: true, preset: "unknown" }), /preset/);
});

test("unwrap preserves material groups on indexed and nonindexed meshes", async () => {
  const box = new THREE.BoxGeometry();
  for (const source of [box, box.toNonIndexed()]) {
    source.setDrawRange(0, 6);
    compareCorners(source, await unwrap(source));
  }
});

test("unwrap supports interleaved positions and UVs", async () => {
  const mesh = new THREE.BufferGeometry();
  const buffer = new THREE.InterleavedBuffer(new Float32Array([
    0,0,0, 0,0,  1,0,0, 1,0,  0,1,0, 0,1,
  ]), 5);
  mesh.setAttribute("position", new THREE.InterleavedBufferAttribute(buffer, 3, 0));
  mesh.setAttribute("uv", new THREE.InterleavedBufferAttribute(buffer, 2, 3));
  const output = await unwrap(mesh);
  assert.deepEqual([...output.attributes.position.array], [0,0,0, 1,0,0, 0,1,0]);
  assert.deepEqual([...output.attributes.uv.array], [0,0, 1,0, 0,1]);
});

test("validate channels and preserve previous UV layers by default", async () => {
  const source = new THREE.PlaneGeometry();
  await assert.rejects(unwrap(source, { channel: "uv" }), /overwrite/);
  await assert.rejects(unwrap(source, { channel: "normal" }), /channel/);
  await assert.rejects(pack(source, { sourceChannel: "uv3" }), /sourceChannel/);
  const original = source.attributes.uv.array.slice();
  const replaced = await unwrap(source, { channel: "uv", overwrite: true });
  assert.notDeepEqual(replaced.attributes.uv.array, original);
  assert.deepEqual(source.attributes.uv.array, original);
});

test("pack and optimize use the requested channel on the installed wasm binary", async () => {
  const source = new THREE.PlaneGeometry();
  source.setAttribute("uv2", new THREE.Float32BufferAttribute([3,3, 4,3, 3,2, 4,2], 2));
  const settings = { sourceChannel: "uv2" };
  const packed = await pack(source, { ...settings, worker: true });
  compareCorners(source, packed);
  const optimized = await optimize(source, { ...settings, channel: "uv3" });
  assert.deepEqual(optimized.attributes.uv3.array, optimized.attributes.uv2.array);
  assert.equal(source.hasAttribute("uv3"), false);
  const foil = await loadFoil();
  assert.equal(typeof foil.packUvs, "function");
  assert.equal(typeof foil.optimizeUvs, "function");
});

test("splitByMaterial uses material indices, respects group order and works in workers", async () => {
  const plane = new THREE.PlaneGeometry();
  plane.addGroup(3, 3, 9);
  plane.addGroup(0, 3, 7);
  const original = await unwrap(plane);
  assert.equal(original.attributes.position.count, 4);
  for (const source of [plane, plane.toNonIndexed()]) {
    const direct = await unwrap(source, { splitByMaterial: true });
    const worker = await unwrap(source, { splitByMaterial: true, worker: true });
    const explicit = await unwrap(source, { materialIds: [7,9] });
    compareCorners(source, worker);
    assert.equal(worker.attributes.position.count, 6);
    assert.deepEqual(worker.attributes.uv1.array, direct.attributes.uv1.array);
    assert.deepEqual(worker.attributes.uv1.array, explicit.attributes.uv1.array);
    assert.deepEqual(worker.index.array, direct.index.array);
  }
  plane.groups[0].materialIndex = 7;
  const same = await unwrap(plane, { splitByMaterial: true });
  assert.equal(same.attributes.position.count, 4);
});

function uvAt(mesh, channel, corner) {
  const uv = mesh.getAttribute(channel);
  const vertex = mesh.index.getX(corner);
  return [uv.getX(vertex), uv.getY(vertex)];
}

test("pins and partial selections read the requested UV layer without detaching masks", async () => {
  const source = new THREE.PlaneGeometry();
  source.setAttribute("uv2", new THREE.Float32BufferAttribute([
    0.05,0.2, 0.2,0.2, 0.05,0.05, 0.2,0.05,
  ], 2));
  const pinnedCorners = new Uint8Array([1,0,0, 0,0,0]);
  const selectedFaces = new Uint8Array([0,1]);
  for (const options of [{ pinnedCorners }, { selectedFaces }]) {
    const settings = { ...options, sourceChannel: "uv2", lockRotation: true };
    const direct = await unwrap(source, settings);
    const threaded = await unwrap(source, { ...settings, worker: true });
    compareCorners(source, threaded);
    assert.deepEqual(threaded.index.array, direct.index.array);
    assert.deepEqual(threaded.attributes.uv1.array, direct.attributes.uv1.array);
    for (let corner = 0; corner < 3; corner++) {
      assert.deepEqual(uvAt(threaded, "uv1", corner), uvAt(source, "uv2", corner));
    }
    assert.notDeepEqual(uvAt(threaded, "uv1", 5), uvAt(source, "uv2", 5));
  }
  const pinned = await pack(source, { sourceChannel: "uv2", pinnedCorners, worker: true });
  const relaxed = await optimize(source, { sourceChannel: "uv2", pinnedCorners, worker: true });
  const partial = await optimize(source, { sourceChannel: "uv2", selectedFaces });
  for (const result of [pinned, relaxed, partial]) {
    compareCorners(source, result);
    assert.equal(result.attributes.position.count, source.attributes.position.count);
    for (let corner = 0; corner < 6; corner++) {
      assert.deepEqual(uvAt(result, "uv1", corner), uvAt(source, "uv2", corner));
    }
  }
  assert.deepEqual([...pinnedCorners], [1,0,0, 0,0,0]);
  assert.deepEqual([...selectedFaces], [0,1]);
  assert.equal(source.hasAttribute("uv1"), false);
});

test("optimize keeps a material cut even when both endpoints touch unselected faces", async () => {
  const strip = new THREE.PlaneGeometry(3, 1, 3, 1);
  const selectedFaces = [0,0, 1,1, 0,0];
  const materialIds = [0,0, 0,1, 0,0];
  const result = await optimize(strip, { selectedFaces, materialIds });
  assert.notEqual(result.index.getX(7), result.index.getX(9));
  assert.notEqual(result.index.getX(8), result.index.getX(11));
  for (let corner = 0; corner < strip.index.count; corner++) {
    assert.deepEqual(uvAt(result, "uv1", corner), uvAt(strip, "uv", corner));
  }
});

test("reject ambiguous UV edits and incomplete material groups", async () => {
  const source = new THREE.PlaneGeometry();
  await assert.rejects(unwrap(source, { overwrite: "false", channel: "uv" }), /overwrite/);
  await assert.rejects(unwrap(source, { sourceChannel: "uv3", selectedFaces: [0,1] }), /sourceChannel/);
  await assert.rejects(unwrap(source, { cornerUvs: new Float32Array(12), worker: true }), /sourceChannel/);
  await assert.rejects(unwrap(source, { worker: true, selectedFaces: [2,1] }), /selectedFaces/);
  await assert.rejects(unwrap(source, { splitByMaterial: true, materialIds: [0,1] }), /materialIds/);
  source.addGroup(0, 2, 0);
  await assert.rejects(unwrap(source, { splitByMaterial: true }), /whole triangles/);
  source.groups[0].count = 3;
  await assert.rejects(unwrap(source, { splitByMaterial: true }), /every triangle/);
  source.addGroup(0, 6, 1);
  await assert.rejects(unwrap(source, { splitByMaterial: true }), /overlapping/);
  source.groups[1].materialIndex = -1;
  await assert.rejects(unwrap(source, { splitByMaterial: true }), /materialIndex/);
});
