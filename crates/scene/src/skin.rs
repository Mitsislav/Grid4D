//! Skins (`docs/reference/deformer-skin.md`): the Weights tag of a mesh says
//! which objects carry its points and how much, and where they were when it
//! was bound; the Skin deformer moves the points by it.

use std::sync::{Arc, OnceLock};

use glam::{Mat4, Vec3};
use grid4d_geom::{chunked::Chunked, skin::Table, skin_paint::Shares};

use crate::NodeId;

/// One object that carries a mesh's points.
#[derive(Clone, Debug, PartialEq)]
pub struct Influence {
    /// `None`: the file or the merge it came from no longer had it.
    pub object: Option<NodeId>,
    /// From the mesh's space into the object's when the mesh was bound.
    pub bind: Mat4,
    /// Its weight by point (0 – 1; missing ones are 0).
    pub weights: Chunked<f32>,
    /// Painting and the commands for weights leave its own alone.
    pub locked: bool,
}

impl Influence {
    /// The matrix from a mesh's space (at `mesh`) into that of a joint (at
    /// `joint`), both given in the world; `None` when the joint has no size
    /// (nothing could be carried by it).
    #[must_use]
    pub fn bind_of(joint: Mat4, mesh: Mat4) -> Option<Mat4> {
        // In double precision: far from the origin two large shifts cancel.
        let bind = (joint.as_dmat4().inverse() * mesh.as_dmat4()).as_mat4();
        let straight = Mat4::from_cols(
            bind.x_axis.truncate().extend(0.0),
            bind.y_axis.truncate().extend(0.0),
            bind.z_axis.truncate().extend(0.0),
            bind.w_axis.truncate().extend(1.0),
        );
        straight.is_finite().then_some(straight)
    }

    /// Where the object was when the mesh was bound, in the mesh's space;
    /// `None`: it is missing.
    #[must_use]
    pub fn place(&self) -> Option<Vec3> {
        self.object?;
        let place = self.bind.inverse().w_axis.truncate();
        place.is_finite().then_some(place)
    }
}

/// A Weights tag's contents.
#[derive(Clone, Debug, Default)]
pub struct Weights {
    influences: Vec<Influence>,
    /// The same by point, packed; made when first needed and shared by every
    /// copy of the tag.
    table: OnceLock<Arc<Table>>,
    /// How many points each one carries at all; made when first shown.
    counts: OnceLock<Arc<[usize]>>,
}

impl PartialEq for Weights {
    fn eq(&self, other: &Self) -> bool {
        self.influences == other.influences
    }
}

impl Weights {
    /// More joints than any skeleton has.
    pub const MAX_INFLUENCES: usize = 4096;

    #[must_use]
    pub fn new(influences: Vec<Influence>) -> Self {
        Self {
            influences,
            ..Self::default()
        }
    }

    /// The same joints with the weights of `shares`, whose table is known
    /// already.
    #[must_use]
    pub fn with_shares(&self, shares: &Shares) -> Self {
        let influences = self.influences.iter().zip(shares.columns());
        let influences = influences.map(|(i, weights)| Influence {
            weights: weights.clone(),
            ..*i
        });
        Self {
            influences: influences.collect(),
            table: Arc::clone(shares.table()).into(),
            counts: OnceLock::new(),
        }
    }

    /// The same weights with those joints locked that `locked` names.
    #[must_use]
    pub fn with_locks(&self, locked: impl Fn(usize) -> bool) -> Self {
        let mut out = self.clone();
        for (i, influence) in out.influences.iter_mut().enumerate() {
            influence.locked = locked(i);
        }
        out
    }

    /// The weights ready to be changed, for a mesh of `points` points.
    #[must_use]
    pub fn shares(&self, points: usize) -> Shares {
        let locked = self.influences.iter().enumerate().filter(|(_, i)| i.locked);
        let columns = self.influences.iter().map(|i| i.weights.clone()).collect();
        Shares::new(points, columns, self.table(), locked.map(|(i, _)| i).collect())
    }

    #[must_use]
    pub fn influences(&self) -> &[Influence] {
        &self.influences
    }

    /// To change them: what was made from them is forgotten.
    pub fn influences_mut(&mut self) -> &mut Vec<Influence> {
        self.table = OnceLock::new();
        self.counts = OnceLock::new();
        &mut self.influences
    }

    /// Every point's joints and their shares.
    #[must_use]
    pub fn table(&self) -> &Arc<Table> {
        self.table.get_or_init(|| {
            let weights: Vec<_> = self.influences.iter().map(|i| &i.weights).collect();
            let points = weights.iter().map(|w| w.len()).max().unwrap_or(0);
            Arc::new(Table::new(points, &weights))
        })
    }

    /// How many points `influence` carries at all.
    #[must_use]
    pub fn points_of(&self, influence: usize) -> usize {
        let counts = self.counts.get_or_init(|| {
            let mut counts = vec![0; self.influences.len()];
            for share in self.table().shares() {
                if let Some(count) = counts.get_mut(usize::try_from(share.joint).unwrap_or(usize::MAX)) {
                    *count += 1;
                }
            }
            counts.into()
        });
        counts.get(influence).copied().unwrap_or(0)
    }

    /// The same with every link through `map` (`None`: the object is gone; its
    /// weights stay, as those of a missing joint).
    #[must_use]
    pub fn relinked(&self, map: impl Fn(NodeId) -> Option<NodeId>) -> Self {
        let mut out = self.clone();
        for influence in &mut out.influences {
            influence.object = influence.object.and_then(&map);
        }
        out
    }
}

/// A Skin deformer's settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Skin {
    pub method: grid4d_geom::skin::Method,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bind_matrix_leads_from_the_mesh_into_the_joint() {
        use glam::{Quat, Vec3};
        let joint = Mat4::from_rotation_translation(Quat::from_rotation_y(1.0), Vec3::new(5e5, 2.0, 3.0));
        let mesh = Mat4::from_scale_rotation_translation(Vec3::splat(2.0), Quat::from_rotation_x(0.4), Vec3::X * 5e5);
        let bind = Influence::bind_of(joint, mesh).unwrap();
        let point = Vec3::new(1.0, 2.0, 3.0);
        let there = joint.transform_point3(bind.transform_point3(point));
        assert!(there.abs_diff_eq(mesh.transform_point3(point), 0.1));
        assert_eq!(bind.row(3), glam::Vec4::W);
        assert_eq!(Influence::bind_of(Mat4::from_scale(Vec3::ZERO), mesh), None);
    }

    #[test]
    fn a_change_of_the_weights_forgets_what_was_made_from_them() {
        let influence = |weights: &[f32]| Influence {
            object: None,
            bind: Mat4::IDENTITY,
            weights: weights.into(),
            locked: false,
        };
        let mut weights = Weights::new(vec![influence(&[1.0, 0.5, 0.0]), influence(&[0.0, 0.5])]);
        assert_eq!(weights.table().point_count(), 3);
        assert_eq!(weights.table().of(1).len(), 2);
        assert_eq!(
            (weights.points_of(0), weights.points_of(1), weights.points_of(9)),
            (2, 1, 0)
        );
        let copy = weights.clone();
        assert!(Arc::ptr_eq(copy.table(), weights.table()), "copies share it");
        weights.influences_mut().remove(1);
        assert_eq!(weights.table().of(1).len(), 1);
        assert_ne!(copy, weights);
        assert!(Weights::default().table().of(0).is_empty());
    }
}
