//! A Fracture's pieces (step 18.7, `docs/reference/mograph-fracture.md`):
//! its children, their connected parts, or Voronoi cells cut from them,
//! each moved so its bounds' centre is its origin.

use glam::Vec3;
use grid4d_geom::{PolyMesh, fracture};
use grid4d_scene::{Fracture, FractureMode, MeshHandle};

use crate::generator::{Input, merged_operands};

/// `mesh` moved by `-pivot`.
fn about(mut mesh: PolyMesh, pivot: Vec3) -> MeshHandle {
    for p in mesh.points_mut() {
        *p -= pivot;
    }
    MeshHandle::new(mesh)
}

/// The centre of the bounds of `meshes` together.
fn centre(meshes: &[&PolyMesh]) -> Option<Vec3> {
    let mut bounds: Option<(Vec3, Vec3)> = None;
    for (lo, hi) in meshes.iter().filter_map(|m| m.bounds()) {
        bounds = Some(bounds.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
    }
    bounds.map(|(lo, hi)| (lo + hi) * 0.5)
}

/// The pieces of a Fracture with `settings` from its gathered `inputs`:
/// each piece's mesh about its pivot and pivot, and its inner faces (cells).
/// `centres`: the cells' centres from a Source object (empty: at random).
pub(crate) fn pieces(
    settings: &Fracture,
    inputs: &[Input],
    centres: &[Vec3],
) -> (Vec<(MeshHandle, Vec3)>, Vec<Option<MeshHandle>>) {
    let operands: Vec<PolyMesh> = merged_operands(inputs)
        .into_iter()
        .filter(|m| m.face_count() > 0)
        .collect();
    let (mut pieces, mut inner) = (Vec::new(), Vec::new());
    let mut push = |outer: PolyMesh, cut: Option<PolyMesh>| {
        let Some(pivot) = centre(&[&outer].into_iter().chain(cut.as_ref()).collect::<Vec<_>>()) else {
            return;
        };
        pieces.push((about(outer, pivot), pivot));
        inner.push(cut.filter(|m| m.face_count() > 0).map(|m| about(m, pivot)));
    };
    match settings.mode {
        FractureMode::Children => {
            for mesh in operands {
                push(mesh, None);
            }
        }
        FractureMode::ConnectedParts => {
            for mesh in &operands {
                for part in fracture::connected_parts(mesh) {
                    push(part, None);
                }
            }
        }
        FractureMode::Cells => {
            let Some(pivot) = centre(&operands.iter().collect::<Vec<_>>()) else {
                return (pieces, inner);
            };
            let (mut lo, mut hi) = (pivot, pivot);
            for (a, b) in operands.iter().filter_map(PolyMesh::bounds) {
                (lo, hi) = (lo.min(a), hi.max(b));
            }
            let random;
            let centres = if centres.is_empty() {
                let count = usize::try_from(settings.count).unwrap_or(0);
                random = fracture::random_centres(lo, hi, count, settings.seed);
                &random
            } else {
                centres
            };
            let margin = Vec3::splat(1.0);
            for cell in fracture::voronoi_cells(centres, lo - margin, hi + margin, settings.gap)
                .iter()
                .flatten()
            {
                for mesh in &operands {
                    if let Some(piece) = fracture::cut(mesh, cell) {
                        push(piece.outer, Some(piece.inner));
                    }
                }
            }
        }
    }
    (pieces, inner)
}
