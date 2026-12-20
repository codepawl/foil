use std::cmp::Ordering;

use crate::mesh::PreparedMesh;
use crate::parameterize::ParameterizedChart;
use crate::{UnwrapConfig, UvOutput};

mod tiles;
pub(crate) use tiles::place_tiles;

const GRID_SIZE: usize = 1024;
const WORDS_PER_ROW: usize = GRID_SIZE / 64; // 16 x u64 = 1024 bits per row
const COARSE_GRID: usize = 64; // 16x16 cell coarse blocks (64 x 64 = 1024)

#[derive(Clone)]
struct RasterMask {
    width_cells: usize,
    height_cells: usize,
    words: Vec<u64>,
    word_stride: usize,
    /// Non-zero `(row, word_col, word)` entries ordered for early collision rejection.
    non_zero_words: Vec<(usize, usize, u64)>,
    probe_x: usize,
    probe_y: usize,
}

#[derive(Clone)]
struct PlacedChart {
    chart_index: usize,
    rotation_rad: f64,
    min_x: f64,
    min_y: f64,
    offset_u: f64,
    offset_v: f64,
}

struct BoardState {
    rows: Vec<u64>,
    row_full: Vec<bool>,
    /// Coarse 64x64 block occupancy: bit `bx` is 1 iff all 16x16 cells in block `(bx, by)` are occupied.
    coarse_full: Vec<u64>,
    size_cursors: [usize; 5],
}

impl BoardState {
    fn new() -> Self {
        Self {
            rows: vec![0u64; GRID_SIZE * WORDS_PER_ROW],
            row_full: vec![false; GRID_SIZE],
            coarse_full: vec![0u64; COARSE_GRID],
            size_cursors: [0; 5],
        }
    }

    fn reset(&mut self) {
        self.rows.fill(0u64);
        self.row_full.fill(false);
        self.coarse_full.fill(0u64);
        self.size_cursors = [0; 5];
    }

    #[inline]
    fn stamp(&mut self, mask: &RasterMask, gx: usize, gy: usize) {
        let word_shift = gx >> 6;
        let bit_shift = gx & 63;
        for row in 0..mask.height_cells {
            let py = gy + row;
            let board_row = py * WORDS_PER_ROW;
            let mask_row = row * mask.word_stride;
            for word_col in 0..mask.word_stride {
                let word = mask.words[mask_row + word_col];
                if word == 0 {
                    continue;
                }
                let board_col = word_shift + word_col;
                self.rows[board_row + board_col] |= word << bit_shift;
                if bit_shift != 0 && board_col + 1 < WORDS_PER_ROW {
                    self.rows[board_row + board_col + 1] |= word >> (64 - bit_shift);
                }
            }
            if !self.row_full[py] {
                let row_slice = &self.rows[board_row..board_row + WORDS_PER_ROW];
                if row_slice.iter().all(|&word| word == u64::MAX) {
                    self.row_full[py] = true;
                }
            }
        }

        // Refresh touched 16x16 coarse blocks when stamps land.
        let by0 = gy >> 4;
        let by1 = ((gy + mask.height_cells).saturating_sub(1)) >> 4;
        let bx0 = gx >> 4;
        let bx1 = ((gx + mask.width_cells).saturating_sub(1)) >> 4;
        for block_y in by0..=by1.min(COARSE_GRID - 1) {
            for block_x in bx0..=bx1.min(COARSE_GRID - 1) {
                if (self.coarse_full[block_y] & (1u64 << block_x)) != 0 {
                    continue;
                }
                let y_start = block_y << 4;
                let word_col = block_x >> 2;
                let sub_shift = (block_x & 3) * 16;
                let block_mask = 0xFFFFu64 << sub_shift;
                let mut all_full = true;
                for row in y_start..y_start + 16 {
                    if (self.rows[row * WORDS_PER_ROW + word_col] & block_mask) != block_mask {
                        all_full = false;
                        break;
                    }
                }
                if all_full {
                    self.coarse_full[block_y] |= 1u64 << block_x;
                }
            }
        }
    }

    #[inline]
    fn fits(&self, mask: &RasterMask, gx: usize, gy: usize) -> bool {
        self.blocked_advance(mask, gx, gy) == 0
    }

    /// Returns 0 when the mask fits at `(gx, gy)`. Otherwise returns how many cells to the right
    /// are certain to collide as well, so the caller can jump past them.
    ///
    /// The jump comes from one colliding board cell: while the mask keeps a set cell over it,
    /// the placement stays blocked, so the run of set mask cells left of the hit can be skipped.
    #[inline]
    fn blocked_advance(&self, mask: &RasterMask, gx: usize, gy: usize) -> usize {
        if mask.width_cells >= 16 && mask.height_cells >= 16 {
            let block_x = (gx + 8) >> 4;
            let block_y = (gy + 8) >> 4;
            if block_x < COARSE_GRID
                && block_y < COARSE_GRID
                && (self.coarse_full[block_y] & (1u64 << block_x)) != 0
            {
                return 1;
            }
        }

        let word_shift = gx >> 6;
        let bit_shift = gx & 63;

        if bit_shift == 0 {
            for &(row, word_col, word) in &mask.non_zero_words {
                let board_row = (gy + row) * WORDS_PER_ROW;
                let hit = self.rows[board_row + word_shift + word_col] & word;
                if hit != 0 {
                    return set_run_below(word, 63 - hit.leading_zeros() as usize);
                }
            }
        } else {
            let inv_shift = 64 - bit_shift;
            for &(row, word_col, word) in &mask.non_zero_words {
                let board_row = (gy + row) * WORDS_PER_ROW;
                let board_col = word_shift + word_col;
                let lower_hit = self.rows[board_row + board_col] & (word << bit_shift);
                if lower_hit != 0 {
                    let mask_bit = 63 - lower_hit.leading_zeros() as usize - bit_shift;
                    return set_run_below(word, mask_bit);
                }
                let upper = word >> inv_shift;
                if upper != 0 && board_col + 1 < WORDS_PER_ROW {
                    let upper_hit = self.rows[board_row + board_col + 1] & upper;
                    if upper_hit != 0 {
                        let mask_bit = 63 - upper_hit.leading_zeros() as usize + inv_shift;
                        return set_run_below(word, mask_bit);
                    }
                }
            }
        }
        0
    }
}

/// Length of the run of set bits in `word` that ends at `bit` and extends toward bit 0.
#[inline]
fn set_run_below(word: u64, bit: usize) -> usize {
    (!(word << (63 - bit))).leading_zeros() as usize
}

pub fn pack_charts(
    mesh: &PreparedMesh,
    charts: Vec<ParameterizedChart>,
    config: &UnwrapConfig,
) -> (UvOutput, f64) {
    pack_layout(&mesh.original_positions, &mesh.original_faces, charts, config, !config.fast_mode)
}

pub(crate) fn pack_layout(
    positions: &[[f64; 3]],
    faces: &[[usize; 3]],
    charts: Vec<ParameterizedChart>,
    config: &UnwrapConfig,
    balance_area: bool,
) -> (UvOutput, f64) {
    pack_artist_layout(positions, faces, charts, config, balance_area, false)
}

pub(crate) fn pack_artist_layout(
    positions: &[[f64; 3]],
    faces: &[[usize; 3]],
    charts: Vec<ParameterizedChart>,
    config: &UnwrapConfig,
    balance_area: bool,
    compact: bool,
) -> (UvOutput, f64) {
    pack_constrained(positions, faces, charts, config, balance_area, compact, &PackRules::default())
        .expect("Unconstrained layouts always have a grid fallback")
}

#[derive(Default)]
pub(crate) struct PackRules<'a> {
    /// A cleanup proposal gets one trial at the old footprint before it can grow.
    pub minimum_coverage: Option<f64>,
    pub lock_rotation: bool,
    /// Consecutive charts are reflected copies, as produced by symmetric_charts.
    pub paired: bool,
    /// Triangles in atlas coordinates that cannot move.
    pub reserved: &'a [[[f64; 2]; 3]],
}

#[derive(Clone, Copy, PartialEq)]
enum PlacementGoal {
    Square,
    Area,
    FirstRowArea,
}

struct Search {
    defer_unplaced: bool,
    lock_rotation: bool,
    paired: bool,
    reserved: Option<RasterMask>,
    half_margin: usize,
    fast_mode: bool,
}

pub(crate) fn pack_constrained(
    positions: &[[f64; 3]],
    faces: &[[usize; 3]],
    mut charts: Vec<ParameterizedChart>,
    config: &UnwrapConfig,
    balance_area: bool,
    compact: bool,
    rules: &PackRules<'_>,
) -> Result<(UvOutput, f64), String> {
    if charts.is_empty() {
        return Ok((
            UvOutput {
                positions: positions.to_vec(),
                uvs: vec![[0.0, 0.0]],
                face_positions: faces.to_vec(),
                face_uvs: vec![[0, 0, 0]; faces.len()],
            },
            0.0,
        ));
    }
    if rules.paired && (charts.len() % 2 != 0 || balance_area) {
        return Err("Prepare mirrored chart pairs and balance area before packing".into());
    }

    let mut base_rotations = Vec::with_capacity(charts.len());
    let mut extents = Vec::new();
    let mut total_area_2d = 0.0f64;
    let mut longest_side = 0.0f64;
    for chart in &charts {
        let (angle, width, height) = min_area_box_stats(&chart.uvs);
        longest_side = longest_side.max(width).max(height);
        if compact {
            extents.push(width.max(height));
        }
        base_rotations.push(if rules.lock_rotation { 0.0 } else { angle });
        total_area_2d += chart.area_3d.max(1e-8);
    }

    let stride = if rules.paired { 2 } else { 1 };
    let mut order: Vec<usize> = (0..charts.len()).step_by(stride).collect();
    order.sort_by(|&left_index, &right_index| {
        charts[right_index]
            .area_3d
            .partial_cmp(&charts[left_index].area_3d)
            .unwrap_or(Ordering::Equal)
    });

    // The board is always 1024 cells wide. `margin_px` is given in texels of `config.resolution`,
    // so convert it to board cells first: a 4px gutter on a 512px map needs 8 board cells.
    // At the default 1024 this is the exact half-margin: `2 + 2 = 4px` between islands.
    // Half-margins above 8 cells are not supported: each cell costs one dilation pass per chart.
    let margin_cells = config
        .margin_px
        .saturating_mul(GRID_SIZE)
        .div_ceil(config.resolution.max(1));
    let half_margin = margin_cells.div_ceil(2).clamp(1, 8);

    let fast_mode = config.fast_mode;
    let mut board = BoardState::new();
    let mut rotated_scratch = Vec::new();
    let mut dilation_scratch = Vec::new();
    let search = Search {
        defer_unplaced: false,
        lock_rotation: rules.lock_rotation,
        paired: rules.paired,
        reserved: reserved_mask(rules.reserved, half_margin, &mut dilation_scratch)?,
        half_margin,
        fast_mode,
    };
    let constrained = search.lock_rotation || search.paired || search.reserved.is_some();
    // For thin strips, an area estimate can overshoot a feasible scale by
    // orders of magnitude. No side can exceed the tile's diagonal.
    let mut theoretical_max_scale = (0.95 / total_area_2d.max(1e-12)).sqrt();
    if constrained && longest_side > 0.0 {
        theoretical_max_scale = theoretical_max_scale.min(std::f64::consts::SQRT_2 / longest_side);
    }
    let initial_probe = 0.78 * theoretical_max_scale;
    let mut try_scale = |order: &[usize], scale, goal| {
        try_pack_at_scale(
            &charts,
            &base_rotations,
            order,
            scale,
            &search,
            goal,
            &mut board,
            &mut rotated_scratch,
            &mut dilation_scratch,
        )
    };

    let mut low = initial_probe;
    let mut high = theoretical_max_scale;
    let mut best_scale = 0.02 * theoretical_max_scale;
    let mut best_placements: Vec<PlacedChart> = Vec::new();

    if let Some(coverage) = rules.minimum_coverage {
        let required = (coverage / total_area_2d).sqrt();
        for factor in [1.0, 1.01, 1.025, 1.05] {
            let scale = required * factor;
            let Some(placements) = try_scale(&order, scale, PlacementGoal::Square) else {
                break;
            };
            best_scale = scale;
            best_placements = placements;
        }
        if best_placements.is_empty() {
            return Err("Cleanup would require a smaller layout".into());
        }
    } else if let Some(placements) = try_scale(&order, initial_probe, PlacementGoal::Square) {
        best_scale = initial_probe;
        best_placements = placements;
    } else {
        high = initial_probe;
        low = initial_probe * 0.75;
        // Keep probing down to a single cell when fixed UVs leave a narrow gap.
        let shrink_steps = if search.reserved.is_some() { 18 } else { 10 };
        for _shrink in 0..shrink_steps {
            if let Some(placements) = try_scale(&order, low, PlacementGoal::Square) {
                best_scale = low;
                best_placements = placements;
                break;
            }
            high = low;
            low *= 0.65;
        }
    }

    let binary_steps = if rules.minimum_coverage.is_some() { 0 } else if fast_mode { 5 } else { 7 };
    for _step in 0..binary_steps {
        let mid = 0.5 * (low + high);
        if let Some(placements) = try_scale(&order, mid, PlacementGoal::Square) {
            best_scale = mid;
            best_placements = placements;
            low = mid;
        } else {
            high = mid;
        }
    }

    // Keep both searches independent. Starting the pair trials at Compact's
    // winning scale can skip a denser layout found by Balanced.
    let original_scale = best_scale;

    // Try long thin islands first. Only replace the original layout if
    // the same gutter fits at a larger scale.
    if compact && !best_placements.is_empty() {
        let mut longest_first = order.clone();
        longest_first.sort_by(|&a, &b| extents[b].total_cmp(&extents[a]));
        if longest_first != order {
            let mut upper = theoretical_max_scale;
            for _ in 0..8 {
                let scale = 0.5 * (best_scale + upper);
                if let Some(placements) = try_scale(&longest_first, scale, PlacementGoal::Square) {
                    best_scale = scale;
                    best_placements = placements;
                } else {
                    upper = scale;
                }
            }
        }
    }

    // A mirror pair can be twice as wide as a single island. Favor rotations
    // that leave a smaller bounding rectangle, then try the first open row
    // when the square search left fragmented space. Keep the original layout
    // unless every pair fits at a larger common scale.
    if rules.paired && rules.minimum_coverage.is_none() && !fast_mode && !best_placements.is_empty() {
        let mut goal = PlacementGoal::Area;
        for factor in [1.015, 1.025, 1.045, 1.075, 1.12] {
            let scale = original_scale * factor;
            let mut candidate = try_scale(&order, scale, goal);
            if candidate.is_none() && goal == PlacementGoal::Area {
                goal = PlacementGoal::FirstRowArea;
                candidate = try_scale(&order, scale, goal);
            }
            let Some(placements) = candidate else { break };
            if scale > best_scale {
                best_scale = scale;
                best_placements = placements;
            }
        }
    }

    // No scale fits when there are more charts than the board has room for, or when a chart has
    // no area to size it by. Fall back to one grid cell per chart so the result is still valid.
    if best_placements.len() != charts.len() {
        if constrained {
            return Err("No room for these islands. Free UV space or reduce the margin".into());
        }
        let (grid_scale, grid_placements) =
            grid_fallback_placements(&charts, &base_rotations, &mut rotated_scratch);
        best_scale = grid_scale;
        best_placements = grid_placements;
    }

    let mut placement_by_chart: Vec<Option<&PlacedChart>> = vec![None; charts.len()];
    for placed in &best_placements {
        placement_by_chart[placed.chart_index] = Some(placed);
    }

    let mut out_uvs: Vec<[f64; 2]> = Vec::new();
    let mut out_face_uvs: Vec<[usize; 3]> = vec![[0, 0, 0]; faces.len()];

    for (chart_index, chart) in charts.iter_mut().enumerate() {
        let Some(placed) = placement_by_chart[chart_index] else {
            continue;
        };
        if balance_area {
            crate::parameterize::balance_area(chart);
        }
        let uv_offset = out_uvs.len();
        let cos_a = placed.rotation_rad.cos();
        let sin_a = placed.rotation_rad.sin();

        for &uv_point in &chart.uvs {
            let rot_x = (uv_point[0] * cos_a - uv_point[1] * sin_a) * best_scale;
            let rot_y = (uv_point[0] * sin_a + uv_point[1] * cos_a) * best_scale;
            let packed_u = (rot_x - placed.min_x + placed.offset_u).clamp(0.0, 1.0);
            let packed_v = (rot_y - placed.min_y + placed.offset_v).clamp(0.0, 1.0);
            out_uvs.push([packed_u, packed_v]);
        }

        for (&global_face, local_face) in chart
            .disk
            .global_faces
            .iter()
            .zip(chart.disk.local_faces.iter())
        {
            out_face_uvs[global_face] = [
                uv_offset + local_face[0],
                uv_offset + local_face[1],
                uv_offset + local_face[2],
            ];
        }
    }

    let total_packed_area = total_area_2d * best_scale * best_scale;
    Ok((
        UvOutput {
            positions: positions.to_vec(),
            uvs: out_uvs,
            face_positions: faces.to_vec(),
            face_uvs: out_face_uvs,
        },
        total_packed_area,
    ))
}

/// Lays charts out one per cell of a square grid, all at one shared scale.
///
/// Used only when the search finds no scale that fits. It wastes space but never overlaps and
/// never fails, which matters more for inputs like tens of thousands of loose triangles.
/// The gap between cells is a fixed share of the cell, so `margin_px` is not honored here.
fn grid_fallback_placements(
    charts: &[ParameterizedChart],
    base_rotations: &[f64],
    rotated_scratch: &mut Vec<[f64; 2]>,
) -> (f64, Vec<PlacedChart>) {
    let columns = (charts.len() as f64).sqrt().ceil().max(1.0) as usize;
    let cell_size = 1.0 / columns as f64;
    let cell_padding = 0.1 * cell_size;

    let mut largest_extent = 0.0f64;
    for (chart, &rotation) in charts.iter().zip(base_rotations.iter()) {
        let (min_x, min_y, max_x, max_y) =
            rotate_and_scale_uvs_into(&chart.uvs, rotation, 1.0, rotated_scratch);
        let extent = (max_x - min_x).max(max_y - min_y);
        if extent.is_finite() {
            largest_extent = largest_extent.max(extent);
        }
    }
    let scale = if largest_extent > 1e-12 {
        (cell_size - 2.0 * cell_padding) / largest_extent
    } else {
        1.0
    };

    let mut placements = Vec::with_capacity(charts.len());
    for (chart_index, (chart, &rotation)) in charts.iter().zip(base_rotations.iter()).enumerate() {
        let (min_x, min_y, _, _) =
            rotate_and_scale_uvs_into(&chart.uvs, rotation, scale, rotated_scratch);
        let column = chart_index % columns;
        let row = chart_index / columns;
        placements.push(PlacedChart {
            chart_index,
            rotation_rad: rotation,
            min_x: if min_x.is_finite() { min_x } else { 0.0 },
            min_y: if min_y.is_finite() { min_y } else { 0.0 },
            offset_u: column as f64 * cell_size + cell_padding,
            offset_v: row as f64 * cell_size + cell_padding,
        });
    }
    (scale, placements)
}

const ANGLES_8: [f64; 8] = [
    0.0,
    std::f64::consts::FRAC_PI_4,
    std::f64::consts::FRAC_PI_2,
    3.0 * std::f64::consts::FRAC_PI_4,
    std::f64::consts::PI,
    5.0 * std::f64::consts::FRAC_PI_4,
    3.0 * std::f64::consts::FRAC_PI_2,
    7.0 * std::f64::consts::FRAC_PI_4,
];
const ANGLES_4: [f64; 4] = [
    0.0,
    std::f64::consts::FRAC_PI_2,
    std::f64::consts::PI,
    3.0 * std::f64::consts::FRAC_PI_2,
];
const ANGLES_2: [f64; 2] = [0.0, std::f64::consts::FRAC_PI_2];

fn try_pack_at_scale(
    charts: &[ParameterizedChart],
    base_rotations: &[f64],
    order: &[usize],
    scale: f64,
    search: &Search,
    goal: PlacementGoal,
    board: &mut BoardState,
    rotated_scratch: &mut Vec<[f64; 2]>,
    dilation_scratch: &mut Vec<u64>,
) -> Option<Vec<PlacedChart>> {
    board.reset();
    let half_margin = search.half_margin;
    let fast_mode = search.fast_mode;
    if let Some(reserved) = &search.reserved {
        board.stamp(reserved, 0, 0);
    }
    let mut placements = Vec::with_capacity(charts.len());

    for (rank, &chart_index) in order.iter().enumerate() {
        let chart = &charts[chart_index];
        let base_angle = base_rotations[chart_index];
        let (angle_offsets, first_fit_only): (&[f64], bool) = if search.lock_rotation {
            (&[0.0], rank >= 36)
        } else if fast_mode {
            if rank < 8 {
                (&ANGLES_4, false)
            } else {
                (&ANGLES_2, true)
            }
        } else if rank < 12 {
            (&ANGLES_8, false)
        } else if rank < 36 {
            (&ANGLES_4, false)
        } else {
            (&ANGLES_2, true)
        };

        let tight_pair = goal != PlacementGoal::Square;
        let mut best_choice: Option<Placement> = None;

        for &delta_angle in angle_offsets {
            let rotation = base_angle + delta_angle;
            let (min_x, min_y, max_x, max_y) =
                rotate_and_scale_uvs_into(&chart.uvs, rotation, scale, rotated_scratch);
            let width = ((max_x - min_x) * GRID_SIZE as f64).ceil();
            let height = ((max_y - min_y) * GRID_SIZE as f64).ceil();
            if !(0.0..GRID_SIZE as f64).contains(&width) || !(0.0..GRID_SIZE as f64).contains(&height) {
                continue;
            }
            let height_cells = height as usize + 1;
            let single_width = width as usize + 1;
            // Round the two halves together. Leave enough extra space for
            // conversion of both UV coordinates to single precision.
            let gap = (2 * half_margin) as f64 / GRID_SIZE as f64 + f32::EPSILON as f64;
            let width_cells = if tight_pair {
                ((2.0 * (max_x - min_x) + gap) * GRID_SIZE as f64).ceil() as usize + 1
            } else if search.paired {
                2 * single_width + 2 * half_margin
            } else {
                single_width
            };

            if width_cells + 2 * half_margin > GRID_SIZE || height_cells + 2 * half_margin > GRID_SIZE {
                continue;
            }

            // Even at the origin this rotation cannot beat the current placement.
            let minimum_score = if tight_pair {
                (width_cells + 2 * half_margin) * (height_cells + 2 * half_margin)
            } else {
                (width_cells.max(height_cells) + 2 * half_margin) * 4
            };
            if best_choice.as_ref().is_some_and(|best| minimum_score >= best.cost) {
                continue;
            }

            // Mirror the rotated footprint about a vertical line in the gap.
            // The pair is tested and stamped as a unit. Opposite rotations
            // preserve the reflection even when the packer picks a new angle.
            let separation = if tight_pair {
                max_x - min_x + gap
            } else {
                (single_width + 2 * half_margin) as f64 / GRID_SIZE as f64
            };
            let triangles = chart.disk.local_faces.iter().map(|face| face.map(|i| rotated_scratch[i]));
            let reflected = search.paired.then(|| {
                triangles.clone().map(|triangle| {
                    triangle.map(|[x, y]| [min_x + separation + (max_x - x), y])
                })
            });
            let mask = rasterize_island_bitset(
                triangles.chain(reflected.into_iter().flatten()),
                min_x,
                min_y,
                width_cells,
                height_cells,
                half_margin,
                dilation_scratch,
            );

            let first_row = first_fit_only || goal == PlacementGoal::FirstRowArea;
            if let Some((gx, gy, score)) = find_fit(board, &mask, first_row, fast_mode) {
                let cost = if tight_pair {
                    (gx + mask.width_cells) * (gy + mask.height_cells)
                } else {
                    score
                };
                if best_choice.as_ref().is_none_or(|best| cost < best.cost) {
                    best_choice = Some(Placement {
                        gx, gy, cost, rotation, min_x, min_y, max_x, separation, mask,
                    });
                    if first_fit_only {
                        break;
                    }
                }
            }
        }

        let Some(Placement { gx, gy, rotation, min_x, min_y, max_x, separation, mask, .. }) = best_choice else {
            if search.defer_unplaced {
                continue;
            }
            return None;
        };
        let bucket = size_bucket(mask.width_cells.max(mask.height_cells));
        board.stamp(&mask, gx, gy);
        if bucket < board.size_cursors.len() {
            board.size_cursors[bucket] = gy.saturating_sub(4);
        }

        let offset_u = (gx + half_margin) as f64 / GRID_SIZE as f64;
        let offset_v = (gy + half_margin) as f64 / GRID_SIZE as f64;
        placements.push(PlacedChart {
            chart_index,
            rotation_rad: rotation,
            min_x,
            min_y,
            offset_u,
            offset_v,
        });
        if search.paired {
            placements.push(PlacedChart {
                chart_index: chart_index + 1,
                rotation_rad: -rotation,
                min_x: -max_x,
                min_y,
                offset_u: offset_u + separation,
                offset_v,
            });
        }
    }

    Some(placements)
}

struct Placement {
    gx: usize,
    gy: usize,
    cost: usize,
    rotation: f64,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    separation: f64,
    mask: RasterMask,
}

#[inline]
fn size_bucket(max_dim: usize) -> usize {
    if max_dim <= 8 {
        0
    } else if max_dim <= 16 {
        1
    } else if max_dim <= 32 {
        2
    } else if max_dim <= 64 {
        3
    } else {
        4
    }
}

fn find_fit(
    board: &BoardState,
    mask: &RasterMask,
    first_fit_only: bool,
    fast_mode: bool,
) -> Option<(usize, usize, usize)> {
    let max_x = GRID_SIZE.saturating_sub(mask.width_cells);
    let max_y = GRID_SIZE.saturating_sub(mask.height_cells);
    let max_dim = mask.width_cells.max(mask.height_cells);

    let step = if fast_mode {
        if max_dim > 96 {
            4
        } else if max_dim > 16 {
            2
        } else {
            1
        }
    } else if max_dim > 128 {
        4
    } else if max_dim > 32 {
        2
    } else {
        1
    };

    let bucket = size_bucket(max_dim);
    let start_y = if first_fit_only {
        board.size_cursors[bucket].min(max_y)
    } else {
        0
    };

    if first_fit_only {
        for range in [start_y..=max_y, 0..=start_y.saturating_sub(1)] {
            let mut gy = *range.start();
            let end_y = *range.end();
            while gy <= end_y {
                if board.row_full[gy] {
                    gy += step;
                    continue;
                }
                let probe_row_offset = (gy + mask.probe_y) * WORDS_PER_ROW;
                let mut gx = 0usize;
                while gx <= max_x {
                    let board_x = gx + mask.probe_x;
                    let board_word = board.rows[probe_row_offset + (board_x >> 6)];
                    let shifted = board_word >> (board_x & 63);
                    if (shifted & 1) != 0 {
                        let ones_run = (!shifted).trailing_zeros() as usize;
                        let advance = if step == 1 {
                            ones_run
                        } else {
                            ones_run.div_ceil(step) * step
                        };
                        gx += advance;
                        continue;
                    }
                    let blocked = board.blocked_advance(mask, gx, gy);
                    if blocked == 0 {
                        let score = (gx + mask.width_cells).max(gy + mask.height_cells) * 4 + gy + gx;
                        return Some((gx, gy, score));
                    }
                    gx += blocked.div_ceil(step) * step;
                }
                gy += step;
            }
        }
        return None;
    }

    let mut best: Option<(usize, usize, usize)> = None;
    let mut gy = 0usize;
    while gy <= max_y {
        let min_row_score = (gy + mask.height_cells) * 4 + gy;
        if best.is_some_and(|best_hit| min_row_score >= best_hit.2) {
            break;
        }
        if board.row_full[gy] {
            gy += step;
            continue;
        }
        let probe_row_offset = (gy + mask.probe_y) * WORDS_PER_ROW;
        let mut gx = 0usize;
        while gx <= max_x {
            let score = (gx + mask.width_cells).max(gy + mask.height_cells) * 4 + gy + gx;
            if best.is_some_and(|best_hit| score >= best_hit.2) {
                break;
            }
            let board_x = gx + mask.probe_x;
            let board_word = board.rows[probe_row_offset + (board_x >> 6)];
            let shifted = board_word >> (board_x & 63);
            if (shifted & 1) != 0 {
                let ones_run = (!shifted).trailing_zeros() as usize;
                let advance = if step == 1 {
                    ones_run
                } else {
                    ones_run.div_ceil(step) * step
                };
                gx += advance;
                continue;
            }
            let blocked = board.blocked_advance(mask, gx, gy);
            if blocked == 0 {
                best = Some((gx, gy, score));
                break;
            }
            gx += blocked.div_ceil(step) * step;
        }
        gy += step;
    }

    // Local +-3px polish for large islands placed with coarse stride.
    if let Some((bx, by, mut best_score)) = best {
        if step > 1 {
            let mut best_xy = (bx, by);
            let y_low = by.saturating_sub(3);
            let y_high = (by + 3).min(max_y);
            let x_low = bx.saturating_sub(3);
            let x_high = (bx + 3).min(max_x);
            for gy_fine in y_low..=y_high {
                for gx_fine in x_low..=x_high {
                    let score =
                        (gx_fine + mask.width_cells).max(gy_fine + mask.height_cells) * 4 + gy_fine + gx_fine;
                    if score < best_score && board.fits(mask, gx_fine, gy_fine) {
                        best_score = score;
                        best_xy = (gx_fine, gy_fine);
                    }
                }
            }
            return Some((best_xy.0, best_xy.1, best_score));
        }
    }

    best
}

fn rotate_and_scale_uvs_into(
    uvs: &[[f64; 2]],
    angle: f64,
    scale: f64,
    out: &mut Vec<[f64; 2]>,
) -> (f64, f64, f64, f64) {
    let cos_a = angle.cos();
    let sin_a = angle.sin();
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    out.clear();
    out.reserve(uvs.len());

    for &uv_point in uvs {
        let rot_x = (uv_point[0] * cos_a - uv_point[1] * sin_a) * scale;
        let rot_y = (uv_point[0] * sin_a + uv_point[1] * cos_a) * scale;
        min_x = min_x.min(rot_x);
        min_y = min_y.min(rot_y);
        max_x = max_x.max(rot_x);
        max_y = max_y.max(rot_y);
        out.push([rot_x, rot_y]);
    }
    (min_x, min_y, max_x, max_y)
}

/// Sets cells `first_cell..=last_cell` in a row of 64-bit words.
#[inline]
fn fill_row_span(row_words: &mut [u64], first_cell: usize, last_cell: usize) {
    let first_word = first_cell >> 6;
    let last_word = last_cell >> 6;
    let low_mask = u64::MAX << (first_cell & 63);
    let high_mask = u64::MAX >> (63 - (last_cell & 63));
    if first_word == last_word {
        row_words[first_word] |= low_mask & high_mask;
        return;
    }
    row_words[first_word] |= low_mask;
    for word in &mut row_words[first_word + 1..last_word] {
        *word = u64::MAX;
    }
    row_words[last_word] |= high_mask;
}

fn reserved_mask(
    triangles: &[[[f64; 2]; 3]],
    half_margin: usize,
    scratch: &mut Vec<u64>,
) -> Result<Option<RasterMask>, String> {
    if triangles.is_empty() {
        return Ok(None);
    }
    if triangles.iter().flatten().flatten().any(|value| !value.is_finite() || value.abs() > 1e140) {
        return Err("Pass finite reserved UVs within the supported coordinate range".into());
    }
    // Rasterize the halo outside the tile too. Fixed triangles in an adjacent
    // UDIM can come closer to the border than a movable island can.
    // Ignore blank UV triangles on layers with partially initialized faces.
    let occupied = triangles.iter().copied().filter(|[a, b, c]| {
        (b[0] - a[0]) * (c[1] - a[1]) != (c[0] - a[0]) * (b[1] - a[1])
    });
    let padded = rasterize_island_bitset(occupied, 0.0, 0.0, GRID_SIZE, GRID_SIZE, half_margin, scratch);
    let mut words = Vec::with_capacity(GRID_SIZE * WORDS_PER_ROW);
    for row in half_margin..GRID_SIZE + half_margin {
        for col in 0..WORDS_PER_ROW {
            let i = row * padded.word_stride + col;
            words.push((padded.words[i] >> half_margin) | (padded.words[i+1] << (64-half_margin)));
        }
    }
    let mask = index_mask(words, GRID_SIZE, GRID_SIZE);
    Ok((!mask.non_zero_words.is_empty()).then_some(mask))
}

fn rasterize_island_bitset(
    triangles: impl Iterator<Item = [[f64; 2]; 3]>,
    min_x: f64,
    min_y: f64,
    inner_w: usize,
    inner_h: usize,
    half_margin: usize,
    dilation_scratch: &mut Vec<u64>,
) -> RasterMask {
    let width_cells = inner_w + 2 * half_margin;
    let height_cells = inner_h + 2 * half_margin;
    let word_stride = width_cells.div_ceil(64);
    let total_words = height_cells * word_stride;
    let mut words = vec![0u64; total_words];
    let pad = half_margin as f64;
    let scale = GRID_SIZE as f64;

    for triangle in triangles {
        let [p0, p1, p2] = triangle.map(|[x, y]| {
            [(x - min_x) * scale + pad, (y - min_y) * scale + pad]
        });

        // Intersect each edge with every horizontal strip it touches. Its two
        // clipped endpoints bound the covered columns even for subpixel slivers.
        let first_row = p0[1].min(p1[1]).min(p2[1]).floor() as usize;
        let last_row = (p0[1].max(p1[1]).max(p2[1]).floor() as usize).min(height_cells - 1);
        let edges = [(p0, p1), (p1, p2), (p2, p0)].map(|(start, end)| {
            let (low, high) = if start[1] <= end[1] { (start, end) } else { (end, start) };
            let height = high[1] - low[1];
            let slope = if height > 0.0 { (high[0] - low[0]) / height } else { 0.0 };
            (low, high, slope)
        });
        for row in first_row..=last_row {
            let bottom = row as f64;
            let top = bottom + 1.0;
            let mut left = f64::INFINITY;
            let mut right = f64::NEG_INFINITY;
            for (low, high, slope) in edges {
                if high[1] < bottom || low[1] > top {
                    continue;
                }
                let start = if low[1] >= bottom { low[0] } else { low[0] + (bottom - low[1]) * slope };
                let end = if high[1] <= top { high[0] } else { low[0] + (top - low[1]) * slope };
                left = left.min(start.min(end));
                right = right.max(start.max(end));
            }
            if left <= right && left < width_cells as f64 && right >= 0.0 {
                let first = (left.floor() as usize).min(width_cells - 1);
                let last = (right.floor() as usize).min(width_cells - 1);
                fill_row_span(&mut words[row * word_stride..], first, last);
            }
        }
    }

    // Exact 64-bit bitwise Chebyshev dilation of radius `half_margin`: horizontal then vertical passes.
    let rem_bits = width_cells & 63;
    let last_word_mask = if rem_bits == 0 {
        u64::MAX
    } else {
        (1u64 << rem_bits) - 1
    };

    for _step in 0..half_margin {
        for row in 0..height_cells {
            let row_off = row * word_stride;
            let mut prev_carry = 0u64;
            for word_col in 0..word_stride {
                let current_word = words[row_off + word_col];
                let next_borrow = if word_col + 1 < word_stride {
                    (words[row_off + word_col + 1] & 1) << 63
                } else {
                    0
                };
                let dilated = current_word
                    | (current_word << 1)
                    | (current_word >> 1)
                    | prev_carry
                    | next_borrow;
                prev_carry = current_word >> 63;
                words[row_off + word_col] = if word_col + 1 == word_stride {
                    dilated & last_word_mask
                } else {
                    dilated
                };
            }
        }
    }

    dilation_scratch.resize(total_words, 0u64);
    for _step in 0..half_margin {
        dilation_scratch[..total_words].copy_from_slice(&words);
        for row in 0..height_cells {
            let row_off = row * word_stride;
            for word_col in 0..word_stride {
                let mut combined = dilation_scratch[row_off + word_col];
                if row > 0 {
                    combined |= dilation_scratch[(row - 1) * word_stride + word_col];
                }
                if row + 1 < height_cells {
                    combined |= dilation_scratch[(row + 1) * word_stride + word_col];
                }
                words[row_off + word_col] = combined;
            }
        }
    }

    index_mask(words, width_cells, height_cells)
}

fn index_mask(words: Vec<u64>, width_cells: usize, height_cells: usize) -> RasterMask {
    let word_stride = width_cells.div_ceil(64);
    let mut row_counts = Vec::with_capacity(height_cells);
    let mut probe_x = 0usize;
    let mut probe_y = 0usize;
    let mut best_row_pop = 0u32;

    for row in 0..height_cells {
        let row_off = row * word_stride;
        let mut row_pop = 0u32;
        for word_col in 0..word_stride {
            row_pop += words[row_off + word_col].count_ones();
        }
        if row_pop > best_row_pop {
            best_row_pop = row_pop;
            probe_y = row;
            for word_col in 0..word_stride {
                let word = words[row_off + word_col];
                if word != 0 {
                    probe_x = word_col * 64 + word.trailing_zeros() as usize;
                    break;
                }
            }
        }
        if row_pop > 0 {
            row_counts.push((row, row_pop));
        }
    }

    // A shallow collision often touches only the tip of a rotated island.
    // Probe both extreme rows before scanning the dense interior.
    if row_counts.len() > 2 {
        let last = row_counts.len() - 1;
        row_counts.swap(1, last);
        row_counts[2..].sort_unstable_by(|left, right| right.1.cmp(&left.1));
    }
    let mut non_zero_words = Vec::with_capacity(row_counts.len() * word_stride);
    for (row, _) in row_counts {
        let row_off = row * word_stride;
        for word_col in 0..word_stride {
            let word = words[row_off + word_col];
            if word != 0 {
                non_zero_words.push((row, word_col, word));
            }
        }
    }

    RasterMask {
        width_cells,
        height_cells,
        words,
        word_stride,
        non_zero_words,
        probe_x,
        probe_y,
    }
}

pub fn min_area_box_stats(uvs: &[[f64; 2]]) -> (f64, f64, f64) {
    if uvs.len() < 3 {
        return (0.0, 0.0, 0.0);
    }
    let hull = convex_hull_2d(uvs);
    if hull.len() < 3 {
        return (0.0, 0.0, 0.0);
    }
    let mut best_angle = 0.0f64;
    let mut best_area = f64::INFINITY;
    let mut best_w = 0.0f64;
    let mut best_h = 0.0f64;

    for vertex_index in 0..hull.len() {
        let point_a = hull[vertex_index];
        let point_b = hull[(vertex_index + 1) % hull.len()];
        let delta_x = point_b[0] - point_a[0];
        let delta_y = point_b[1] - point_a[1];
        if delta_x * delta_x + delta_y * delta_y <= 1e-16 {
            continue;
        }
        let angle = -delta_y.atan2(delta_x);
        let cos_a = angle.cos();
        let sin_a = angle.sin();
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for &point in &hull {
            let rot_x = point[0] * cos_a - point[1] * sin_a;
            let rot_y = point[0] * sin_a + point[1] * cos_a;
            min_x = min_x.min(rot_x);
            min_y = min_y.min(rot_y);
            max_x = max_x.max(rot_x);
            max_y = max_y.max(rot_y);
        }
        let width = max_x - min_x;
        let height = max_y - min_y;
        let area = width * height;
        if area < best_area {
            best_area = area;
            best_angle = angle;
            best_w = width;
            best_h = height;
        }
    }
    (best_angle, best_w, best_h)
}

fn convex_hull_2d(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut sorted = points.to_vec();
    sorted.sort_by(|left_point, right_point| {
        left_point[0]
            .partial_cmp(&right_point[0])
            .unwrap_or(Ordering::Equal)
            .then_with(|| left_point[1].partial_cmp(&right_point[1]).unwrap_or(Ordering::Equal))
    });
    sorted.dedup_by(|left_point, right_point| {
        (left_point[0] - right_point[0]).abs() < 1e-12
            && (left_point[1] - right_point[1]).abs() < 1e-12
    });
    if sorted.len() < 3 {
        return sorted;
    }

    let cross2 = |origin: [f64; 2], point_a: [f64; 2], point_b: [f64; 2]| -> f64 {
        (point_a[0] - origin[0]) * (point_b[1] - origin[1])
            - (point_a[1] - origin[1]) * (point_b[0] - origin[0])
    };

    let mut lower = Vec::new();
    for &point in &sorted {
        while lower.len() >= 2 && cross2(lower[lower.len() - 2], lower[lower.len() - 1], point) <= 0.0
        {
            lower.pop();
        }
        lower.push(point);
    }

    let mut upper = Vec::new();
    for &point in sorted.iter().rev() {
        while upper.len() >= 2 && cross2(upper[upper.len() - 2], upper[upper.len() - 1], point) <= 0.0
        {
            upper.pop();
        }
        upper.push(point);
    }

    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

#[cfg(test)]
mod tests;
