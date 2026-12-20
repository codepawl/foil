use std::alloc::{alloc, dealloc, Layout};
use std::slice;

use foil_core::{
    edit_uvs, optimize_uvs, pack_uvs, unwrap_with_options, ArtistOptions, EditOptions, MeshInput,
    UnwrapConfig, UnwrapStats, UvOperation, UvOutput,
};

const HEADER_BYTES: usize = 20;

#[no_mangle]
pub extern "C" fn alloc_bytes(byte_len: usize) -> *mut u8 {
    let aligned_len = byte_len.max(1);
    let Ok(layout) = Layout::from_size_align(aligned_len, 8) else {
        return std::ptr::null_mut();
    };
    unsafe { alloc(layout) }
}

#[no_mangle]
pub extern "C" fn free_bytes(buffer_pointer: *mut u8, byte_len: usize) {
    if buffer_pointer.is_null() {
        return;
    }
    let aligned_len = byte_len.max(1);
    if let Ok(layout) = Layout::from_size_align(aligned_len, 8) {
        unsafe { dealloc(buffer_pointer, layout) };
    }
}

fn write_error_buffer(message: &str) -> *mut u8 {
    write_message(1, message.as_bytes())
}

// The standard header also carries JSON-only results with both array counts set to zero.
fn write_message(status: u32, message: &[u8]) -> *mut u8 {
    let total_byte_len = HEADER_BYTES + message.len();
    let output_pointer = alloc_bytes(total_byte_len);
    if output_pointer.is_null() {
        return std::ptr::null_mut();
    }
    let output_slice = unsafe { slice::from_raw_parts_mut(output_pointer, total_byte_len) };
    output_slice[0..4].copy_from_slice(&(total_byte_len as u32).to_le_bytes());
    output_slice[4..8].copy_from_slice(&status.to_le_bytes());
    output_slice[8..12].copy_from_slice(&0u32.to_le_bytes());
    output_slice[12..16].copy_from_slice(&0u32.to_le_bytes());
    output_slice[16..20].copy_from_slice(&(message.len() as u32).to_le_bytes());
    output_slice[HEADER_BYTES..].copy_from_slice(message);
    output_pointer
}

const MAX_TOOL_INPUT: usize = 64 * 1024 * 1024;
const MAX_TOOL_OUTPUT: usize = 128 * 1024 * 1024;

struct ToolOutput(Vec<u8>);

impl std::io::Write for ToolOutput {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAX_TOOL_OUTPUT - self.0.len() {
            return Err(std::io::Error::other(
                "UV result exceeds 128 MiB. Process fewer triangles at once.",
            ));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// # Safety
/// The caller must supply a readable allocation of `length` bytes for this call.
#[no_mangle]
pub unsafe extern "C" fn uv_tools_json(pointer: *const u8, length: usize) -> *mut u8 {
    if pointer.is_null() || length == 0 || length > MAX_TOOL_INPUT {
        return write_error_buffer("Pass a UV tool request between 1 byte and 64 MiB");
    }
    let bytes = unsafe { slice::from_raw_parts(pointer, length) };
    let request = match serde_json::from_slice(bytes) {
        Ok(request) => request,
        Err(error) => return write_error_buffer(&format!("Invalid UV tool request. {error}")),
    };
    let result = match foil_core::tools::run_tools(request) {
        Ok(result) => result,
        Err(error) => return write_error_buffer(&error),
    };
    let mut output = ToolOutput(Vec::new());
    match serde_json::to_writer(&mut output, &result) {
        Ok(()) => write_message(0, &output.0),
        Err(error) => write_error_buffer(&error.to_string()),
    }
}

fn read_geometry(
    positions_pointer: *const f32,
    vertex_count: usize,
    faces_pointer: *const u32,
    face_count: usize,
) -> Result<(Vec<[f64; 3]>, Vec<[usize; 3]>), String> {
    if positions_pointer.is_null()
        || faces_pointer.is_null()
        || vertex_count == 0
        || face_count == 0
        || vertex_count > isize::MAX as usize / 12
        || face_count > isize::MAX as usize / 12
    {
        return Err("Pass nonempty position and face buffers within the WASM memory limit".into());
    }

    let raw_positions = unsafe { slice::from_raw_parts(positions_pointer, vertex_count * 3) };
    let raw_faces = unsafe { slice::from_raw_parts(faces_pointer, face_count * 3) };

    let mut positions = Vec::with_capacity(vertex_count);
    for vertex_index in 0..vertex_count {
        let base = vertex_index * 3;
        positions.push([
            raw_positions[base] as f64,
            raw_positions[base + 1] as f64,
            raw_positions[base + 2] as f64,
        ]);
    }

    let mut faces = Vec::with_capacity(face_count);
    for face_index in 0..face_count {
        let base = face_index * 3;
        let vertex_a = raw_faces[base] as usize;
        let vertex_b = raw_faces[base + 1] as usize;
        let vertex_c = raw_faces[base + 2] as usize;
        if vertex_a >= vertex_count || vertex_b >= vertex_count || vertex_c >= vertex_count {
            return Err(format!(
                "Face {face_index} references a vertex outside 0..{vertex_count}"
            ));
        }
        faces.push([vertex_a, vertex_b, vertex_c]);
    }

    Ok((positions, faces))
}

#[no_mangle]
pub extern "C" fn unwrap_pack_v3_f32(
    positions_pointer: *const f32,
    vertex_count: usize,
    faces_pointer: *const u32,
    face_count: usize,
    forced_seams_pointer: *const u32,
    forced_seam_count: usize,
    face_groups_pointer: *const u32,
    face_group_count: usize,
    margin_px: u32,
    resolution: u32,
    sd_limit: f32,
    rays_per_edge: u32,
    fast_mode: u32,
    preset: u32,
    symmetry: u32,
    front: u32,
) -> *mut u8 {
    edit_uvs_f32(
        positions_pointer,
        vertex_count,
        faces_pointer,
        face_count,
        forced_seams_pointer,
        forced_seam_count,
        face_groups_pointer,
        face_group_count,
        margin_px,
        resolution,
        sd_limit,
        rays_per_edge,
        fast_mode,
        preset,
        symmetry,
        front,
        0,
        std::ptr::null(),
        std::ptr::null(),
        std::ptr::null(),
        std::ptr::null(),
        0,
    )
}

// Null means the corresponding option was omitted. Otherwise the caller
// provides a readable buffer of the exact length implied by the mesh.
unsafe fn optional_slice<'a, T>(pointer: *const T, count: usize) -> &'a [T] {
    if pointer.is_null() {
        &[]
    } else {
        unsafe { slice::from_raw_parts(pointer, count) }
    }
}

#[no_mangle]
pub extern "C" fn edit_uvs_f32(
    positions_pointer: *const f32,
    vertex_count: usize,
    faces_pointer: *const u32,
    face_count: usize,
    forced_seams_pointer: *const u32,
    forced_seam_count: usize,
    face_groups_pointer: *const u32,
    face_group_count: usize,
    margin_px: u32,
    resolution: u32,
    sd_limit: f32,
    rays_per_edge: u32,
    fast_mode: u32,
    preset: u32,
    symmetry: u32,
    front: u32,
    operation: u32,
    corner_uvs_pointer: *const f32,
    pinned_pointer: *const u8,
    selected_pointer: *const u8,
    materials_pointer: *const u32,
    lock_rotation: u32,
) -> *mut u8 {
    let mode = match operation {
        0 => UvOperation::Unwrap,
        1 => UvOperation::Pack,
        2 => UvOperation::Optimize,
        _ => return write_error_buffer("Choose unwrap, pack or optimize"),
    };
    if face_count > isize::MAX as usize / 24 || forced_seam_count > isize::MAX as usize / 8 {
        return write_error_buffer("Pass buffers within the WASM memory limit");
    }
    // Numeric IDs are part of the WASM ABI. Keep the order in sync with wasm/foil.mjs.
    let (Some(&preset), Some(&symmetry), Some(&front)) = (
        ["balanced", "fewer-islands", "low-stretch", "compact"].get(preset as usize),
        ["off", "x", "y", "z"].get(symmetry as usize),
        ["auto", "x", "-x", "y", "-y", "z", "-z"].get(front as usize),
    ) else {
        return write_error_buffer("Pass a valid preset, symmetry axis and front direction");
    };
    let options = match ArtistOptions::from_names(preset, symmetry, front) {
        Ok(options) => options,
        Err(message) => return write_error_buffer(&message),
    };
    let (positions, faces) =
        match read_geometry(positions_pointer, vertex_count, faces_pointer, face_count) {
            Ok(geometry) => geometry,
            Err(message) => return write_error_buffer(&message),
        };

    let mut forced_seams = Vec::with_capacity(forced_seam_count);
    if forced_seam_count > 0 && !forced_seams_pointer.is_null() {
        let raw_seams =
            unsafe { slice::from_raw_parts(forced_seams_pointer, forced_seam_count * 2) };
        for seam_index in 0..forced_seam_count {
            let base = seam_index * 2;
            let vertex_a = raw_seams[base] as usize;
            let vertex_b = raw_seams[base + 1] as usize;
            if vertex_a >= vertex_count || vertex_b >= vertex_count {
                return write_error_buffer(&format!(
                    "Forced seam {seam_index} references a vertex outside 0..{vertex_count}"
                ));
            }
            forced_seams.push([vertex_a, vertex_b]);
        }
    }

    let face_groups = if face_group_count == face_count && !face_groups_pointer.is_null() {
        let raw_groups = unsafe { slice::from_raw_parts(face_groups_pointer, face_group_count) };
        raw_groups.to_vec()
    } else {
        Vec::new()
    };

    let input = MeshInput {
        positions,
        faces,
        forced_seams,
        face_groups,
    };
    let mut config = UnwrapConfig::default();
    if operation != 0 || margin_px > 0 {
        config.margin_px = margin_px as usize;
    }
    if operation != 0 || resolution >= 64 {
        config.resolution = resolution as usize;
    }
    if sd_limit > 1.0 && sd_limit.is_finite() {
        config.sd_limit = sd_limit as f64;
    }
    if rays_per_edge > 0 {
        config.rays_per_edge = rays_per_edge as usize;
    }
    config.fast_mode = fast_mode != 0;

    if operation == 0
        && pinned_pointer.is_null()
        && selected_pointer.is_null()
        && materials_pointer.is_null()
        && lock_rotation == 0
        && corner_uvs_pointer.is_null()
    {
        return write_result(unwrap_with_options(&input, &config, &options));
    }
    let corner_count = face_count * 3;
    let raw_uvs = unsafe { optional_slice(corner_uvs_pointer, corner_count * 2) };
    let corner_uvs: Vec<_> = raw_uvs
        .chunks_exact(2)
        .map(|pair| [pair[0] as f64, pair[1] as f64])
        .collect();
    let edits = EditOptions {
        corner_uvs: &corner_uvs,
        pinned_corners: unsafe { optional_slice(pinned_pointer, corner_count) },
        selected_faces: unsafe { optional_slice(selected_pointer, face_count) },
        materials: unsafe { optional_slice(materials_pointer, face_count) },
        lock_rotation: lock_rotation != 0,
    };
    write_result(edit_uvs(&input, &config, &options, mode, &edits))
}

fn write_result(result: Result<(UvOutput, UnwrapStats), String>) -> *mut u8 {
    let (uv_output, stats) = match result {
        Ok(outcome) => outcome,
        Err(error_message) => return write_error_buffer(&error_message),
    };

    let stats_json = serde_json::to_vec(&stats).unwrap_or_default();
    let uv_count = uv_output.uvs.len();
    let out_face_count = uv_output.face_uvs.len();
    let uvs_byte_len = uv_count * 2 * 4;
    let face_uvs_byte_len = out_face_count * 3 * 4;
    let total_byte_len = HEADER_BYTES + uvs_byte_len + face_uvs_byte_len + stats_json.len();

    let output_pointer = alloc_bytes(total_byte_len);
    if output_pointer.is_null() {
        return std::ptr::null_mut();
    }
    let output_slice = unsafe { slice::from_raw_parts_mut(output_pointer, total_byte_len) };

    output_slice[0..4].copy_from_slice(&(total_byte_len as u32).to_le_bytes());
    output_slice[4..8].copy_from_slice(&0u32.to_le_bytes());
    output_slice[8..12].copy_from_slice(&(uv_count as u32).to_le_bytes());
    output_slice[12..16].copy_from_slice(&(out_face_count as u32).to_le_bytes());
    output_slice[16..20].copy_from_slice(&(stats_json.len() as u32).to_le_bytes());

    let mut offset = HEADER_BYTES;
    for uv_coord in &uv_output.uvs {
        output_slice[offset..offset + 4].copy_from_slice(&(uv_coord[0] as f32).to_le_bytes());
        output_slice[offset + 4..offset + 8].copy_from_slice(&(uv_coord[1] as f32).to_le_bytes());
        offset += 8;
    }

    for triangle_uvs in &uv_output.face_uvs {
        output_slice[offset..offset + 4].copy_from_slice(&(triangle_uvs[0] as u32).to_le_bytes());
        output_slice[offset + 4..offset + 8]
            .copy_from_slice(&(triangle_uvs[1] as u32).to_le_bytes());
        output_slice[offset + 8..offset + 12]
            .copy_from_slice(&(triangle_uvs[2] as u32).to_le_bytes());
        offset += 12;
    }

    output_slice[offset..offset + stats_json.len()].copy_from_slice(&stats_json);
    output_pointer
}

#[no_mangle]
pub extern "C" fn unwrap_pack_f32(
    positions_pointer: *const f32,
    vertex_count: usize,
    faces_pointer: *const u32,
    face_count: usize,
    margin_px: u32,
    resolution: u32,
    sd_limit: f32,
) -> *mut u8 {
    unwrap_pack_v2_f32(
        positions_pointer,
        vertex_count,
        faces_pointer,
        face_count,
        std::ptr::null(),
        0,
        std::ptr::null(),
        0,
        margin_px,
        resolution,
        sd_limit,
        0,
        0,
    )
}

#[no_mangle]
pub extern "C" fn unwrap_pack_v2_f32(
    positions_pointer: *const f32,
    vertex_count: usize,
    faces_pointer: *const u32,
    face_count: usize,
    forced_seams_pointer: *const u32,
    forced_seam_count: usize,
    face_groups_pointer: *const u32,
    face_group_count: usize,
    margin_px: u32,
    resolution: u32,
    sd_limit: f32,
    rays_per_edge: u32,
    fast_mode: u32,
) -> *mut u8 {
    unwrap_pack_v3_f32(
        positions_pointer,
        vertex_count,
        faces_pointer,
        face_count,
        forced_seams_pointer,
        forced_seam_count,
        face_groups_pointer,
        face_group_count,
        margin_px,
        resolution,
        sd_limit,
        rays_per_edge,
        fast_mode,
        0,
        0,
        0,
    )
}

fn process_existing_uvs(
    positions_pointer: *const f32,
    vertex_count: usize,
    faces_pointer: *const u32,
    face_count: usize,
    corner_uvs_pointer: *const f32,
    corner_count: usize,
    margin_px: u32,
    resolution: u32,
    operation: fn(&UvOutput, &UnwrapConfig) -> Result<(UvOutput, UnwrapStats), String>,
) -> *mut u8 {
    if corner_uvs_pointer.is_null()
        || face_count.checked_mul(3) != Some(corner_count)
        || corner_count > isize::MAX as usize / 8
    {
        return write_error_buffer("Pass one UV pair per triangle corner");
    }
    let (positions, faces) =
        match read_geometry(positions_pointer, vertex_count, faces_pointer, face_count) {
            Ok(geometry) => geometry,
            Err(message) => return write_error_buffer(&message),
        };

    let raw_uvs = unsafe { slice::from_raw_parts(corner_uvs_pointer, corner_count * 2) };
    let uvs = raw_uvs
        .chunks_exact(2)
        .map(|pair| [pair[0] as f64, pair[1] as f64])
        .collect();
    let face_uvs = (0..corner_count)
        .step_by(3)
        .map(|first| [first, first + 1, first + 2])
        .collect();
    let input = UvOutput {
        positions,
        face_positions: faces,
        uvs,
        face_uvs,
    };
    let config = UnwrapConfig {
        margin_px: margin_px as usize,
        resolution: resolution as usize,
        ..UnwrapConfig::default()
    };
    write_result(operation(&input, &config))
}

#[no_mangle]
pub extern "C" fn pack_uvs_f32(
    positions_pointer: *const f32,
    vertex_count: usize,
    faces_pointer: *const u32,
    face_count: usize,
    corner_uvs_pointer: *const f32,
    corner_count: usize,
    margin_px: u32,
    resolution: u32,
) -> *mut u8 {
    process_existing_uvs(
        positions_pointer,
        vertex_count,
        faces_pointer,
        face_count,
        corner_uvs_pointer,
        corner_count,
        margin_px,
        resolution,
        pack_uvs,
    )
}

#[no_mangle]
pub extern "C" fn optimize_uvs_f32(
    positions_pointer: *const f32,
    vertex_count: usize,
    faces_pointer: *const u32,
    face_count: usize,
    corner_uvs_pointer: *const f32,
    corner_count: usize,
    margin_px: u32,
    resolution: u32,
) -> *mut u8 {
    process_existing_uvs(
        positions_pointer,
        vertex_count,
        faces_pointer,
        face_count,
        corner_uvs_pointer,
        corner_count,
        margin_px,
        resolution,
        optimize_uvs,
    )
}
