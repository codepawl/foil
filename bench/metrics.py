from __future__ import annotations

import subprocess
import struct
from collections import defaultdict, deque
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent.parent
CACHE_DIR = ROOT / "data" / "cache"


def parse_uv_obj(path: Path) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    """Parse vertices, face vertex indices, UVs, and face UV indices from an OBJ file."""
    verts = []
    uvs = []
    faces_v = []
    faces_vt = []
    with path.open("r", encoding="utf-8") as f:
        for line in f:
            if line.startswith("v "):
                parts = line.split()
                verts.append((float(parts[1]), float(parts[2]), float(parts[3])))
            elif line.startswith("vt "):
                parts = line.split()
                uvs.append((float(parts[1]), float(parts[2])))
            elif line.startswith("f "):
                parts = line.split()[1:]
                tri_v = []
                tri_vt = []
                for token in parts:
                    vals = token.split("/")
                    vi = int(vals[0])
                    vi = vi - 1 if vi > 0 else len(verts) + vi
                    if len(vals) >= 2 and vals[1] != "":
                        vti = int(vals[1])
                        vti = vti - 1 if vti > 0 else len(uvs) + vti
                    else:
                        vti = -1
                    tri_v.append(vi)
                    tri_vt.append(vti)
                for k in range(1, len(tri_v) - 1):
                    faces_v.append((tri_v[0], tri_v[k], tri_v[k + 1]))
                    faces_vt.append((tri_vt[0], tri_vt[k], tri_vt[k + 1]))
    return (
        np.asarray(verts, dtype=np.float64),
        np.asarray(faces_v, dtype=np.int64),
        np.asarray(uvs, dtype=np.float64),
        np.asarray(faces_vt, dtype=np.int64),
    )


def fibonacci_hemisphere(n_rays: int = 24) -> np.ndarray:
    ray_indices = np.arange(n_rays, dtype=np.float64) + 0.5
    # Cosine-weighted elevation: z = sqrt(1 - u), u in (0, 1)
    u = ray_indices / float(n_rays)
    z = np.sqrt(np.clip(1.0 - u, 1e-6, 1.0))
    r = np.sqrt(np.clip(u, 0.0, 1.0))
    phi = ray_indices * (np.pi * (3.0 - np.sqrt(5.0)))
    return np.stack([r * np.cos(phi), r * np.sin(phi), z], axis=1)


def first_vertex_at_each_place(verts: np.ndarray) -> np.ndarray:
    """For each vertex, the index of the first vertex with exactly the same position.

    Exporters repeat a vertex for each normal or UV. Both unwrappers treat the repeats as one
    vertex, so the chart and seam metrics must do the same or they count a seam that is not there.
    """
    _, first_index, inverse = np.unique(verts + 0.0, axis=0, return_index=True, return_inverse=True)
    return first_index[inverse.reshape(-1)].astype(np.int64)


def first_uv_at_each_place(faces_v: np.ndarray, uvs: np.ndarray, faces_vt: np.ndarray) -> np.ndarray:
    """Give one UV index to corners that share a vertex and have exactly the same UV coordinates.

    xatlas returns a new UV index for each repeated vertex, even inside one chart.
    """
    corner_keys = np.column_stack([faces_v.reshape(-1).astype(np.float64), uvs[faces_vt.reshape(-1)] + 0.0])
    _, first_corner, inverse = np.unique(corner_keys, axis=0, return_index=True, return_inverse=True)
    return faces_vt.reshape(-1)[first_corner][inverse.reshape(-1)].reshape(faces_vt.shape)


def compute_or_load_mesh_edge_cache(mesh_name: str, input_obj: Path) -> dict[str, np.ndarray]:
    """Deterministic 24-ray edge visibility + geometric dihedral angles cached per input mesh."""
    CACHE_DIR.mkdir(parents=True, exist_ok=True)
    cache_path = CACHE_DIR / f"{mesh_name}_edge_cache_welded.npz"
    if cache_path.exists():
        data = np.load(cache_path)
        return {k: data[k] for k in data.files}

    verts, faces, _, _ = parse_uv_obj(input_obj)
    first_vertex = first_vertex_at_each_place(verts)
    faces = first_vertex[faces]

    p0 = verts[faces[:, 0]]
    p1 = verts[faces[:, 1]]
    p2 = verts[faces[:, 2]]
    fn_raw = np.cross(p1 - p0, p2 - p0)
    fn_len = np.linalg.norm(fn_raw, axis=1, keepdims=True)
    face_normals = np.where(fn_len > 1e-12, fn_raw / np.maximum(fn_len, 1e-12), np.array([0.0, 1.0, 0.0]))

    edge_map: dict[tuple[int, int], list[int]] = defaultdict(list)
    for fi, (v0, v1, v2) in enumerate(faces):
        for va, vb in ((v0, v1), (v1, v2), (v2, v0)):
            key = (int(min(va, vb)), int(max(va, vb)))
            edge_map[key].append(fi)

    edges_arr = np.asarray(list(edge_map.keys()), dtype=np.int64)
    edge_lengths = np.linalg.norm(verts[edges_arr[:, 1]] - verts[edges_arr[:, 0]], axis=1)
    signed_dihedral = np.zeros(len(edges_arr), dtype=np.float64)
    is_boundary = np.zeros(len(edges_arr), dtype=bool)
    edge_normals = np.zeros((len(edges_arr), 3), dtype=np.float64)

    for ei, (u, v) in enumerate(edges_arr):
        inc = edge_map[(int(u), int(v))]
        if len(inc) != 2:
            is_boundary[ei] = True
            n = face_normals[inc[0]].copy()
            edge_normals[ei] = n
            continue
        f0, f1 = inc[0], inc[1]
        n0 = face_normals[f0]
        n1 = face_normals[f1]
        nsum = n0 + n1
        nn = np.linalg.norm(nsum)
        edge_normals[ei] = nsum / nn if nn > 1e-12 else n0
        # Determine oriented sign from f0's half-edge direction
        f0_verts = faces[f0]
        dir_vec = verts[v] - verts[u]
        for k in range(3):
            if f0_verts[k] == u and f0_verts[(k + 1) % 3] == v:
                dir_vec = verts[v] - verts[u]
                break
            if f0_verts[k] == v and f0_verts[(k + 1) % 3] == u:
                dir_vec = verts[u] - verts[v]
                break
        dn = np.linalg.norm(dir_vec)
        if dn > 1e-12:
            axis = dir_vec / dn
            sin_val = float(np.dot(np.cross(n0, n1), axis))
            cos_val = float(np.clip(np.dot(n0, n1), -1.0, 1.0))
            signed_dihedral[ei] = np.degrees(np.arctan2(sin_val, cos_val))

    # 24-ray Fibonacci hemisphere visibility per edge midpoint
    hemi = fibonacci_hemisphere(24)
    mids = 0.5 * (verts[edges_arr[:, 0]] + verts[edges_arr[:, 1]])
    eps = 1e-4
    origins = []
    dirs = []
    for ei in range(len(edges_arr)):
        n = edge_normals[ei]
        n_norm = np.linalg.norm(n)
        if n_norm < 1e-12:
            n = np.array([0.0, 1.0, 0.0])
        else:
            n = n / n_norm
        ref = np.array([1.0, 0.0, 0.0]) if abs(n[0]) < 0.8 else np.array([0.0, 1.0, 0.0])
        t1 = np.cross(n, ref)
        t1 /= np.maximum(np.linalg.norm(t1), 1e-12)
        t2 = np.cross(n, t1)
        world_dirs = hemi[:, 0:1] * t1[None, :] + hemi[:, 1:2] * t2[None, :] + hemi[:, 2:3] * n[None, :]
        origins.append(np.repeat((mids[ei] + eps * n)[None, :], len(hemi), axis=0))
        dirs.append(world_dirs)

    all_origins = np.vstack(origins)
    all_dirs = np.vstack(dirs)
    helper_bin = ROOT / "bench" / "raycast_helper"
    if not helper_bin.exists():
        subprocess.run(
            ["clang++", "-O3", "-std=c++17", str(ROOT / "bench" / "raycast_helper.cpp"), "-o", str(helper_bin)],
            check=True,
        )
    tris_flat = np.asarray(verts[faces], dtype=np.float64).reshape(-1)
    rays_flat = np.hstack([all_origins, all_dirs]).astype(np.float64).reshape(-1)
    header = struct.pack("<II", len(faces), len(all_origins))
    payload = header + tris_flat.tobytes() + rays_flat.tobytes()
    proc = subprocess.run([str(helper_bin)], input=payload, capture_output=True, check=True)
    hits = np.frombuffer(proc.stdout, dtype=np.uint8).astype(bool)
    vis = 1.0 - hits.reshape(len(edges_arr), len(hemi)).mean(axis=1)

    np.savez(
        cache_path,
        first_vertex=first_vertex,
        edges=edges_arr,
        edge_lengths=edge_lengths,
        signed_dihedral=signed_dihedral,
        is_boundary=is_boundary,
        edge_visibility=vis,
    )
    return {
        "first_vertex": first_vertex,
        "edges": edges_arr,
        "edge_lengths": edge_lengths,
        "signed_dihedral": signed_dihedral,
        "is_boundary": is_boundary,
        "edge_visibility": vis,
    }


def compute_chart_ids(faces_v: np.ndarray, faces_vt: np.ndarray) -> np.ndarray:
    """Connected components where faces share a 3D edge AND matching UV edge indices."""
    edge_to_faces: dict[tuple[int, int, int, int], list[int]] = defaultdict(list)
    n_faces = len(faces_v)
    for fi in range(n_faces):
        fv = faces_v[fi]
        ft = faces_vt[fi]
        for k in range(3):
            nk = (k + 1) % 3
            a_v, b_v = int(fv[k]), int(fv[nk])
            a_t, b_t = int(ft[k]), int(ft[nk])
            if a_v <= b_v:
                key = (a_v, b_v, a_t, b_t)
            else:
                key = (b_v, a_v, b_t, a_t)
            edge_to_faces[key].append(fi)

    adj: list[list[int]] = [[] for _ in range(n_faces)]
    for inc in edge_to_faces.values():
        if len(inc) >= 2:
            base = inc[0]
            for other in inc[1:]:
                adj[base].append(other)
                adj[other].append(base)

    chart_ids = np.full(n_faces, -1, dtype=np.int64)
    cid = 0
    for start in range(n_faces):
        if chart_ids[start] != -1:
            continue
        queue = deque([start])
        chart_ids[start] = cid
        while queue:
            current = queue.popleft()
            for nxt in adj[current]:
                if chart_ids[nxt] == -1:
                    chart_ids[nxt] = cid
                    queue.append(nxt)
        cid += 1
    return chart_ids


def compute_overlap_pct(uvs: np.ndarray, faces_vt: np.ndarray, resolution: int = 1024) -> float:
    """Exact triangle interior rasterization on a 1024x1024 grid with conservative edge exclusion."""
    counts = np.zeros((resolution, resolution), dtype=np.int32)
    pts = uvs * float(resolution)
    t0 = pts[faces_vt[:, 0]]
    t1 = pts[faces_vt[:, 1]]
    t2 = pts[faces_vt[:, 2]]

    for fi in range(len(faces_vt)):
        x0, y0 = t0[fi]
        x1, y1 = t1[fi]
        x2, y2 = t2[fi]
        area2 = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0)
        if abs(area2) <= 1e-8:
            continue
        min_x = max(0, int(np.floor(min(x0, x1, x2))))
        max_x = min(resolution - 1, int(np.ceil(max(x0, x1, x2))))
        min_y = max(0, int(np.floor(min(y0, y1, y2))))
        max_y = min(resolution - 1, int(np.ceil(max(y0, y1, y2))))
        if min_x > max_x or min_y > max_y:
            continue

        xs = np.arange(min_x, max_x + 1, dtype=np.float64) + 0.5
        ys = np.arange(min_y, max_y + 1, dtype=np.float64) + 0.5
        gx, gy = np.meshgrid(xs, ys)
        w0 = ((x1 - gx) * (y2 - gy) - (x2 - gx) * (y1 - gy)) / area2
        w1 = ((x2 - gx) * (y0 - gy) - (x0 - gx) * (y2 - gy)) / area2
        w2 = 1.0 - w0 - w1
        inside = (w0 > 1e-4) & (w1 > 1e-4) & (w2 > 1e-4)
        counts[min_y : max_y + 1, min_x : max_x + 1] += inside.astype(np.int32)

    occupied = int(np.sum(counts >= 1))
    if occupied == 0:
        return 0.0
    overlapped = int(np.sum(counts >= 2))
    return 100.0 * overlapped / float(occupied)


def evaluate_uv(mesh_name: str, input_obj: Path, uv_obj: Path, runtime_ms: float) -> dict:
    verts, faces_v, uvs, faces_vt = parse_uv_obj(uv_obj)
    if len(uvs) == 0 or np.any(faces_vt < 0) or not np.all(np.isfinite(uvs)) or len(faces_v) == 0:
        return {
            "mesh": mesh_name,
            "success": False,
            "flipped_tris": len(faces_v),
            "flipped_pct": 100.0,
            "overlap_pct": 100.0,
            "area_distortion_pct": 200.0,
            "sym_dirichlet_mean": 1e4,
            "sym_dirichlet_p95": 1e4,
            "angle_dist_mean": 1e4,
            "texel_density_cv": 1e4,
            "chart_count": 0,
            "seam_length_norm": 0.0,
            "vis_weighted_seam": 1.0,
            "crease_aligned_pct": 0.0,
            "pack_efficiency": 0.0,
            "runtime_ms": runtime_ms,
        }

    # Check bounds [0, 1]^2
    in_bounds = bool(
        np.all(uvs[:, 0] >= -1e-4)
        and np.all(uvs[:, 0] <= 1.0 + 1e-4)
        and np.all(uvs[:, 1] >= -1e-4)
        and np.all(uvs[:, 1] <= 1.0 + 1e-4)
    )

    p0 = verts[faces_v[:, 0]]
    p1 = verts[faces_v[:, 1]]
    p2 = verts[faces_v[:, 2]]
    e1_3d = p1 - p0
    e2_3d = p2 - p0
    cross_3d = np.cross(e1_3d, e2_3d)
    area_3d = 0.5 * np.linalg.norm(cross_3d, axis=1)
    valid_3d = area_3d > 1e-12
    total_3d_area = float(np.sum(area_3d[valid_3d]))

    q0 = uvs[faces_vt[:, 0]]
    q1 = uvs[faces_vt[:, 1]]
    q2 = uvs[faces_vt[:, 2]]
    u1 = q1 - q0
    u2 = q2 - q0
    signed_area_2d = 0.5 * (u1[:, 0] * u2[:, 1] - u1[:, 1] * u2[:, 0])

    edge_cache = compute_or_load_mesh_edge_cache(mesh_name, input_obj)
    first_vertex = edge_cache["first_vertex"]
    if len(first_vertex) != len(verts):
        raise ValueError(f"{mesh_name}: the UV file has {len(verts)} vertices and the input has {len(first_vertex)}")
    faces_v = first_vertex[faces_v]
    faces_vt = first_uv_at_each_place(faces_v, uvs, faces_vt)

    chart_ids = compute_chart_ids(faces_v, faces_vt)
    chart_count = int(chart_ids.max() + 1) if len(chart_ids) > 0 else 0

    # Per-chart orientation check: if a chart is consistently inverted, measure flips relative to chart sign
    flipped_mask = np.zeros(len(faces_v), dtype=bool)
    for cid in range(chart_count):
        mask = chart_ids == cid
        chart_sum = float(np.sum(signed_area_2d[mask & valid_3d]))
        sign = 1.0 if chart_sum >= 0.0 else -1.0
        flipped_mask |= mask & valid_3d & ((signed_area_2d * sign) <= 1e-12)

    flipped_tris = int(np.sum(flipped_mask))
    valid_count = max(1, int(np.sum(valid_3d)))
    flipped_pct = 100.0 * flipped_tris / float(valid_count)

    total_2d_area = float(np.sum(np.abs(signed_area_2d[valid_3d])))
    # Compare each triangle's share of the atlas to its share of the surface.
    # The maximum L1 distance between two distributions is 2.
    area_distortion_pct = 200.0
    if total_3d_area > 0.0 and total_2d_area > 0.0:
        uv_share = np.abs(signed_area_2d[valid_3d]) / total_2d_area
        surface_share = area_3d[valid_3d] / total_3d_area
        area_distortion_pct = 100.0 * float(np.sum(np.abs(uv_share - surface_share)))
    pack_efficiency = total_2d_area if in_bounds else 0.0

    # Global scale normalization so Symmetric Dirichlet & conformal ratio are scale-invariant
    scale = np.sqrt(total_3d_area / max(total_2d_area, 1e-16)) if total_2d_area > 1e-16 else 1.0
    sd_vals = np.full(len(faces_v), 1e4, dtype=np.float64)
    ang_vals = np.full(len(faces_v), 1e4, dtype=np.float64)
    density_vals = np.zeros(len(faces_v), dtype=np.float64)

    for fi in np.where(valid_3d)[0]:
        a1 = e1_3d[fi]
        a2 = e2_3d[fi]
        l1 = np.linalg.norm(a1)
        if l1 <= 1e-12:
            continue
        x_hat = a1 / l1
        n_vec = cross_3d[fi]
        z_hat = n_vec / np.maximum(np.linalg.norm(n_vec), 1e-12)
        y_hat = np.cross(z_hat, x_hat)
        # 2x2 local 3D frame: [x1, x2; 0, y2]
        dm = np.array([[l1, float(np.dot(a2, x_hat))], [0.0, float(np.dot(a2, y_hat))]], dtype=np.float64)
        ds = np.array([[u1[fi, 0], u2[fi, 0]], [u1[fi, 1], u2[fi, 1]]], dtype=np.float64) * scale
        det_dm = dm[0, 0] * dm[1, 1]
        if abs(det_dm) <= 1e-12:
            continue
        jacobian = ds @ np.linalg.inv(dm)
        singular_values = np.linalg.svd(jacobian, compute_uv=False)
        s1 = max(float(singular_values[0]), 1e-8)
        s2 = max(float(singular_values[1]), 1e-8)
        sd = 0.5 * (s1 * s1 + 1.0 / (s1 * s1) + s2 * s2 + 1.0 / (s2 * s2))
        sd_vals[fi] = min(sd, 1e4)
        ang_vals[fi] = min(0.5 * (s1 / s2 + s2 / s1), 1e4)
        density_vals[fi] = np.sqrt(max(abs(signed_area_2d[fi]), 0.0) / area_3d[fi])

    w = area_3d[valid_3d]
    w_sum = max(float(np.sum(w)), 1e-12)
    sym_dirichlet_mean = float(np.sum(sd_vals[valid_3d] * w) / w_sum)
    sym_dirichlet_p95 = float(np.percentile(sd_vals[valid_3d], 95))
    angle_dist_mean = float(np.sum(ang_vals[valid_3d] * w) / w_sum)

    dens_valid = density_vals[valid_3d]
    d_mean = float(np.sum(dens_valid * w) / w_sum)
    d_var = float(np.sum(((dens_valid - d_mean) ** 2) * w) / w_sum)
    texel_density_cv = float(np.sqrt(d_var) / max(d_mean, 1e-12))

    # Seam analysis against cached 3D geometry & 24-ray visibility
    uv_edge_pairs: dict[tuple[int, int], set[tuple[int, int]]] = defaultdict(set)
    uv_edge_counts: dict[tuple[int, int], int] = defaultdict(int)
    for fi in range(len(faces_v)):
        fv = faces_v[fi]
        ft = faces_vt[fi]
        for k in range(3):
            nk = (k + 1) % 3
            va, vb = int(fv[k]), int(fv[nk])
            ta, tb = int(ft[k]), int(ft[nk])
            if va <= vb:
                ekey = (va, vb)
                tkey = (ta, tb)
            else:
                ekey = (vb, va)
                tkey = (tb, ta)
            uv_edge_pairs[ekey].add(tkey)
            uv_edge_counts[ekey] += 1

    cache_edges = edge_cache["edges"]
    cache_len = edge_cache["edge_lengths"]
    cache_dih = edge_cache["signed_dihedral"]
    cache_bnd = edge_cache["is_boundary"]
    cache_vis = edge_cache["edge_visibility"]

    seam_len = 0.0
    vis_seam_sum = 0.0
    crease_seam_len = 0.0
    for ei, (u, v) in enumerate(cache_edges):
        ekey = (int(u), int(v))
        # Boundary or non-manifold or split UV edge is a seam edge
        is_seam = len(uv_edge_pairs[ekey]) > 1 or uv_edge_counts[ekey] != 2
        if is_seam:
            elen = float(cache_len[ei])
            seam_len += elen
            vis_seam_sum += elen * float(cache_vis[ei])
            is_crease = bool(cache_bnd[ei]) or abs(float(cache_dih[ei])) >= 25.0 or float(cache_dih[ei]) <= -12.0
            if is_crease:
                crease_seam_len += elen

    seam_length_norm = seam_len / np.sqrt(max(total_3d_area, 1e-12))
    vis_weighted_seam = vis_seam_sum / max(seam_len, 1e-12)
    crease_aligned_pct = 100.0 * crease_seam_len / max(seam_len, 1e-12)
    overlap_pct = compute_overlap_pct(uvs, faces_vt, resolution=1024)

    return {
        "mesh": mesh_name,
        "success": True,
        "flipped_tris": flipped_tris,
        "flipped_pct": flipped_pct,
        "overlap_pct": overlap_pct,
        "area_distortion_pct": area_distortion_pct,
        "sym_dirichlet_mean": sym_dirichlet_mean,
        "sym_dirichlet_p95": sym_dirichlet_p95,
        "angle_dist_mean": angle_dist_mean,
        "texel_density_cv": texel_density_cv,
        "chart_count": chart_count,
        "seam_length_norm": seam_length_norm,
        "vis_weighted_seam": vis_weighted_seam,
        "crease_aligned_pct": crease_aligned_pct,
        "pack_efficiency": pack_efficiency,
        "runtime_ms": runtime_ms,
    }
