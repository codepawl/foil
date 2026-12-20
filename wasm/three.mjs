import { BufferAttribute, BufferGeometry } from "three";
import { loadFoil } from "./index.mjs";
import { runWorker } from "#worker";

const channels = new Set(["uv", "uv1", "uv2", "uv3"]);

function validate(source, channel, overwrite) {
  if (!source?.isBufferGeometry || source.isInstancedBufferGeometry || source.indirect) {
    throw new Error("Pass a triangle BufferGeometry without instancing or indirect draws.");
  }
  if (!channels.has(channel)) {
    throw new Error("Choose uv, uv1, uv2 or uv3 for the output channel.");
  }
  if (typeof overwrite !== "boolean") throw new TypeError("Pass a boolean for overwrite.");
  if (source.hasAttribute(channel) && !overwrite) {
    throw new Error(`${channel} already exists. Choose another channel or pass overwrite: true.`);
  }
  const position = source.getAttribute("position");
  if (!position || position.itemSize !== 3 || !(position.array instanceof Float32Array) || position.normalized) {
    throw new Error("Pass a Float32 position attribute with three coordinates per vertex.");
  }
  if (source.index && (source.index.itemSize !== 1 || source.index.normalized ||
      !(source.index.array instanceof Uint32Array || source.index.array instanceof Uint16Array ||
        source.index.array instanceof Uint8Array))) {
    throw new Error("Pass an unsigned integer index with one value per corner.");
  }
  const attributes = [...Object.values(source.attributes), ...Object.values(source.morphAttributes).flat()];
  for (const attribute of attributes) {
    if ((!attribute.isBufferAttribute && !attribute.isInterleavedBufferAttribute) ||
        attribute.isInstancedBufferAttribute || attribute.data?.isInstancedInterleavedBuffer ||
        attribute.isFloat16BufferAttribute || attribute.count !== position.count) {
      throw new Error("Use ordinary CPU attributes with one entry per vertex. Convert Float16 values to Float32.");
    }
  }
}

function cornerCoordinates(source, faces, sourceChannel) {
  const uv = source.getAttribute(sourceChannel);
  if (!channels.has(sourceChannel) || !uv || uv.itemSize !== 2) {
    throw new Error(`Missing or invalid ${sourceChannel}. Select a sourceChannel with two values per vertex.`);
  }
  const values = new Float32Array(faces.length * 2);
  for (let corner = 0; corner < faces.length; corner++) {
    values[corner * 2] = uv.getX(faces[corner]);
    values[corner * 2 + 1] = uv.getY(faces[corner]);
  }
  return values;
}

function groupMaterials(groups, cornerCount) {
  const materials = new Uint32Array(cornerCount / 3);
  const covered = new Uint8Array(materials.length);
  for (const { start, count, materialIndex = 0 } of groups) {
    if (!Number.isInteger(start) || !Number.isInteger(count) || start < 0 || count < 0 ||
        start % 3 !== 0 || count % 3 !== 0 || start + count > cornerCount) {
      throw new RangeError("Use groups of whole triangles inside the geometry.");
    }
    if (!Number.isInteger(materialIndex) || materialIndex < 0 || materialIndex > 0xffffffff) {
      throw new RangeError("Pass an unsigned 32-bit materialIndex for each group.");
    }
    for (let face = start / 3; face < (start + count) / 3; face++) {
      if (covered[face]) throw new Error("Remove overlapping material groups.");
      covered[face] = 1;
      materials[face] = materialIndex;
    }
  }
  if (covered.includes(0)) throw new Error("Cover every triangle with material groups.");
  return materials;
}

function copyAttribute(attribute, vertices) {
  const { array, itemSize, normalized } = attribute;
  const stride = attribute.isInterleavedBufferAttribute ? attribute.data.stride : itemSize;
  const offset = attribute.isInterleavedBufferAttribute ? attribute.offset : 0;
  const values = new array.constructor(vertices.length * itemSize);
  for (let index = 0; index < vertices.length; index++) {
    const start = vertices[index] * stride + offset;
    for (let axis = 0; axis < itemSize; axis++) {
      values[index * itemSize + axis] = array[start + axis];
    }
  }
  const result = new BufferAttribute(values, itemSize, normalized);
  result.name = attribute.name;
  if (attribute.gpuType !== undefined) result.gpuType = attribute.gpuType;
  result.setUsage(attribute.isInterleavedBufferAttribute ? attribute.data.usage : attribute.usage);
  return result;
}

function applyUvs(source, faces, channel, { uvs, faceUvs }) {
  // A Three.js index selects every attribute. Split a vertex only when its UV index changes.
  const pairs = new Map();
  const original = [];
  const coordinates = [];
  const indices = [];
  for (let corner = 0; corner < faces.length; corner++) {
    const vertex = faces[corner];
    const uv = faceUvs[corner];
    const key = vertex + "/" + uv;
    if (!pairs.has(key)) {
      pairs.set(key, original.length);
      original.push(vertex);
      coordinates.push(uvs[2 * uv], uvs[2 * uv + 1]);
    }
    indices.push(pairs.get(key));
  }

  const geometry = new BufferGeometry();
  geometry.name = source.name;
  geometry.userData = { ...source.userData };
  for (const [name, attribute] of Object.entries(source.attributes)) {
    if (name !== channel) geometry.setAttribute(name, copyAttribute(attribute, original));
  }
  for (const [name, morphs] of Object.entries(source.morphAttributes)) {
    geometry.morphAttributes[name] = morphs.map(attribute => copyAttribute(attribute, original));
  }
  geometry.morphTargetsRelative = source.morphTargetsRelative;
  geometry.setIndex(indices);
  geometry.setAttribute(channel, new BufferAttribute(Float32Array.from(coordinates), 2));
  for (const group of source.groups) geometry.addGroup(group.start, group.count, group.materialIndex);
  geometry.setDrawRange(source.drawRange.start, source.drawRange.count);
  return geometry;
}

async function transform(source, method, options = {}) {
  const {
    channel = "uv1", sourceChannel = "uv", overwrite = false, worker = false,
    splitByMaterial = false, ...settings
  } = options;
  validate(source, channel, overwrite);
  if ("cornerUvs" in settings) throw new Error("Use sourceChannel to read UVs from the geometry.");
  if (typeof splitByMaterial !== "boolean") throw new TypeError("Pass a boolean for splitByMaterial.");
  if (splitByMaterial && settings.materialIds !== undefined) {
    throw new Error("Choose either splitByMaterial or materialIds.");
  }
  const position = source.getAttribute("position");
  const faces = source.index
    ? new Uint32Array(source.index.array)
    : Uint32Array.from({ length: position.count }, (_, index) => index);
  // A transfer must never detach the source geometry.
  const positions = position.isInterleavedBufferAttribute
    ? copyAttribute(position, Array.from({ length: position.count }, (_, index) => index)).array
    : worker ? new Float32Array(position.array) : position.array;
  const input = { ...settings, positions, faces };
  if (splitByMaterial && source.groups.length) {
    input.materialIds = groupMaterials(source.groups, faces.length);
  }
  if (method !== "unwrapAndPack" || input.pinnedCorners?.includes(1) || input.selectedFaces?.includes(0)) {
    input.cornerUvs = cornerCoordinates(source, faces, sourceChannel);
  }
  let result;
  if (worker) {
    // Remapping needs the original corner indices after the worker returns.
    const transfer = [positions.buffer];
    if (input.cornerUvs) transfer.push(input.cornerUvs.buffer);
    result = await runWorker({ method, input }, transfer);
    if (result.error) throw new Error(result.error);
  } else {
    const foil = await loadFoil();
    result = foil[method](input);
  }
  return applyUvs(source, faces, channel, result);
}

export const unwrap = (geometry, options) => transform(geometry, "unwrapAndPack", options);
export const pack = (geometry, options) => transform(geometry, "packUvs", options);
export const optimize = (geometry, options) => transform(geometry, "optimizeUvs", options);
