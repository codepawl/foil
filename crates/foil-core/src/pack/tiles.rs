//! Keep one scale for the whole atlas. A failed placement on one board may
//! still fit on a later board. Smaller islands can fill the remaining holes.
use super::*;

fn tile_origin(id: usize) -> [f64; 2] {
    [((id - 1001) % 10) as f64, ((id - 1001) / 10) as f64]
}

pub(crate) fn place_tiles(
    charts: &mut [ParameterizedChart],
    config: &UnwrapConfig,
    rules: &PackRules<'_>,
    first: usize,
    count: usize,
    exact: bool,
) -> Result<(), String> {
    if charts.is_empty() {
        return Ok(());
    }
    let half_margin = (config.margin_px * GRID_SIZE)
        .div_ceil(config.resolution * 2)
        .max(1);
    if half_margin > 32 {
        return Err("Reduce the margin to at most 1/16 of the texture resolution".into());
    }
    let halo = half_margin as f64 / GRID_SIZE as f64;
    let mut scratch = Vec::new();
    let mut searches = Vec::new();
    for tile in first..first + count {
        let [u, v] = tile_origin(tile);
        let reserved: Vec<_> = rules
            .reserved
            .iter()
            .filter(|t| {
                !t.iter().all(|point| point[0] < u - halo)
                    && !t.iter().all(|point| point[0] > u + 1.0 + halo)
                    && !t.iter().all(|point| point[1] < v - halo)
                    && !t.iter().all(|point| point[1] > v + 1.0 + halo)
            })
            .map(|t| t.map(|[x, y]| [x - u, y - v]))
            .collect();
        searches.push(Search {
            defer_unplaced: tile + 1 < first + count,
            lock_rotation: rules.lock_rotation,
            paired: false,
            reserved: reserved_mask(&reserved, half_margin, &mut scratch)?,
            half_margin,
            fast_mode: false,
        });
    }
    let mut order: Vec<_> = (0..charts.len()).collect();
    order.sort_by(|&a, &b| charts[b].area_3d.total_cmp(&charts[a].area_3d));
    let mut angles = Vec::new();
    let mut longest = 0.0_f64;
    for chart in charts.iter() {
        let (angle, width, height) = min_area_box_stats(&chart.uvs);
        longest = longest.max(width).max(height);
        angles.push(if rules.lock_rotation { 0.0 } else { angle });
    }
    let mut board = BoardState::new();
    let mut rotated = Vec::new();
    let mut trial = |scale| {
        let mut pending = order.clone();
        let mut placed = vec![false; charts.len()];
        let mut result = Vec::with_capacity(charts.len());
        for (index, search) in searches.iter().enumerate() {
            let entries = try_pack_at_scale(
                charts,
                &angles,
                &pending,
                scale,
                search,
                PlacementGoal::Square,
                &mut board,
                &mut rotated,
                &mut scratch,
            )?;
            let [u, v] = tile_origin(first + index);
            for mut entry in entries {
                placed[entry.chart_index] = true;
                entry.offset_u += u;
                entry.offset_v += v;
                result.push(entry);
            }
            if result.len() == charts.len() {
                return Some(result);
            }
            pending.retain(|&i| !placed[i]);
        }
        None
    };
    let (scale, placements) = if exact {
        (
            1.0,
            trial(1.0).ok_or(
                "Cannot fit this density. Lower px/m, increase resolution or allow more UDIM tiles",
            )?,
        )
    } else {
        let area = charts.iter().map(|chart| chart.area_3d).sum::<f64>();
        let mut high = (count as f64 / area)
            .sqrt()
            .min(std::f64::consts::SQRT_2 / longest);
        let mut low = 0.0;
        let mut best = None;
        for _ in 0..20 {
            let scale = (low + high) / 2.0;
            if let Some(result) = trial(scale) {
                low = scale;
                best = Some(result);
            } else {
                high = scale;
            }
            if low > 0.0 && high - low < low * 0.003 {
                break;
            }
        }
        (
            low,
            best.ok_or("No room for these islands. Free space or allow more UV tiles")?,
        )
    };
    for placement in placements {
        let (sine, cosine) = placement.rotation_rad.sin_cos();
        for uv in &mut charts[placement.chart_index].uvs {
            let [x, y] = *uv;
            *uv = [
                (x * cosine - y * sine) * scale - placement.min_x + placement.offset_u,
                (x * sine + y * cosine) * scale - placement.min_y + placement.offset_v,
            ];
        }
    }
    Ok(())
}
