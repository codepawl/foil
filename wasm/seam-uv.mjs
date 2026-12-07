const HEADER_BYTES = 20;

function bindSeamUvInstance(instance) {
  const exports = instance.exports;
  const textDecoder = new TextDecoder("utf-8");

  function unwrapAndPack({
    positions,
    faces,
    forcedSeams = null,
    faceGroups = null,
    marginPx = 4,
    resolution = 1024,
    sdLimit = 4.2,
    raysPerEdge = 0,
    fast = false,
  }) {
    const positionArray =
      positions instanceof Float32Array ? positions : new Float32Array(positions);
    const faceArray = faces instanceof Uint32Array ? faces : new Uint32Array(faces);

    if (positionArray.length % 3 !== 0) {
      throw new Error("positions length must be a multiple of 3");
    }
    if (faceArray.length % 3 !== 0) {
      throw new Error("faces length must be a multiple of 3");
    }

    let forcedSeamArray = null;
    if (forcedSeams && forcedSeams.length > 0) {
      forcedSeamArray =
        forcedSeams instanceof Uint32Array ? forcedSeams : new Uint32Array(forcedSeams);
      if (forcedSeamArray.length % 2 !== 0) {
        throw new Error("forcedSeams length must be a multiple of 2");
      }
    }

    const vertexCount = positionArray.length / 3;
    const faceCount = faceArray.length / 3;
    let faceGroupArray = null;
    if (faceGroups && faceGroups.length === faceCount) {
      faceGroupArray =
        faceGroups instanceof Uint32Array ? faceGroups : new Uint32Array(faceGroups);
    }

    const forcedSeamCount = forcedSeamArray ? forcedSeamArray.length / 2 : 0;
    const faceGroupCount = faceGroupArray ? faceGroupArray.length : 0;
    const positionsByteLen = positionArray.byteLength;
    const facesByteLen = faceArray.byteLength;
    const seamsByteLen = forcedSeamArray ? forcedSeamArray.byteLength : 0;
    const groupsByteLen = faceGroupArray ? faceGroupArray.byteLength : 0;

    const positionsPointer = exports.alloc_bytes(positionsByteLen);
    const facesPointer = exports.alloc_bytes(facesByteLen);
    const seamsPointer = seamsByteLen > 0 ? exports.alloc_bytes(seamsByteLen) : 0;
    const groupsPointer = groupsByteLen > 0 ? exports.alloc_bytes(groupsByteLen) : 0;
    let outputPointer = 0;
    let totalByteLen = 0;

    try {
      new Uint8Array(exports.memory.buffer, positionsPointer, positionsByteLen).set(
        new Uint8Array(positionArray.buffer, positionArray.byteOffset, positionsByteLen),
      );
      new Uint8Array(exports.memory.buffer, facesPointer, facesByteLen).set(
        new Uint8Array(faceArray.buffer, faceArray.byteOffset, facesByteLen),
      );
      if (seamsPointer !== 0 && forcedSeamArray) {
        new Uint8Array(exports.memory.buffer, seamsPointer, seamsByteLen).set(
          new Uint8Array(forcedSeamArray.buffer, forcedSeamArray.byteOffset, seamsByteLen),
        );
      }
      if (groupsPointer !== 0 && faceGroupArray) {
        new Uint8Array(exports.memory.buffer, groupsPointer, groupsByteLen).set(
          new Uint8Array(faceGroupArray.buffer, faceGroupArray.byteOffset, groupsByteLen),
        );
      }

      outputPointer = exports.unwrap_pack_v2_f32(
        positionsPointer,
        vertexCount,
        facesPointer,
        faceCount,
        seamsPointer,
        forcedSeamCount,
        groupsPointer,
        faceGroupCount,
        marginPx >>> 0,
        resolution >>> 0,
        sdLimit,
        raysPerEdge >>> 0,
        fast ? 1 : 0,
      );
      if (outputPointer === 0) {
        throw new Error("seam-uv-wasm returned a null output pointer");
      }

      const headerView = new DataView(exports.memory.buffer, outputPointer, HEADER_BYTES);
      totalByteLen = headerView.getUint32(0, true);
      const status = headerView.getUint32(4, true);
      const uvCount = headerView.getUint32(8, true);
      const outFaceCount = headerView.getUint32(12, true);
      const statsJsonLen = headerView.getUint32(16, true);

      const memoryBytes = new Uint8Array(exports.memory.buffer);
      if (status !== 0) {
        const errSlice = memoryBytes.subarray(
          outputPointer + HEADER_BYTES,
          outputPointer + HEADER_BYTES + statsJsonLen,
        );
        throw new Error(textDecoder.decode(errSlice));
      }

      const uvsOffset = outputPointer + HEADER_BYTES;
      const uvsByteLen = uvCount * 2 * 4;
      const faceUvsOffset = uvsOffset + uvsByteLen;
      const faceUvsByteLen = outFaceCount * 3 * 4;
      const statsOffset = faceUvsOffset + faceUvsByteLen;

      const uvs = new Float32Array(
        exports.memory.buffer.slice(uvsOffset, uvsOffset + uvsByteLen),
      );
      const faceUvs = new Uint32Array(
        exports.memory.buffer.slice(faceUvsOffset, faceUvsOffset + faceUvsByteLen),
      );
      const statsBytes = memoryBytes.subarray(statsOffset, statsOffset + statsJsonLen);
      const stats = JSON.parse(textDecoder.decode(statsBytes));

      return { uvs, faceUvs, stats };
    } finally {
      exports.free_bytes(positionsPointer, positionsByteLen);
      exports.free_bytes(facesPointer, facesByteLen);
      if (seamsPointer !== 0) {
        exports.free_bytes(seamsPointer, seamsByteLen);
      }
      if (groupsPointer !== 0) {
        exports.free_bytes(groupsPointer, groupsByteLen);
      }
      if (outputPointer !== 0 && totalByteLen > 0) {
        exports.free_bytes(outputPointer, totalByteLen);
      }
    }
  }

  return { unwrapAndPack };
}

/**
 * Loads seam-uv WebAssembly asynchronously from bytes or a compiled WebAssembly.Module.
 */
export async function loadSeamUvWasm(wasmSource) {
  if (wasmSource instanceof WebAssembly.Module) {
    const instance = await WebAssembly.instantiate(wasmSource, {});
    return bindSeamUvInstance(instance);
  }
  const bytes = wasmSource instanceof Uint8Array ? wasmSource : new Uint8Array(wasmSource);
  const compiled = await WebAssembly.instantiate(bytes, {});
  return bindSeamUvInstance(compiled.instance);
}

/**
 * Loads seam-uv WebAssembly synchronously from bytes or a compiled WebAssembly.Module.
 */
export function loadSeamUvWasmSync(wasmSource) {
  const module =
    wasmSource instanceof WebAssembly.Module
      ? wasmSource
      : new WebAssembly.Module(
          wasmSource instanceof Uint8Array ? wasmSource : new Uint8Array(wasmSource),
        );
  return bindSeamUvInstance(new WebAssembly.Instance(module, {}));
}
