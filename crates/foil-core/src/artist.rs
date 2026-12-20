use crate::mesh::PreparedMesh;

/// The default preserves the original unwrap. The other presets favor one
/// objective while keeping the user's seams and polygon boundaries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UnwrapPreset {
    #[default]
    Balanced,
    FewerIslands,
    LowStretch,
    Compact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "x" => Some(Self::X),
            "y" => Some(Self::Y),
            "z" => Some(Self::Z),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ArtistOptions {
    pub preset: UnwrapPreset,
    /// Reflect across the bounding box midpoint on this axis.
    pub symmetry: Option<Axis>,
    /// Outward viewing direction in object space.
    pub front: Option<Front>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Front {
    Positive(Axis),
    Negative(Axis),
}

impl ArtistOptions {
    pub fn from_names(preset: &str, symmetry: &str, front: &str) -> Result<Self, String> {
        let preset = match preset {
            "balanced" => UnwrapPreset::Balanced,
            "fewer-islands" => UnwrapPreset::FewerIslands,
            "low-stretch" => UnwrapPreset::LowStretch,
            "compact" => UnwrapPreset::Compact,
            _ => {
                return Err(
                    "Choose balanced, fewer-islands, low-stretch or compact for preset".into(),
                )
            }
        };
        let symmetry = match symmetry {
            "off" => None,
            axis => Some(Axis::parse(axis).ok_or("Choose off, x, y or z for symmetry")?),
        };
        let front = match front {
            "auto" => None,
            name => {
                let axis = Axis::parse(name.strip_prefix('-').unwrap_or(name))
                    .ok_or("Choose auto, x, -x, y, -y, z or -z for front")?;
                Some(if name.starts_with('-') {
                    Front::Negative(axis)
                } else {
                    Front::Positive(axis)
                })
            }
        };
        Ok(Self {
            preset,
            symmetry,
            front,
        })
    }
}

pub(crate) fn protect_front(mesh: &PreparedMesh, costs: &mut [f64], front: Front) {
    let (axis, sign) = match front {
        Front::Positive(axis) => (axis as usize, 1.0),
        Front::Negative(axis) => (axis as usize, -1.0),
    };
    for (edge, cost) in mesh.edges.iter().zip(costs) {
        if edge.is_locked_interior || edge.is_forced_seam || edge.is_boundary {
            continue;
        }
        // Keep cuts out of smooth, front-facing regions. Existing ray visibility
        // still discounts occluded edges, and concave folds offer a cheaper path.
        let facing = (sign * edge.normal[axis]).clamp(0.0, 1.0);
        let depth = (sign * edge.midpoint[axis]).clamp(-1.0, 1.0);
        let fold = if edge.signed_dihedral_deg < -12.0 {
            0.5
        } else {
            1.0
        };
        *cost *= fold * (1.0 + 4.0 * facing * facing + 0.75 * depth);
    }
}
