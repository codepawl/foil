from __future__ import annotations

import argparse
import json
from collections import defaultdict
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.collections import LineCollection
from mpl_toolkits.mplot3d.art3d import Line3DCollection, Poly3DCollection
import numpy as np

from metrics import compute_chart_ids, parse_uv_obj

ROOT = Path(__file__).resolve().parent.parent
MANIFEST_PATH = ROOT / "data" / "meshes" / "manifest.json"
QA_DIR = ROOT / "out" / "qa"


def find_seam_segments(verts: np.ndarray, faces_v: np.ndarray, faces_vt: np.ndarray) -> np.ndarray:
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
                ekey, tkey = (va, vb), (ta, tb)
            else:
                ekey, tkey = (vb, va), (tb, ta)
            uv_edge_pairs[ekey].add(tkey)
            uv_edge_counts[ekey] += 1

    segs = []
    for (u, v), tset in uv_edge_pairs.items():
        if len(tset) > 1 or uv_edge_counts[(u, v)] != 2:
            segs.append([verts[u], verts[v]])
    return np.asarray(segs, dtype=np.float64) if segs else np.zeros((0, 2, 3), dtype=np.float64)


def draw_3d_panel(ax, uv_obj: Path, title: str) -> None:
    verts, faces_v, _, faces_vt = parse_uv_obj(uv_obj)
    tris = verts[faces_v]
    e1 = tris[:, 1] - tris[:, 0]
    e2 = tris[:, 2] - tris[:, 0]
    nrm = np.cross(e1, e2)
    nlen = np.linalg.norm(nrm, axis=1, keepdims=True)
    nrm = np.where(nlen > 1e-12, nrm / np.maximum(nlen, 1e-12), np.array([0.0, 1.0, 0.0]))
    light = np.array([0.45, 0.72, 0.53])
    light /= np.linalg.norm(light)
    shade = 0.35 + 0.58 * np.clip(nrm @ light, 0.0, 1.0)
    colors = np.stack([shade * 0.92, shade * 0.92, shade * 0.94, np.ones_like(shade)], axis=1)

    poly = Poly3DCollection(tris, facecolors=colors, edgecolors="none", linewidths=0.0)
    ax.add_collection3d(poly)
    segs = find_seam_segments(verts, faces_v, faces_vt)
    if len(segs) > 0:
        lc = Line3DCollection(segs, colors="#ff2b2b", linewidths=1.35, alpha=0.95)
        ax.add_collection3d(lc)

    bmin = verts.min(axis=0)
    bmax = verts.max(axis=0)
    center = 0.5 * (bmin + bmax)
    span = float(np.max(bmax - bmin)) * 0.55
    ax.set_xlim(center[0] - span, center[0] + span)
    ax.set_ylim(center[1] - span, center[1] + span)
    ax.set_zlim(center[2] - span, center[2] + span)
    ax.view_init(elev=22, azim=-52)
    ax.set_axis_off()
    ax.set_title(title, fontsize=11, fontweight="bold", color="#f0f0ea", pad=6)


def draw_uv_panel(ax, uv_obj: Path, metric_row: dict, title: str) -> None:
    _, faces_v, uvs, faces_vt = parse_uv_obj(uv_obj)
    chart_ids = compute_chart_ids(faces_v, faces_vt)
    cmap = plt.get_cmap("tab20")
    tri_uv = uvs[faces_vt]

    segs = []
    face_cols = []
    for fi, tri in enumerate(tri_uv):
        chart_color = cmap(int(chart_ids[fi]) % 20)
        face_cols.append((chart_color[0], chart_color[1], chart_color[2], 0.75))
        segs.append([tri[0], tri[1]])
        segs.append([tri[1], tri[2]])
        segs.append([tri[2], tri[0]])

    from matplotlib.collections import PolyCollection

    pc = PolyCollection(tri_uv, facecolors=face_cols, edgecolors="none")
    ax.add_collection(pc)
    if segs:
        lc = LineCollection(segs, colors=(0.07, 0.07, 0.08, 0.35), linewidths=0.35)
        ax.add_collection(lc)

    ax.set_xlim(-0.02, 1.02)
    ax.set_ylim(-0.02, 1.02)
    ax.set_aspect("equal")
    ax.set_facecolor("#18191e")
    for spine in ax.spines.values():
        spine.set_edgecolor("#464955")
    ax.set_xticks([])
    ax.set_yticks([])

    stats_txt = (
        f"charts: {metric_row['chart_count']} | pack: {metric_row['pack_efficiency']*100:.1f}%\n"
        f"SD: {metric_row['sym_dirichlet_mean']:.3f} | vis: {metric_row['vis_weighted_seam']:.3f} | "
        f"ovlp: {metric_row['overlap_pct']:.2f}% | flip: {metric_row['flipped_tris']}"
    )
    ax.set_title(f"{title}\n{stats_txt}", fontsize=9.5, color="#e6e6e0", pad=6)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--tag", default=None)
    args = parser.parse_args()

    QA_DIR.mkdir(parents=True, exist_ok=True)
    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    x_res = {
        r["mesh"]: r
        for r in json.loads((ROOT / "results" / "xatlas_baseline.json").read_text())["meshes"]
    }
    v05_path = ROOT / "results" / "seam_uv_v05.json"
    v04_path = ROOT / "results" / "seam_uv_v04.json"
    v03_path = ROOT / "results" / "seam_uv_v03.json"
    v02_path = ROOT / "results" / "seam_uv_v02.json"
    if v05_path.exists():
        default_tag = "seam_uv_v05"
    elif v04_path.exists():
        default_tag = "seam_uv_v04"
    elif v03_path.exists():
        default_tag = "seam_uv_v03"
    elif v02_path.exists():
        default_tag = "seam_uv_v02"
    else:
        default_tag = "seam_uv_v01"
    tag = args.tag or default_tag
    if "v05" in tag:
        label = "seam-uv v0.5"
    elif "v04" in tag:
        label = "seam-uv v0.4"
    elif "v03" in tag:
        label = "seam-uv v0.3"
    elif "v02" in tag:
        label = "seam-uv v0.2"
    else:
        label = "seam-uv v0.1"
    s_res = {
        r["mesh"]: r
        for r in json.loads((ROOT / "results" / f"{tag}.json").read_text())["meshes"]
    }

    for name in manifest:
        x_obj = ROOT / "out" / "xatlas" / f"{name}.obj"
        s_obj = ROOT / "out" / "seam-uv" / f"{name}.obj"
        if not (x_obj.exists() and s_obj.exists()):
            continue
        fig = plt.figure(figsize=(11, 10), facecolor="#111216", dpi=150)
        ax1 = fig.add_subplot(2, 2, 1, projection="3d", facecolor="#111216")
        ax2 = fig.add_subplot(2, 2, 2, projection="3d", facecolor="#111216")
        ax3 = fig.add_subplot(2, 2, 3)
        ax4 = fig.add_subplot(2, 2, 4)

        draw_3d_panel(ax1, x_obj, f"{name}: xatlas seams (red)")
        draw_3d_panel(ax2, s_obj, f"{name}: {label} seams (red)")
        draw_uv_panel(ax3, x_obj, x_res[name], "xatlas UV Atlas")
        draw_uv_panel(ax4, s_obj, s_res[name], f"{label} UV Atlas")

        plt.tight_layout(pad=1.2)
        out_png = QA_DIR / f"{name}_compare.png"
        fig.savefig(out_png, facecolor=fig.get_facecolor())
        plt.close(fig)
        print(f"Rendered {out_png.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
