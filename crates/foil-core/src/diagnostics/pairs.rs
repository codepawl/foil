//! Interior overlap and inter-island distances in the unwrapped UV plane.
use super::{cross, difference, dot, FaceMetrics, Triangle, Uv, INSUFFICIENT_GAP, OVERLAP};

#[derive(Clone, Copy)]
struct Bounds {
    min: Uv,
    max: Uv,
}

impl Bounds {
    fn include(&mut self, other: Bounds) {
        for axis in 0..2 {
            self.min[axis] = self.min[axis].min(other.min[axis]);
            self.max[axis] = self.max[axis].max(other.max[axis]);
        }
    }

    fn near(self, other: Bounds, margin: f64) -> bool {
        (0..2).all(|axis| {
            self.min[axis] - other.max[axis] <= margin && other.min[axis] - self.max[axis] <= margin
        })
    }
}

pub(super) struct Footprint {
    face: usize,
    uv: Triangle,
    bounds: Bounds,
    subtree: Bounds,
    subtree_island: Option<usize>,
}

impl Footprint {
    pub(super) fn new(face: usize, uv: Triangle, island: usize) -> Self {
        let mut bounds = Bounds {
            min: uv[0],
            max: uv[0],
        };
        for point in &uv[1..] {
            bounds.include(Bounds {
                min: *point,
                max: *point,
            });
        }
        Self {
            face,
            uv,
            bounds,
            subtree: bounds,
            subtree_island: Some(island),
        }
    }
}

// Store a balanced bounding box tree in place. The middle triangle of each
// slice carries the bounds of that entire slice, even across tile boundaries.
fn build_tree(triangles: &mut [Footprint]) {
    if triangles.len() <= 1 {
        return;
    }
    let mut bounds = triangles[0].bounds;
    let mut island = triangles[0].subtree_island;
    for triangle in &triangles[1..] {
        bounds.include(triangle.bounds);
        if triangle.subtree_island != island {
            island = None;
        }
    }
    let size = difference(bounds.max, bounds.min);
    let axis = usize::from(size[1] > size[0]);
    let center = |entry: &Footprint| entry.bounds.min[axis] + entry.bounds.max[axis];
    let middle = triangles.len() / 2;
    let (left, root, right) = triangles.select_nth_unstable_by(middle, |a, b| {
        center(a).total_cmp(&center(b)).then(a.face.cmp(&b.face))
    });
    root.subtree = bounds;
    root.subtree_island = island;
    build_tree(left);
    build_tree(right);
}

pub(super) fn mark(
    faces: &mut [FaceMetrics],
    triangles: &mut [Footprint],
    margin: f64,
) -> Result<(usize, usize), String> {
    build_tree(triangles);
    // Allow one f32 rounding step at a tile edge without losing small margins.
    let margin = margin - (f32::EPSILON as f64).min(margin * 0.001);
    let mut search = Search {
        faces,
        margin,
        overlaps: 0,
        close: 0,
        // A stack of coincident faces or a huge margin can make every pair a
        // candidate. Bound the work even for an interactive WebAssembly caller.
        remaining: triangles
            .len()
            .saturating_mul(512)
            .clamp(1_000_000, 32_000_000),
    };
    for triangle in triangles.iter() {
        search.visit(triangle, triangles)?;
    }
    Ok((search.overlaps, search.close))
}

struct Search<'a> {
    faces: &'a mut [FaceMetrics],
    margin: f64,
    overlaps: usize,
    close: usize,
    remaining: usize,
}

impl Search<'_> {
    fn visit(&mut self, query: &Footprint, tree: &[Footprint]) -> Result<(), String> {
        if tree.is_empty() {
            return Ok(());
        }
        let middle = tree.len() / 2;
        let other = &tree[middle];
        // Fine tessellation within one island needs only an overlap check.
        let margin = if other.subtree_island == Some(self.faces[query.face].island) {
            0.0
        } else {
            self.margin
        };
        if !query.bounds.near(other.subtree, margin) {
            return Ok(());
        }
        if self.remaining == 0 {
            return Err(
                "Too many nearby UV triangles. Reduce the margin or inspect fewer faces".into(),
            );
        }
        self.remaining -= 1;
        if query.face < other.face && query.bounds.near(other.bounds, margin) {
            let first = query.face;
            let second = other.face;
            let flag = if overlaps(&query.uv, &other.uv) {
                self.overlaps += 1;
                OVERLAP
            } else if self.margin > 0.0
                && self.faces[first].island != self.faces[second].island
                && too_close(&query.uv, &other.uv, self.margin)
            {
                self.close += 1;
                INSUFFICIENT_GAP
            } else {
                0
            };
            self.faces[first].flags |= flag;
            self.faces[second].flags |= flag;
        }
        self.visit(query, &tree[..middle])?;
        self.visit(query, &tree[middle + 1..])
    }
}

fn overlaps(first: &Triangle, second: &Triangle) -> bool {
    // Input is counterclockwise. A separating edge excludes point and edge
    // contact while accepting even completely coincident interiors.
    let separated = |a: &Triangle, b: &Triangle| {
        (0..3).any(|corner| {
            let start = a[corner];
            let edge = difference(a[(corner + 1) % 3], start);
            b.iter().all(|&point| {
                let offset = difference(point, start);
                let scale = (edge[0] * offset[1]).abs() + (edge[1] * offset[0]).abs();
                cross(edge, offset) <= 8.0 * f64::EPSILON * scale
            })
        })
    };
    !separated(first, second) && !separated(second, first)
}

// For disjoint triangles, a closest pair includes a vertex and a point on
// the other triangle's boundary. Test both directions, including edge ends.
fn too_close(first: &Triangle, second: &Triangle, margin: f64) -> bool {
    let near_edge = |a: &Triangle, b: &Triangle| {
        (0..3).any(|corner| {
            let start = a[corner];
            let edge = difference(a[(corner + 1) % 3], start);
            let length_sq = dot(edge, edge);
            b.iter().any(|&point| {
                let offset = difference(point, start);
                let fraction = (dot(offset, edge) / length_sq).clamp(0.0, 1.0);
                let gap = difference(offset, edge.map(|value| value * fraction));
                dot(gap, gap) < margin * margin
            })
        })
    };
    near_edge(first, second) || near_edge(second, first)
}
