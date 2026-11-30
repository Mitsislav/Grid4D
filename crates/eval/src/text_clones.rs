//! Text Clones' pieces (step 18.6, `docs/reference/mograph-matrix-text.md`):
//! the text's letters grouped into letters, words, lines or one piece, each
//! extruded like an Extrude of the same Text and moved so its pivot — the
//! bottom centre of its outline — is its origin. Built only when the
//! object's settings change.

use glam::Vec3;
use grid4d_geom::{
    spline::{Segment, Spline},
    surface,
};
use grid4d_scene::{MeshHandle, NodeId, TextClones, TextPieces};

use crate::Drawable;

/// What an object's pieces were made from: they are made again when it
/// changes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PieceKey {
    Text(TextClones),
    /// A Fracture's settings, its gathered children and its cells' centres.
    Fracture(grid4d_scene::Fracture, Vec<crate::generator::Input>, Vec<Vec3>),
}

/// One object's pieces (a Text Clones', a Fracture's), kept while what they
/// were made from stays the same.
#[derive(Clone, Debug)]
pub(crate) struct TextMeshes {
    key: PieceKey,
    /// Each piece's mesh (about its pivot) and pivot, in order.
    pub(crate) pieces: Vec<(MeshHandle, Vec3)>,
    /// A Fracture's cell pieces' inner faces (about the same pivot), by piece.
    pub(crate) inner: Vec<Option<MeshHandle>>,
    /// How the pieces are drawn (the key filled in per piece), and their
    /// inner faces.
    pub(crate) template: Option<Drawable>,
    pub(crate) inner_template: Option<Drawable>,
    pub(crate) seen: u64,
}

/// `id`'s pieces for `key`, made by `make` only when the key changed.
pub(crate) fn piece_meshes(
    cache: &mut std::collections::HashMap<NodeId, TextMeshes>,
    id: NodeId,
    key: PieceKey,
    revision: u64,
    make: impl FnOnce(&PieceKey) -> (Vec<(MeshHandle, Vec3)>, Vec<Option<MeshHandle>>),
) -> &mut TextMeshes {
    use std::collections::hash_map::Entry;
    let entry = match cache.entry(id) {
        Entry::Occupied(occupied) => {
            let entry = occupied.into_mut();
            if entry.key != key {
                (entry.pieces, entry.inner) = make(&key);
                entry.key = key;
            }
            entry
        }
        Entry::Vacant(vacant) => {
            let (pieces, inner) = make(&key);
            vacant.insert(TextMeshes {
                key,
                pieces,
                inner,
                template: None,
                inner_template: None,
                seen: revision,
            })
        }
    };
    entry.seen = revision;
    entry
}

/// `id`'s pieces for `clones`, made again only when the settings changed.
pub(crate) fn text_meshes<'a>(
    cache: &'a mut std::collections::HashMap<NodeId, TextMeshes>,
    id: NodeId,
    clones: &TextClones,
    revision: u64,
) -> &'a mut TextMeshes {
    piece_meshes(cache, id, PieceKey::Text(clones.clone()), revision, |key| match key {
        PieceKey::Text(clones) => (pieces(clones), Vec::new()),
        PieceKey::Fracture(..) => (Vec::new(), Vec::new()),
    })
}

/// The contours `range` of `spline` as a spline of their own.
fn sub_spline(spline: &Spline, range: std::ops::Range<usize>) -> Spline {
    let count = |segments: &[Segment]| segments.iter().map(|s| s.count as usize).sum::<usize>();
    let start = count(spline.segments.get(..range.start).unwrap_or(&[]));
    let segments = spline.segments.get(range).unwrap_or(&[]).to_vec();
    let end = (start + count(&segments)).min(spline.points.len());
    Spline {
        kind: spline.kind,
        points: spline.points.get(start..end).unwrap_or(&[]).to_vec(),
        tangents: spline.tangents.get(start..end).unwrap_or(&[]).to_vec(),
        segments,
    }
}

/// The pieces of `clones`: each piece's mesh about its pivot, and the pivot.
#[must_use]
pub fn pieces(clones: &TextClones) -> Vec<(MeshHandle, Vec3)> {
    let (spline, letters) = grid4d_text::text_letters(&clones.text);
    let group = |index: usize, letter: &grid4d_text::Letter| match clones.pieces {
        TextPieces::Letters => index,
        TextPieces::Words => letter.word,
        TextPieces::Lines => letter.line,
        TextPieces::All => 0,
    };
    let mut out = Vec::new();
    let mut start = 0;
    while start < letters.len() {
        let key = group(start, &letters[start]);
        let mut end = start + 1;
        while end < letters.len() && group(end, &letters[end]) == key {
            end += 1;
        }
        let range = letters[start].segments.start..letters[end - 1].segments.end;
        start = end;
        let mut outline = sub_spline(&spline, range).sample(clones.text.interpolation);
        let Some((min, max)) = outline.bounds() else { continue };
        let pivot = Vec3::new((min.x + max.x) * 0.5, min.y, (min.z + max.z) * 0.5);
        for point in &mut outline.points {
            *point -= pivot;
        }
        let mesh = surface::extrude(&outline, &clones.extrusion);
        if mesh.face_count() > 0 {
            out.push((MeshHandle::new(mesh), pivot));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use grid4d_geom::spline::Text;

    use super::*;

    fn clones(text: &str, pieces: TextPieces) -> TextClones {
        TextClones {
            text: Text {
                text: text.into(),
                ..TextClones::default().text
            },
            pieces,
            ..TextClones::default()
        }
    }

    #[test]
    fn letters_words_lines_and_all() {
        assert_eq!(
            pieces(&clones("AB C", TextPieces::Letters)).len(),
            3,
            "a space makes none"
        );
        assert_eq!(pieces(&clones("AB C", TextPieces::Words)).len(), 2);
        assert_eq!(pieces(&clones("AB C\nD", TextPieces::Lines)).len(), 2);
        assert_eq!(pieces(&clones("AB C\nD", TextPieces::All)).len(), 1);
        assert!(pieces(&clones(" ", TextPieces::Letters)).is_empty());
    }

    #[test]
    fn a_piece_matches_the_extruded_letter_about_its_pivot() {
        let settings = clones("AB", TextPieces::Letters);
        let made = pieces(&settings);
        // The B alone, extruded as an Extrude of a Text "B" would be, moved
        // by B's pivot: the same points.
        let (spline, letters) = grid4d_text::text_letters(&settings.text);
        let outline = sub_spline(&spline, letters[1].segments.clone()).sample(settings.text.interpolation);
        let whole = surface::extrude(&outline, &settings.extrusion);
        let (mesh, pivot) = &made[1];
        assert_eq!(mesh.mesh().point_count(), whole.point_count());
        for (a, b) in mesh.mesh().points().iter().zip(whole.points()) {
            assert!((*a + *pivot).abs_diff_eq(*b, 1e-3), "{a} + {pivot} vs {b}");
        }
        let (min, max) = mesh.bounds().map(|b| (b.min, b.max)).unwrap();
        assert!(
            min.y.abs() < 1e-3 && (min.x + max.x).abs() < 1e-3,
            "pivot at the bottom centre"
        );
        assert!(made[1].1.x > made[0].1.x, "B after A");
    }
}
