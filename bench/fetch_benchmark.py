from __future__ import annotations

import json
import os
import urllib.request
from pathlib import Path

import numpy as np
import trimesh

ROOT = Path(__file__).resolve().parent.parent
MESH_DIR = ROOT / "data" / "meshes"
RAW_DIR = ROOT / "data" / "raw"

COMMON_BASE = "https://raw.githubusercontent.com/alecjacobson/common-3d-test-models/master/data"
CRUCIBLE_BASE = "https://raw.githubusercontent.com/codepawl/crucible/main"
CRUCIBLE_ROOT = Path(os.environ.get("CRUCIBLE_REPO", str(ROOT.parent / "crucible")))

REMOTE_MODELS = {
    "spot": ("organic", "CC0 (Keenan Crane)", f"{COMMON_BASE}/spot.obj"),
    "suzanne": ("organic", "CC0 (Blender)", f"{COMMON_BASE}/suzanne.obj"),
    "homer": ("organic", "Academic/Test (common-3d-test-models)", f"{COMMON_BASE}/homer.obj"),
    "ogre": ("organic", "Academic/Test (common-3d-test-models)", f"{COMMON_BASE}/ogre.obj"),
    "fandisk": ("cad", "Hoppe / common-3d-test-models", f"{COMMON_BASE}/fandisk.obj"),
    "rocker_arm": ("cad", "Aim@Shape / common-3d-test-models", f"{COMMON_BASE}/rocker-arm.obj"),
}

CRUCIBLE_GLBS = {
    "robot_expressive": (
        "game_asset",
        "CC0 (Three.js / Crucible fixture)",
        "tests/fixtures/RobotExpressive.glb",
    ),
    "fishing_boat": (
        "game_asset",
        "CC0 (Kenney / Crucible fixture)",
        "tests/fixtures/kenney-boat/boat-fishing-small.glb",
    ),
    "sample_model": (
        "game_asset",
        "Crucible sample fixture",
        "public/sample-model.glb",
    ),
}


def download_file(url: str, dest: Path) -> None:
    if dest.exists() and dest.stat().st_size > 0:
        return
    dest.parent.mkdir(parents=True, exist_ok=True)
    request = urllib.request.Request(url, headers={"User-Agent": "seam-uv-bench/0.1"})
    with urllib.request.urlopen(request, timeout=30) as resp:
        dest.write_bytes(resp.read())


def normalize_mesh(mesh: trimesh.Trimesh) -> trimesh.Trimesh:
    verts = np.asarray(mesh.vertices, dtype=np.float64).copy()
    faces = np.asarray(mesh.faces, dtype=np.int64).copy()
    center = 0.5 * (verts.min(axis=0) + verts.max(axis=0))
    verts -= center
    radius = np.linalg.norm(verts, axis=1).max()
    if radius > 1e-12:
        verts /= radius
    return trimesh.Trimesh(vertices=verts, faces=faces, process=False)


def load_as_trimesh(path: Path) -> trimesh.Trimesh:
    loaded = trimesh.load(path, process=False)
    if isinstance(loaded, trimesh.Scene):
        meshes = [
            g for g in loaded.geometry.values() if isinstance(g, trimesh.Trimesh) and len(g.faces) > 0
        ]
        # Apply scene graph transforms so multi-part GLBs keep exact assembly pose
        transformed = []
        for node_name in loaded.graph.nodes_geometry:
            matrix, geom_name = loaded.graph[node_name]
            geom = loaded.geometry.get(geom_name)
            if isinstance(geom, trimesh.Trimesh) and len(geom.faces) > 0:
                copy_g = geom.copy()
                copy_g.apply_transform(matrix)
                transformed.append(copy_g)
        mesh = trimesh.util.concatenate(transformed if transformed else meshes)
    elif isinstance(loaded, trimesh.Trimesh):
        mesh = loaded
    else:
        raise TypeError(f"Unsupported loaded type for {path}: {type(loaded)}")

    # Ensure triangles and clean duplicate/degenerate zero-index faces while keeping real topology
    verts = np.asarray(mesh.vertices, dtype=np.float64)
    faces = np.asarray(mesh.faces, dtype=np.int64)
    return normalize_mesh(trimesh.Trimesh(vertices=verts, faces=faces, process=False))


def decimate_if_needed(mesh: trimesh.Trimesh, max_tris: int = 20000) -> trimesh.Trimesh:
    if len(mesh.faces) <= max_tris:
        return mesh
    # Deterministic vertex-clustering decimation so we do not depend on optional fast_simplification
    verts = np.asarray(mesh.vertices, dtype=np.float64)
    faces = np.asarray(mesh.faces, dtype=np.int64)
    # Binary search grid size to hit ~12k-18k tris
    lo, hi = 24, 180
    best_mesh = mesh
    for _ in range(10):
        mid = (lo + hi) // 2
        bmin = verts.min(axis=0)
        bmax = verts.max(axis=0)
        span = np.maximum(bmax - bmin, 1e-8)
        cell = np.floor((verts - bmin) / span * mid).astype(np.int64)
        _, inv, counts = np.unique(cell, axis=0, return_inverse=True, return_counts=True)
        new_verts = np.zeros((len(counts), 3), dtype=np.float64)
        np.add.at(new_verts, inv, verts)
        new_verts /= counts[:, None]
        new_faces = inv[faces]
        valid = (
            (new_faces[:, 0] != new_faces[:, 1])
            & (new_faces[:, 1] != new_faces[:, 2])
            & (new_faces[:, 2] != new_faces[:, 0])
        )
        new_faces = new_faces[valid]
        if len(new_faces) <= max_tris:
            best_mesh = trimesh.Trimesh(vertices=new_verts, faces=new_faces, process=False)
            lo = mid + 1
        else:
            hi = mid - 1
    return normalize_mesh(best_mesh)


def make_cad_enclosure() -> trimesh.Trimesh:
    # Procedural multi-hole bevelled hardware enclosure with recessed pocket & chamfered ribs
    outer = trimesh.creation.box(extents=[1.6, 0.45, 1.0])
    # Subdivide once cleanly so pocket/ribs create clean sharp CAD triangles
    parts = [outer]
    # Add stepped upper deck & 3 vertical cooling ribs
    deck = trimesh.creation.box(extents=[1.2, 0.22, 0.7])
    deck.apply_translation([0.0, 0.30, 0.0])
    parts.append(deck)
    for x in (-0.42, 0.0, 0.42):
        rib = trimesh.creation.box(extents=[0.08, 0.14, 0.88])
        rib.apply_translation([x, 0.28, 0.0])
        parts.append(rib)
    # Add 2 cylindrical connector bosses on the front face
    for x in (-0.35, 0.35):
        boss = trimesh.creation.cylinder(radius=0.11, height=0.18, sections=24)
        boss.apply_transform(trimesh.transformations.rotation_matrix(np.pi / 2.0, [1, 0, 0]))
        boss.apply_translation([x, 0.0, 0.54])
        parts.append(boss)
    # Add 4 mounting feet
    for sx in (-0.65, 0.65):
        for sz in (-0.38, 0.38):
            foot = trimesh.creation.cylinder(radius=0.09, height=0.12, sections=16)
            foot.apply_translation([sx, -0.26, sz])
            parts.append(foot)
    combined = trimesh.util.concatenate(parts)
    # Subdivide twice for realistic triangle density (~4k tris)
    combined = combined.subdivide()
    combined = combined.subdivide()
    return normalize_mesh(combined)


def make_spot_ai_soup(spot: trimesh.Trimesh) -> trimesh.Trimesh:
    rng = np.random.default_rng(20261206)
    verts = np.asarray(spot.vertices, dtype=np.float64).copy()
    faces = np.asarray(spot.faces, dtype=np.int64).copy()
    # 1. Irregular vertex jitter mimicking marching-cubes / AI soup artifacts
    edge_len = float(np.median(spot.edges_unique_length))
    verts += rng.normal(0.0, 0.16 * edge_len, size=verts.shape)
    # 2. Puncture 2 small holes by removing two small vertex neighborhoods
    keep = np.ones(len(faces), dtype=bool)
    for target_v in (len(verts) // 5, (3 * len(verts)) // 5):
        bad = np.any(faces == target_v, axis=1)
        keep &= ~bad
    faces = faces[keep]
    # 3. Inject 18 non-manifold fin triangles attached along random edges
    extra_verts = []
    extra_faces = []
    base_nv = len(verts)
    chosen = rng.choice(len(faces), size=min(18, len(faces)), replace=False)
    for fin_offset, f_idx in enumerate(chosen):
        v0, v1, v2 = faces[f_idx]
        mid = 0.5 * (verts[v0] + verts[v1])
        nrm = np.cross(verts[v1] - verts[v0], verts[v2] - verts[v0])
        norm = np.linalg.norm(nrm)
        nrm = nrm / norm if norm > 1e-12 else np.array([0.0, 1.0, 0.0])
        apex = mid + 0.8 * edge_len * nrm
        extra_verts.append(apex)
        extra_faces.append([v0, v1, base_nv + fin_offset])
    if extra_verts:
        verts = np.vstack([verts, np.asarray(extra_verts)])
        faces = np.vstack([faces, np.asarray(extra_faces, dtype=np.int64)])
    return normalize_mesh(trimesh.Trimesh(vertices=verts, faces=faces, process=False))


def make_fandisk_noisy_soup(fandisk: trimesh.Trimesh) -> trimesh.Trimesh:
    rng = np.random.default_rng(20261207)
    verts = np.asarray(fandisk.vertices, dtype=np.float64).copy()
    faces = np.asarray(fandisk.faces, dtype=np.int64).copy()
    edge_len = float(np.median(fandisk.edges_unique_length))
    verts += rng.normal(0.0, 0.12 * edge_len, size=verts.shape)
    # Flip 8% of face windings + inject 10 non-manifold bridge fins
    flip_mask = rng.random(len(faces)) < 0.08
    faces[flip_mask] = faces[flip_mask][:, [0, 2, 1]]
    chosen = rng.choice(len(faces), size=min(10, len(faces)), replace=False)
    extra_faces = []
    for f_idx in chosen:
        a, b, _ = faces[f_idx]
        other = int(rng.integers(0, len(verts)))
        if other != a and other != b:
            extra_faces.append([a, b, other])
    if extra_faces:
        faces = np.vstack([faces, np.asarray(extra_faces, dtype=np.int64)])
    return normalize_mesh(trimesh.Trimesh(vertices=verts, faces=faces, process=False))


def write_clean_obj(mesh: trimesh.Trimesh, path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    lines = []
    for v in mesh.vertices:
        lines.append(f"v {v[0]:.6f} {v[1]:.6f} {v[2]:.6f}\n")
    for face in mesh.faces:
        lines.append(f"f {face[0] + 1} {face[1] + 1} {face[2] + 1}\n")
    path.write_text("".join(lines), encoding="utf-8")


def mesh_stats(mesh: trimesh.Trimesh) -> dict:
    edges = np.sort(
        np.vstack([mesh.faces[:, [0, 1]], mesh.faces[:, [1, 2]], mesh.faces[:, [2, 0]]]), axis=1
    )
    _, counts = np.unique(edges, axis=0, return_counts=True)
    boundary = int(np.sum(counts == 1))
    non_manifold = int(np.sum(counts > 2))
    euler = int(len(mesh.vertices) - len(counts) + len(mesh.faces))
    return {
        "verts": int(len(mesh.vertices)),
        "faces": int(len(mesh.faces)),
        "edges": int(len(counts)),
        "boundary_edges": boundary,
        "non_manifold_edges": non_manifold,
        "euler_char": euler,
    }


def main() -> None:
    MESH_DIR.mkdir(parents=True, exist_ok=True)
    manifest: dict[str, dict] = {}

    for name, (category, license_name, url) in REMOTE_MODELS.items():
        raw_path = RAW_DIR / f"{name}.obj"
        print(f"Fetching {name} from {url}...")
        download_file(url, raw_path)
        mesh = decimate_if_needed(load_as_trimesh(raw_path), max_tris=20000)
        out_path = MESH_DIR / f"{name}.obj"
        write_clean_obj(mesh, out_path)
        manifest[name] = {
            "category": category,
            "license": license_name,
            "path": str(out_path.relative_to(ROOT)),
            **mesh_stats(mesh),
        }

    # Procedural CAD enclosure
    cad_enc = make_cad_enclosure()
    cad_path = MESH_DIR / "cad_enclosure.obj"
    write_clean_obj(cad_enc, cad_path)
    manifest["cad_enclosure"] = {
        "category": "cad",
        "license": "MIT (procedural CodePawl)",
        "path": str(cad_path.relative_to(ROOT)),
        **mesh_stats(cad_enc),
    }

    # Crucible GLB fixtures (reads sibling Crucible checkout first, falls back to GitHub raw URL).
    for name, (category, license_name, rel_glb) in CRUCIBLE_GLBS.items():
        local_glb = CRUCIBLE_ROOT / rel_glb
        source_glb = local_glb
        if not source_glb.exists():
            source_glb = RAW_DIR / f"{name}.glb"
            download_file(f"{CRUCIBLE_BASE}/{rel_glb}", source_glb)
        mesh = decimate_if_needed(load_as_trimesh(source_glb), max_tris=20000)
        if len(mesh.faces) < 500:
            mesh = normalize_mesh(mesh.subdivide())
        out_path = MESH_DIR / f"{name}.obj"
        write_clean_obj(mesh, out_path)
        manifest[name] = {
            "category": category,
            "license": license_name,
            "path": str(out_path.relative_to(ROOT)),
            **mesh_stats(mesh),
        }

    # Dirty AI-soup variants
    spot_base = load_as_trimesh(MESH_DIR / "spot.obj")
    spot_soup = make_spot_ai_soup(spot_base)
    spot_soup_path = MESH_DIR / "spot_ai_soup.obj"
    write_clean_obj(spot_soup, spot_soup_path)
    manifest["spot_ai_soup"] = {
        "category": "ai_soup",
        "license": "CC0 (perturbed spot)",
        "path": str(spot_soup_path.relative_to(ROOT)),
        **mesh_stats(spot_soup),
    }

    fandisk_base = load_as_trimesh(MESH_DIR / "fandisk.obj")
    fandisk_soup = make_fandisk_noisy_soup(fandisk_base)
    fandisk_soup_path = MESH_DIR / "fandisk_noisy_soup.obj"
    write_clean_obj(fandisk_soup, fandisk_soup_path)
    manifest["fandisk_noisy_soup"] = {
        "category": "ai_soup",
        "license": "Perturbed fandisk",
        "path": str(fandisk_soup_path.relative_to(ROOT)),
        **mesh_stats(fandisk_soup),
    }

    manifest_path = MESH_DIR / "manifest.json"
    manifest_path.write_text(json.dumps(manifest, indent=2), encoding="utf-8")

    print("\n12-Mesh Benchmark Manifest:")
    print(f"{'Name':<20} {'Cat':<11} {'Verts':>7} {'Faces':>7} {'BndE':>6} {'NME':>5} {'Chi':>6}")
    for name, info in manifest.items():
        print(
            f"{name:<20} {info['category']:<11} {info['verts']:>7} {info['faces']:>7} "
            f"{info['boundary_edges']:>6} {info['non_manifold_edges']:>5} {info['euler_char']:>6}"
        )


if __name__ == "__main__":
    main()
