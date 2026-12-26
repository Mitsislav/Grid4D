//! Objects whose surface differs from point to point, as rows for
//! [`crate::pack`]: their layers, the layers' materials with their pictures,
//! and what triangles' corners have for them. Everything lies in one table
//! and is found by row numbers; `path.wgsl` mirrors it.
//!
//! | What | Rows | |
//! |------|------|-|
//! | A layer | 2 | its material's row, its [`EVERYWHERE`] flag and the channels with a picture (a bit each), the rows of its triangles' coordinates and of its camera; the rows of its triangles' tangents and colours |
//! | A camera | 6 | eye, [`PARALLEL`]; right; up; forward; the tag's turn and tiling; its offset, the width and the height the camera sees at distance 1 (halved; in all if parallel) |
//! | A material | [`MATERIAL_ROWS`] | the surface as an object has it (3 rows); the coat's roughness, opacity, threshold, emission strength; normal strength, bump height; the colour light takes inside, how much goes inside; how far it gets there, whether that colour is its own (0: the surface's); then 3 per channel |
//! | A channel's slot | 3 | tiling, offset; range, strength, the picture's channel; the picture's first word, width, height, kind |
//! | Per triangle | 2, 3, 3 | the corners' coordinates (two to a row), tangents, colours |
//!
//! What surrounds the scene ([`crate::environment`]) and the way of a camera
//! that moves ([`crate::pack`]) lie in the same table. What the corners have
//! lies behind all of it: a changed material leaves it as it was.

use std::{collections::HashMap, ops::Range, sync::Arc};

use glam::{Affine2, Vec2, Vec4};
use grid4d_scene::Channel;

use crate::{
    CameraProjection, Picture, RenderCamera, RenderScene, Texels,
    channels::Channels,
    pack::{NONE, OPAQUE, PARTLY, Packed, Row, SOLID, count, row, row_f, surface_rows},
    scene::{Coords, Layer, Object, Surface},
};

/// A layer's flag, above its channels' bits: it is there everywhere.
pub const EVERYWHERE: u32 = 1 << 31;
/// A camera without perspective.
pub const PARALLEL: u32 = 1;
/// The rows of a material before its channels' slots.
pub const VALUE_ROWS: usize = 7;
/// The rows of a material.
pub const MATERIAL_ROWS: usize = VALUE_ROWS + 3 * Channel::ALL.len();

/// How a picture's texels are stored: 4 bytes with the colour as sRGB, 4 bytes
/// read as they are, 4 half floats in two words.
pub const SRGB: u32 = 0;
pub const LINEAR: u32 = 1;
pub const HALF: u32 = 2;
/// Added to the kind: every texel is grey.
pub const GREY: u32 = 4;

/// What an object looks like.
pub(crate) struct Look {
    /// The surface it has all over (`None`: it is cut out, or has layers).
    pub surface: Option<Surface>,
    /// [`SOLID`], [`OPAQUE`], [`PARTLY`].
    pub flags: u32,
    /// The row of its top layer and how many there are; 0: the same all over.
    pub layers: (u32, u32),
}

/// Something triangles' corners have for a layer: where it starts among the
/// scene's of its kind, and for how many triangles it goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CornerData {
    Coordinates(usize, usize),
    Tangents(usize, usize),
    Colours(usize, usize),
}

impl CornerData {
    /// How many rows it takes.
    const fn rows(self) -> usize {
        match self {
            Self::Coordinates(_, triangles) => triangles * 2,
            Self::Tangents(_, triangles) | Self::Colours(_, triangles) => triangles * 3,
        }
    }

    fn pack(self, scene: &RenderScene, rows: &mut Vec<Row>) {
        let (uvs, tangents, colours) = scene.corner_tables();
        let (Self::Coordinates(start, triangles) | Self::Tangents(start, triangles) | Self::Colours(start, triangles)) =
            self;
        let corners = start..start + triangles * 3;
        let words = |v: &Vec4| v.to_array().map(f32::to_bits);
        match self {
            Self::Coordinates(..) => {
                let triples = uvs.get(corners).unwrap_or(&[]).as_chunks::<3>().0;
                rows.extend(triples.iter().flat_map(|&[a, b, c]| [pair(a, b), pair(c, Vec2::ZERO)]));
            }
            Self::Tangents(..) => rows.extend(tangents.get(corners).unwrap_or(&[]).iter().map(words)),
            Self::Colours(..) => rows.extend(colours.get(corners).unwrap_or(&[]).iter().map(words)),
        }
    }
}

/// The table, as it grows object by object.
#[derive(Default)]
pub(crate) struct Details {
    pub rows: Vec<Row>,
    /// What lies behind the rows in the end, in order.
    corners: Vec<CornerData>,
    /// How many rows that is.
    corner_rows: usize,
    /// The rows of layers: until the end their first corners are counted from
    /// where those start.
    layers: Vec<usize>,
    /// Light is scattered inside some material.
    pub scattering: bool,
    /// The pictures read, each once, in the order they lie in their table.
    pub pictures: Vec<Arc<Picture>>,
    /// The first word of each.
    firsts: Vec<u64>,
    /// The words of all of them.
    words: u64,
    /// The rows of the materials packed so far, by their place in the scene
    /// and the channels whose pictures count.
    materials: HashMap<(usize, u32), u32>,
}

/// The bit of `channel` in a layer's channels.
fn bit(channel: Channel) -> u32 {
    1 << channel.index()
}

/// The channels of `layer` whose pictures count, a bit each. A Bump picture
/// does not where a Normal one bends the shading or the surface was moved.
fn pictured(channels: &Channels, layer: &Layer) -> u32 {
    let has = |channel: Channel| channels.shared_picture(channel).is_some();
    let all = Channel::ALL.into_iter().filter(|&c| has(c)).map(bit);
    let bits = all.fold(0, |bits, bit| bits | bit);
    if layer.displaced || has(Channel::Normal) {
        bits & !bit(Channel::Bump)
    } else {
        bits
    }
}

/// Whether light may pass through the material somewhere.
fn may_transmit(channels: &Channels) -> bool {
    let material = channels.material();
    let has = |channel: Channel| channels.shared_picture(channel).is_some();
    (material.transmission > 0.0 || has(Channel::Transmission)) && (material.metallic < 1.0 || has(Channel::Metallic))
}

impl Details {
    /// What `object` looks like, its layers and their corners' data packed if
    /// it takes any.
    pub fn look(&mut self, scene: &RenderScene, object: &Object, triangles: &Range<usize>) -> Look {
        let layers = scene.layers_of(object);
        if layers.is_empty() {
            return Look::all_over(Some(object.plain));
        }
        // From the top layer down to the first one that is there everywhere.
        let mut seen: Vec<(&Layer, &Channels, u32)> = Vec::new();
        let mut everywhere = false;
        for layer in layers.iter().rev() {
            let Some(channels) = scene.material(layer) else {
                break;
            };
            let bits = pictured(channels, layer);
            everywhere = bits & bit(Channel::Opacity) == 0;
            if everywhere && !channels.is_solid(None) {
                everywhere = false;
                continue;
            }
            seen.push((layer, channels, bits));
            if everywhere {
                break;
            }
        }
        // Only materials have room for what scattering needs.
        let scatters = seen.iter().any(|(_, channels, _)| channels.material().subsurface > 0.0);
        self.scattering |= scatters;
        match seen.as_slice() {
            [] => return Look::all_over(None),
            [(layer, channels, 0)] if everywhere && !scatters && layer.colours.is_none() => {
                return Look::all_over(Some(channels.surface(None)));
            }
            _ => {}
        }
        let mut flags = SOLID;
        if !everywhere {
            flags |= PARTLY;
        }
        if !seen.iter().any(|(_, channels, _)| may_transmit(channels)) {
            flags |= OPAQUE;
        }
        // The layers' rows lie side by side: what they lead to first.
        let mut rows = Vec::with_capacity(seen.len() * 2);
        for (place, &(layer, channels, bits)) in seen.iter().enumerate() {
            let last = everywhere && place + 1 == seen.len();
            let material = self.material(layer.material, channels, bits);
            let mut coordinates = NONE;
            let mut camera = NONE;
            let mut tangents = NONE;
            if bits != 0 {
                match layer.coords {
                    Coords::None => {}
                    Coords::Corners(start) => {
                        coordinates = self.corner_data(CornerData::Coordinates(start, triangles.len()));
                    }
                    Coords::Camera(from, transform) => camera = self.camera(&from, transform, scene.aspect()),
                }
            }
            if bits & bit(Channel::Normal) != 0
                && let Some(start) = layer.tangents
            {
                tangents = self.corner_data(CornerData::Tangents(start, triangles.len()));
            }
            let tint = layer
                .colours
                .map(|start| self.corner_data(CornerData::Colours(start, triangles.len())));
            let everywhere = if last { EVERYWHERE } else { 0 };
            rows.push([material, bits | everywhere, coordinates, camera]);
            rows.push([tangents, tint.unwrap_or(NONE), 0, 0]);
        }
        let first = count(self.rows.len());
        self.layers
            .extend((0..seen.len()).map(|place| self.rows.len() + place * 2));
        self.rows.extend(rows);
        Look {
            surface: None,
            flags,
            layers: (first, count(seen.len())),
        }
    }

    /// Makes room for `data` behind the rows; returns its first row there.
    fn corner_data(&mut self, data: CornerData) -> u32 {
        let first = count(self.corner_rows);
        self.corner_rows += data.rows();
        self.corners.push(data);
        first
    }

    /// The whole table is there but for what corners have: `packed` gets it,
    /// with that behind it unless it would be the same as `earlier`. Returns
    /// what it is.
    pub fn finish(self, scene: &RenderScene, earlier: Option<&[CornerData]>, packed: &mut Packed) -> Vec<CornerData> {
        let mut rows = self.rows;
        let behind = count(rows.len());
        for layer in self.layers {
            for (row, word) in [(layer, 2), (layer + 1, 0), (layer + 1, 1)] {
                if let Some(first) = rows
                    .get_mut(row)
                    .map(|row| &mut row[word])
                    .filter(|first| **first != NONE)
                {
                    *first = first.saturating_add(behind);
                }
            }
        }
        packed.same.corners = earlier.is_some_and(|earlier| earlier == self.corners);
        if !packed.same.corners {
            rows.reserve(self.corner_rows);
            for data in &self.corners {
                data.pack(scene, &mut rows);
            }
        }
        packed.details = rows;
        packed.corner_rows = self.corner_rows;
        packed.pictures = self.pictures;
        packed.scattering = self.scattering;
        self.corners
    }

    /// The row of the material at `place` in the scene, reading the pictures
    /// of `bits`: packed the first time.
    fn material(&mut self, place: usize, channels: &Channels, bits: u32) -> u32 {
        if let Some(&row) = self.materials.get(&(place, bits)) {
            return row;
        }
        let material = channels.material();
        let values = channels.surface(None);
        let slots: Vec<[Row; 3]> = Channel::ALL
            .into_iter()
            .map(|channel| {
                let slot = material.map(channel).filter(|_| bits & bit(channel) != 0);
                let picture = channels.shared_picture(channel);
                let (Some(slot), Some(picture)) = (slot, picture) else {
                    return [[0; 4]; 3];
                };
                [
                    pair(slot.tiling.into(), slot.offset.into()),
                    [
                        slot.range[0].to_bits(),
                        slot.range[1].to_bits(),
                        slot.strength.to_bits(),
                        count(slot.source.index()),
                    ],
                    self.picture(picture),
                ]
            })
            .collect();
        let first = count(self.rows.len());
        self.rows.extend(surface_rows(&values));
        self.rows.push([
            values.clearcoat_roughness.to_bits(),
            material.opacity.to_bits(),
            material.opacity_threshold.to_bits(),
            material.emission_strength.to_bits(),
        ]);
        self.rows
            .push([material.normal_strength.to_bits(), material.bump_height.to_bits(), 0, 0]);
        // Without a colour of its own it is the surface's there, picture and all.
        let own = material.subsurface_color.is_some();
        self.rows.extend([
            row_f(values.subsurface_color, values.subsurface),
            row(values.subsurface_radius, u32::from(own)),
        ]);
        self.rows.extend(slots.into_iter().flatten());
        self.materials.insert((place, bits), first);
        first
    }

    /// `values`, four to a row; returns the first row.
    pub fn floats(&mut self, values: &[f32]) -> u32 {
        let first = count(self.rows.len());
        let whole = values.chunks(4).map(|four| {
            let mut row = [0; 4];
            for (word, value) in row.iter_mut().zip(four) {
                *word = value.to_bits();
            }
            row
        });
        self.rows.extend(whole);
        first
    }

    /// The first word, the width, the height and the kind of `picture`, which
    /// takes its place in the table the first time. (Beyond what a word can
    /// count, the table is too large for any card, and the renderer says so.)
    pub fn picture(&mut self, picture: &Arc<Picture>) -> Row {
        let place = self.pictures.iter().position(|p| Arc::ptr_eq(p, picture));
        let first = place.and_then(|place| self.firsts.get(place)).copied();
        let first = first.unwrap_or_else(|| {
            let first = self.words;
            self.pictures.push(Arc::clone(picture));
            self.firsts.push(first);
            self.words += picture.words();
            first
        });
        let kind = match picture.texels() {
            Texels::Srgb8(_) => SRGB,
            Texels::Linear8(_) => LINEAR,
            Texels::Half(_) => HALF,
        };
        let (width, height) = picture.size();
        [
            u32::try_from(first).unwrap_or(u32::MAX),
            width,
            height,
            kind | if picture.is_grey() { GREY } else { 0 },
        ]
    }

    /// The row of a camera pictures are projected from.
    fn camera(&mut self, camera: &RenderCamera, transform: Affine2, aspect: f32) -> u32 {
        let (eye, right, up, forward) = camera.frame();
        let (half, parallel) = match camera.projection {
            CameraProjection::Perspective { fov_y } => ((fov_y * 0.5).tan(), 0),
            CameraProjection::Parallel { half_height } => (half_height, PARALLEL),
        };
        let first = count(self.rows.len());
        self.rows.extend([
            row(eye, parallel),
            row(right, 0),
            row(up, 0),
            row(forward, 0),
            pair(transform.matrix2.x_axis, transform.matrix2.y_axis),
            pair(transform.translation, Vec2::new(half * aspect, half)),
        ]);
        first
    }
}

impl Look {
    /// The same surface at every point.
    fn all_over(surface: Option<Surface>) -> Self {
        let flags = match &surface {
            None => 0,
            Some(s) if s.transmitted() > 0.0 => SOLID,
            Some(_) => SOLID | OPAQUE,
        };
        Self {
            surface,
            flags,
            layers: (0, 0),
        }
    }
}

fn pair(a: Vec2, b: Vec2) -> Row {
    [a.x.to_bits(), a.y.to_bits(), b.x.to_bits(), b.y.to_bits()]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use glam::Vec3;
    use grid4d_eval::EvaluatedScene;
    use grid4d_geom::PolyMesh;
    use grid4d_scene::{
        Document, Material, MaterialTag, MeshHandle, Node, ObjectKind, Tag, Texture, TextureId, TextureSlot,
        VertexColour,
    };

    use super::*;
    use crate::{Pictures, RenderOptions, Texturing, pack::Packed};

    /// A material and the pictures its slots read, by number.
    type Pictured<'a> = (Material, &'a [(Channel, usize)]);

    fn cube(materials: &[Pictured<'_>], tags: &[Tag], budget: usize) -> Packed {
        let kind = ObjectKind::Cube {
            size: Vec3::splat(100.0),
            segments: [1; 3],
        };
        with_materials(kind, materials, tags, budget)
    }

    /// An object with `materials`, the last one on top. The pictures are white,
    /// 2 texels wide and 3 high.
    fn with_materials(kind: ObjectKind, materials: &[Pictured<'_>], tags: &[Tag], budget: usize) -> Packed {
        let mut doc = Document::new("cube");
        let mut pictures = Pictures::new();
        let textures: Vec<TextureId> = (0..3)
            .map(|_| {
                let id = doc.scene.textures_mut().insert(Texture::linked("white.png".into()));
                let white = Picture::new(2, 3, Texels::Linear8(vec![255; 24].into())).unwrap();
                pictures.insert(id, Arc::new(white));
                id
            })
            .collect();
        let mut node = Node::new("Object", kind);
        node.data.tags = tags.to_vec();
        for (material, slots) in materials {
            let mut material = material.clone();
            for &(channel, picture) in *slots {
                *material.map_mut(channel) = Some(TextureSlot::new(textures[picture]));
            }
            let id = doc.scene.materials_mut().insert(material);
            node.data.tags.push(Tag::Material(MaterialTag::new(Some(id))));
        }
        doc.scene.insert(node);
        let mut evaluated = EvaluatedScene::for_render();
        evaluated.update(&doc.scene);
        let camera = RenderCamera::framing(Vec3::splat(-100.0), Vec3::splat(100.0), 0.75);
        let texturing = Texturing {
            materials: doc.scene.materials(),
            pictures: &pictures,
            camera,
            aspect: 1.5,
            cameras: &[],
            displacement_budget: budget,
        };
        RenderScene::textured(&evaluated, &texturing).packed(&camera, &RenderOptions::default())
    }

    fn named(name: &str, edit: impl FnOnce(&mut Material)) -> Material {
        let mut material = Material::new(name);
        edit(&mut material);
        material
    }

    /// The cube's row of flags, and of layers: the first one, their number.
    fn object(packed: &Packed) -> (u32, usize, u32) {
        assert_eq!(packed.objects.len(), 5, "one object");
        let [first, layers, ..] = packed.objects[4];
        (packed.objects[3][1], usize::try_from(first).unwrap(), layers)
    }

    /// The channels of the layer `place` below the top one.
    fn channels(packed: &Packed, place: usize) -> u32 {
        packed.details[object(packed).1 + place * 2][1]
    }

    #[test]
    fn a_material_without_pictures_takes_no_layer() {
        let red = named("Red", |m| m.color = [1.0, 0.0, 0.0]);
        let packed = cube(&[(red, &[])], &[], 0);
        assert!(packed.details.is_empty() && packed.pictures.is_empty());
        assert_eq!(object(&packed), (SOLID | OPAQUE, 0, 0));
        assert_eq!(packed.objects[0][0], 1.0f32.to_bits());
        // Nor does one that is not there at all: the one below it shows.
        let gone = named("Gone", |m| m.opacity = 0.0);
        let blue = named("Blue", |m| m.color = [0.0, 0.0, 1.0]);
        let both = cube(&[(blue, &[]), (gone.clone(), &[])], &[], 0);
        assert_eq!((object(&both).2, both.objects[0][2]), (0, 1.0f32.to_bits()));
        assert_eq!(object(&cube(&[(gone, &[])], &[], 0)), (0, 0, 0));
    }

    #[test]
    fn layers_below_one_that_is_there_everywhere_are_left_out() {
        let plain = || named("Plain", |_| {});
        let glass = named("Glass", |m| m.transmission = 1.0);
        let one = [(Channel::BaseColor, 0)];
        let hole = [(Channel::Opacity, 1)];
        let packed = cube(&[(glass.clone(), &[]), (plain(), &one)], &[], 0);
        assert_eq!((object(&packed).0, object(&packed).2), (SOLID | OPAQUE, 1));
        assert_eq!(channels(&packed, 0), EVERYWHERE | bit(Channel::BaseColor));
        assert_eq!(packed.pictures.len(), 1);
        // Through its holes the glass shows, and then nothing below that.
        let packed = cube(&[(plain(), &one), (glass, &[]), (plain(), &hole)], &[], 0);
        assert_eq!((object(&packed).0, object(&packed).2), (SOLID, 2));
        assert_eq!(channels(&packed, 0), bit(Channel::Opacity));
        assert_eq!(channels(&packed, 1), EVERYWHERE);
        assert_eq!(packed.pictures.len(), 1);
        // With nothing below them they are holes in the object.
        let packed = cube(&[(plain(), &hole)], &[], 0);
        assert_eq!((object(&packed).0, object(&packed).2), (SOLID | OPAQUE | PARTLY, 1));
    }

    #[test]
    fn a_picture_lies_in_the_table_once() {
        let slots = [(Channel::BaseColor, 0), (Channel::Roughness, 0), (Channel::Metallic, 2)];
        let packed = cube(&[(named("Shared", |_| {}), &slots)], &[], 0);
        assert_eq!(packed.pictures.len(), 2);
        let (_, first, _) = object(&packed);
        let material = usize::try_from(packed.details[first][0]).unwrap();
        let slot = |channel: Channel| packed.details[material + VALUE_ROWS + channel.index() * 3 + 2];
        assert_eq!(slot(Channel::BaseColor), [0, 2, 3, LINEAR | GREY]);
        assert_eq!(slot(Channel::Roughness), slot(Channel::BaseColor));
        // A word for each of the first one's 6 texels.
        assert_eq!(slot(Channel::Metallic)[0], 6);
        // 12 triangles' coordinates, two rows each.
        assert_eq!(
            usize::try_from(packed.details[first][2]).unwrap() + 24,
            packed.details.len()
        );
    }

    #[test]
    fn bumps_count_only_where_nothing_else_bends_the_surface() {
        let bump = [(Channel::Bump, 0)];
        let both = [(Channel::Bump, 0), (Channel::Normal, 1)];
        let bumpy = || named("Bumpy", |m| m.bump_height = 2.0);
        let packed = cube(&[(bumpy(), &bump)], &[], 0);
        assert_eq!(channels(&packed, 0), EVERYWHERE | bit(Channel::Bump));
        let packed = cube(&[(bumpy(), &both)], &[], 0);
        assert_eq!(channels(&packed, 0), EVERYWHERE | bit(Channel::Normal));
        // Moved by its heights, the surface is as good as any other.
        let moved = named("Moved", |m| {
            m.bump_height = 2.0;
            m.displace = true;
        });
        let packed = cube(&[(moved, &bump)], &[], 100_000);
        assert!(packed.triangles.len() > 12 * 3, "the cube was split");
        assert_eq!(object(&packed).2, 0);
        assert!(packed.pictures.is_empty());
    }

    #[test]
    fn a_vertex_colour_makes_a_layer_of_its_own() {
        let painted = || named("Painted", |m| m.vertex_colour = VertexColour::DEFAULT_NAME.to_owned());
        let triangle = || {
            let points = vec![Vec3::ZERO, Vec3::X * 50.0, Vec3::Y * 50.0];
            ObjectKind::polygon(MeshHandle::new(PolyMesh::from_faces(points, [[0u32, 1, 2]]).unwrap()))
        };
        let tag = Tag::VertexColour(VertexColour::white(3));
        let packed = with_materials(triangle(), &[(painted(), &[])], &[tag], 0);
        let (flags, first, layers) = object(&packed);
        assert_eq!((flags, layers), (SOLID | OPAQUE, 1));
        let colours = usize::try_from(packed.details[first + 1][1]).unwrap();
        assert_eq!(packed.details[colours..colours + 3], [[1.0f32.to_bits(); 4]; 3]);
        assert!(packed.pictures.is_empty());
        // Without the colours it is as any other material.
        let packed = with_materials(triangle(), &[(painted(), &[])], &[], 0);
        assert_eq!(object(&packed).2, 0);
    }
}
