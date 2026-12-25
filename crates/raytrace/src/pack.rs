//! The scene as plain rows of numbers, for a renderer that cannot follow this
//! crate's types: the path tracer on the graphics card (`grid4d-raytrace-gpu`,
//! see `docs/reference/render-gpu.md`). Nothing here knows about a GPU.
//!
//! Every table is rows of four 32-bit words (floats by their bits), so a
//! table can be copied to the card as it is. The rows of each entry are
//! described where they are made and mirrored by the structs at the top of
//! `path.wgsl`. Triangles are in the order the hierarchy's leaves count them.

use std::sync::Arc;

use glam::{Quat, Vec3};
use grid4d_geom::BvhNode;
use grid4d_scene::{AreaShape, Falloff, LightShadow, LightType};

use crate::{
    CameraProjection, Picture, RenderCamera, RenderOptions, RenderScene,
    details::{Details, Look},
    lights::Entry,
    scene::{Light, Object, Surface},
    trace::automatic_light,
};
pub use crate::{
    details::{EVERYWHERE, GREY, HALF, LINEAR, MATERIAL_ROWS, PARALLEL, SRGB, VALUE_ROWS},
    environment::{PICTURE, SKY, UNIFORM},
};

/// Four 32-bit words; floats as their bits.
pub type Row = [u32; 4];

/// "None" where an index or a light's link is expected.
pub const NONE: u32 = u32::MAX;

/// A scene, a camera and a render's settings as plain numbers.
#[derive(Clone, Debug, Default)]
pub struct Packed {
    /// What every path reads: [`GLOBAL_ROWS`] rows.
    pub globals: [Row; GLOBAL_ROWS],
    /// Pairs of the hierarchy's boxes, 4 rows each: per child its lowest
    /// corner and where it leads (the pair inside it, or with [`LEAF`] its
    /// triangles), its highest corner and 0.
    pub nodes: Vec<Row>,
    /// 3 rows each: the corners, with the triangle's number in the scene, its
    /// object and its [`SOLID`] / [`OPAQUE`] / [`PARTLY`] flags. After all of
    /// them, those that move once more for each moment of the shutter
    /// interval; the flags, from bit [`MOMENTS`] on, say where the first is.
    pub triangles: Vec<Row>,
    /// Some of them move: the shader must look for where they are.
    pub moving: bool,
    /// Light is scattered inside some of them.
    pub scattering: bool,
    /// 3 rows each, in the triangles' places: the corners' smoothed normals;
    /// with the first, the chance that the triangle is chosen as a light.
    pub normals: Vec<Row>,
    /// 5 rows each: colour, roughness; emission, metallic; specular,
    /// transmission, index of refraction, clear coat; the coat's roughness,
    /// flags, and the bits of the linked lights that do not light it; for
    /// one that does not look the same all over, the row of its top layer in
    /// [`Self::details`], how many it has, and its first triangle in the
    /// scene; the IDs of the object (the low half) and of its material.
    pub objects: Vec<Row>,
    /// Layers, their materials and what corners have for them; what surrounds
    /// the scene; where a moving camera goes: found by row numbers.
    pub details: Vec<Row>,
    /// The pictures the materials and the surround read. Their texels follow
    /// each other in one table of 32-bit words.
    pub pictures: Vec<Arc<Picture>>,
    /// 4 rows each: position, type and light group ([`GROUP`]); direction,
    /// shadow (0 none, 1 hard, 2 soft); colour, link; the cone's cosines
    /// (outer, inner), radius, falloff.
    pub lights: Vec<Row>,
    /// 6 rows each: centre, shape; half X, two-sided; half Y, visible;
    /// facing, casts shadows; radiance, link; radius, area, chance, light
    /// group.
    pub areas: Vec<Row>,
    /// 1 row each: the running sum of the chances, 0 for a triangle or 1 for
    /// an area light, its index.
    pub entries: Vec<Row>,
    /// How many boxes may wait while a ray crosses the hierarchy.
    pub stack: u32,
}

/// The rows of [`Packed::globals`].
pub const GLOBAL_ROWS: usize = 8;

/// Triangle and object flags: the surface is there, at least at some points
/// (0: it is cut out everywhere).
pub const SOLID: u32 = 1;
/// Where the surface is there it lets no light through.
pub const OPAQUE: u32 = 2;
/// The surface is there at some points and cut out at others.
pub const PARTLY: u32 = 4;
/// The first bit of the place of a triangle's first moment (0: it stands
/// still).
pub const MOMENTS: u32 = 4;

/// The first bit of a light's group, above its type.
pub const GROUP: u32 = 8;

/// Set where a box leads to triangles: 3 bits for how many (less one) and 28
/// for the first follow.
pub const LEAF: u32 = 1 << 31;
/// The most triangles [`LEAF`] can count.
const LEAF_TRIANGLES: u32 = 8;

/// Render flags (in the globals): light after a bounce is capped.
pub const CLAMP: u32 = 1;
/// Rays start at a point of an aperture.
pub const LENS: u32 = 2;
/// Each sample has its moment of the shutter interval.
pub const SHUTTER: u32 = 4;

pub(crate) fn row(v: Vec3, w: u32) -> Row {
    [v.x.to_bits(), v.y.to_bits(), v.z.to_bits(), w]
}

pub(crate) fn row_f(v: Vec3, w: f32) -> Row {
    row(v, w.to_bits())
}

pub(crate) fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl RenderScene {
    /// The scene seen through `camera` with `options`, as plain numbers.
    #[must_use]
    pub fn packed(&self, camera: &RenderCamera, options: &RenderOptions) -> Packed {
        let mut packed = Packed::default();
        let mut flags = Vec::new();
        let mut details = Details::default();
        for (object, triangles) in self.objects() {
            let look = details.look(self, object, &triangles);
            packed.objects.extend(pack_object(&look, object, triangles.start));
            flags.push(look.flags);
        }
        let around = self.environment().map_or(NONE, |around| around.pack(&mut details));
        let way = pack_way(camera, &mut details);
        packed.scattering = details.scattering;
        packed.details = details.rows;
        packed.pictures = details.pictures;
        self.pack_triangles(&mut packed, &flags, options);
        self.pack_lights(&mut packed, camera, options);
        packed.globals = self.pack_globals(&packed, camera, options, around, way);
        packed
    }

    fn pack_triangles(&self, packed: &mut Packed, flags: &[u32], options: &RenderOptions) {
        let table = self.light_table(options.emissive_lights);
        let bvh = self.bvh();
        let mut place_of = vec![NONE; self.triangle_count()];
        for (place, &face) in bvh.leaf_faces().iter().enumerate() {
            let Some((corners, normals, object)) = usize::try_from(face).ok().and_then(|f| self.still_triangle(f))
            else {
                continue;
            };
            let index = usize::try_from(face).unwrap_or(usize::MAX);
            if let Some(slot) = place_of.get_mut(index) {
                *slot = count(place);
            }
            let flag = usize::try_from(object)
                .ok()
                .and_then(|o| flags.get(o))
                .copied()
                .unwrap_or(0);
            packed.triangles.push(row(corners[0], face));
            packed.triangles.push(row(corners[1], object));
            packed.triangles.push(row(corners[2], flag));
            packed.normals.push(row_f(normals[0], table.triangle_chance(index)));
            packed.normals.push(row(normals[1], 0));
            packed.normals.push(row(normals[2], 0));
        }
        self.pack_moments(packed);
        for (entry, cumulative) in table.entries() {
            let (kind, index) = match entry {
                Entry::Triangle(t) => (
                    0,
                    usize::try_from(t)
                        .ok()
                        .and_then(|t| place_of.get(t))
                        .copied()
                        .unwrap_or(0),
                ),
                Entry::Area(a) => (1, a),
            };
            packed.entries.push([cumulative.to_bits(), kind, index, 0]);
        }
        (packed.nodes, packed.stack) = pack_nodes(bvh.nodes());
    }

    /// Adds where the triangles that move are at each moment. One that is
    /// nowhere there stays out.
    fn pack_moments(&self, packed: &mut Packed) {
        if !self.is_moving() {
            return;
        }
        for place in 0..packed.triangles.len() / 3 {
            let [first, _, last] = [0, 1, 2].map(|i| packed.triangles[place * 3 + i][3]);
            if last == 0 {
                continue;
            }
            let moments = self.moving_triangle(usize::try_from(first).unwrap_or(usize::MAX));
            if moments.is_empty() {
                continue;
            }
            // Beyond what the bits can count, the table is too large for any
            // card, and the renderer says so.
            let start = count(packed.triangles.len() / 3).min(u32::MAX >> MOMENTS);
            packed.triangles[place * 3 + 2][3] = last | (start << MOMENTS);
            for [corners, normals] in moments {
                packed.triangles.extend(corners.map(|p| row(p, 0)));
                packed.normals.extend(normals.map(|n| row(n, 0)));
            }
            packed.moving = true;
        }
    }

    fn pack_lights(&self, packed: &mut Packed, camera: &RenderCamera, options: &RenderOptions) {
        let automatic = [automatic_light(camera)];
        let lights = if self.lights().is_empty() && options.auto_light && self.environment().is_none() {
            &automatic[..]
        } else {
            self.lights()
        };
        for light in lights.iter().filter(|light| light.kind != LightType::Area) {
            packed.lights.extend(pack_light(light));
        }
        let table = self.light_table(options.emissive_lights);
        for (index, light) in self.areas().iter().enumerate() {
            let shape = match light.shape {
                AreaShape::Rectangle => 0,
                AreaShape::Disc => 1,
                AreaShape::Sphere => 2,
                AreaShape::Tube => 3,
            };
            packed.areas.extend([
                row(light.centre, shape),
                row(light.half_x, u32::from(light.shape.is_flat() && light.two_sided)),
                row(light.half_y, u32::from(light.visible)),
                row(light.facing, u32::from(light.shadow.casts())),
                row(light.radiance, light.link.map_or(NONE, u32::from)),
                [
                    light.radius.to_bits(),
                    light.area.to_bits(),
                    table.area_chance(index).to_bits(),
                    u32::from(light.group),
                ],
            ]);
        }
    }

    /// `around`, `way`: the rows of the surround and of the camera's way.
    fn pack_globals(
        &self,
        packed: &Packed,
        camera: &RenderCamera,
        options: &RenderOptions,
        around: u32,
        way: u32,
    ) -> [Row; GLOBAL_ROWS] {
        let (width, height) = options.size();
        let (origin, right, up, forward) = camera.frame();
        let (reach, parallel) = match camera.projection {
            CameraProjection::Perspective { fov_y } => ((fov_y * 0.5).tan(), 0),
            CameraProjection::Parallel { half_height } => (half_height, 1),
        };
        let mut flags = 0;
        for (flag, wanted) in [
            (CLAMP, options.clamp_indirect),
            (LENS, camera.lens.is_some()),
            (SHUTTER, self.is_moving() || camera.end.is_some()),
        ] {
            if wanted {
                flags |= flag;
            }
        }
        let lens = camera.lens.map_or([0; 4], |lens| {
            [
                lens.radius.to_bits(),
                lens.focus_distance.to_bits(),
                lens.rotation.to_bits(),
                lens.blades,
            ]
        });
        [
            row(origin, width),
            row(right, height),
            row(up, options.seed),
            row(forward, options.bounces),
            [reach.to_bits(), parallel, flags, count(packed.lights.len() / 4)],
            [
                count(packed.areas.len() / 6),
                count(packed.entries.len()),
                count(self.bvh().leaf_faces().len()),
                around,
            ],
            lens,
            [way, count(self.moments()), 0, 0],
        ]
    }
}

/// Where a camera goes while the shutter is open, as 5 rows of `details`: its
/// place at the opening and at the closing, each with its scale along X (a
/// mirrored one is negative); the two turns; the angle between them (0: so
/// small that they are blended straight). Returns the first, [`NONE`] if it
/// stands still. The rest is as [`RenderCamera::world_at`] does it.
fn pack_way(camera: &RenderCamera, details: &mut Details) -> u32 {
    let Some(end) = camera.end else {
        return NONE;
    };
    let (s0, r0, t0) = camera.world.to_scale_rotation_translation();
    let (s1, r1, t1) = end.to_scale_rotation_translation();
    let r1 = if r0.dot(r1) < 0.0 { -r1 } else { r1 };
    let cosine = r0.dot(r1);
    let angle = if cosine > 1.0 - f32::EPSILON {
        0.0
    } else {
        cosine.acos()
    };
    let turn = |r: Quat| r.to_array().map(f32::to_bits);
    let first = count(details.rows.len());
    details.rows.extend([
        row_f(t0, s0.x),
        row_f(t1, s1.x),
        turn(r0),
        turn(r1),
        [angle.to_bits(), 0, 0, 0],
    ]);
    first
}

/// The hierarchy as pairs of boxes, and how many of them may wait while a ray
/// crosses it.
fn pack_nodes(nodes: &[BvhNode]) -> (Vec<Row>, u32) {
    // Children in pairs: the pair of an inner node is its children's.
    let mut rows = Vec::with_capacity(nodes.len() * 2 + 4);
    let Some(&root) = nodes.first() else {
        return (rows, 0);
    };
    if root.count > 0 {
        // A few triangles in one leaf: both children (met twice, which
        // changes nothing).
        for _ in 0..2 {
            push_box(&mut rows, &root, 0);
        }
    }
    for node in nodes.get(1..).unwrap_or(&[]) {
        let to = if node.count == 0 { (node.first - 1) / 2 } else { 0 };
        push_box(&mut rows, node, to);
    }
    // Where the leaves lead, now that every pair has its place: more triangles
    // than one number can count get pairs of their own.
    let leaves = if root.count > 0 { &[root, root][..] } else { &nodes[1..] };
    let mut waiting = 0;
    for (child, node) in leaves.iter().enumerate().filter(|(_, node)| node.count > 0) {
        let (to, below) = lead_to(&mut rows, node);
        if let Some(low) = rows.get_mut(child * 2) {
            low[3] = to;
        }
        waiting = waiting.max(below);
    }
    // The deepest a ray can go: at each level one child may wait.
    let mut deepest = 0;
    let mut pending = vec![(root, 0)];
    while let Some((node, depth)) = pending.pop() {
        deepest = deepest.max(depth);
        if node.count == 0 {
            let children = usize::try_from(node.first).ok().and_then(|n| nodes.get(n..n + 2));
            pending.extend(children.into_iter().flatten().map(|&child| (child, depth + 1)));
        }
    }
    (rows, (deepest + waiting).max(1))
}

fn push_box(rows: &mut Vec<Row>, node: &BvhNode, to: u32) {
    rows.push(row(node.min, to));
    rows.push(row(node.max, 0));
}

/// The number that leads to `leaf`'s triangles, and how many pairs were put
/// between them, one inside the other.
fn lead_to(rows: &mut Vec<Row>, leaf: &BvhNode) -> (u32, u32) {
    if leaf.count <= LEAF_TRIANGLES {
        return (LEAF | ((leaf.count - 1) << 28) | leaf.first, 0);
    }
    let half = leaf.count / 2;
    let first = BvhNode { count: half, ..*leaf };
    let second = BvhNode {
        first: leaf.first + half,
        count: leaf.count - half,
        ..*leaf
    };
    let place = rows.len();
    push_box(rows, &first, 0);
    push_box(rows, &second, 0);
    let mut below = 0;
    for (half, slot) in [(first, place), (second, place + 2)] {
        let (to, inside) = lead_to(rows, &half);
        if let Some(low) = rows.get_mut(slot) {
            low[3] = to;
        }
        below = below.max(inside);
    }
    (count(place / 4), below + 1)
}

/// The first rows of a surface: all but its coat's roughness.
pub(crate) fn surface_rows(s: &Surface) -> [Row; 3] {
    [
        row_f(s.color, s.roughness),
        row_f(s.emission, s.metallic),
        [
            s.specular.to_bits(),
            s.transmission.to_bits(),
            s.ior.to_bits(),
            s.clearcoat.to_bits(),
        ],
    ]
}

fn pack_object(look: &Look, object: &Object, first_triangle: usize) -> [Row; 5] {
    let s = look.surface.unwrap_or(Surface::plain(Vec3::ZERO, 1.0, 0.0, Vec3::ZERO));
    // The low and the high half of the mask.
    let [a, b, c, d, e, f, g, h] = object.unlit.to_le_bytes();
    let [color, emission, rest] = surface_rows(&s);
    let (layers, how_many) = look.layers;
    // IDs count no further: see `passes::vote`.
    let id = |id: u32| id.min(u32::from(u16::MAX));
    [
        color,
        emission,
        rest,
        [
            s.clearcoat_roughness.to_bits(),
            look.flags,
            u32::from_le_bytes([a, b, c, d]),
            u32::from_le_bytes([e, f, g, h]),
        ],
        [
            layers,
            how_many,
            count(first_triangle),
            id(object.object_id) | (id(object.material_id) << 16),
        ],
    ]
}

fn pack_light(light: &Light) -> [Row; 4] {
    let kind = match light.kind {
        LightType::Omni => 0,
        LightType::Spot => 1,
        LightType::Infinite | LightType::Area => 2,
    };
    let shadow = match light.shadow {
        LightShadow::None => 0,
        _ if light.shadow.is_hard() => 1,
        _ => 2,
    };
    let falloff = match light.falloff {
        Falloff::None => 0,
        Falloff::Linear => 1,
        Falloff::InverseSquare => 2,
    };
    [
        row(light.position, kind | (u32::from(light.group) << GROUP)),
        row(light.direction, shadow),
        row(light.color, light.link.map_or(NONE, u32::from)),
        [
            light.cos_outer.to_bits(),
            light.cos_inner.to_bits(),
            light.radius.to_bits(),
            falloff,
        ],
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use grid4d_eval::EvaluatedScene;
    use grid4d_scene::{Document, Node, ObjectKind};

    use super::*;

    fn packed(doc: &Document) -> Packed {
        let mut evaluated = EvaluatedScene::for_render();
        evaluated.update(&doc.scene);
        let camera = RenderCamera::framing(Vec3::splat(-100.0), Vec3::splat(100.0), 0.75);
        RenderScene::new(&evaluated).packed(&camera, &RenderOptions::default())
    }

    fn sphere(segments: u32) -> Document {
        let mut doc = Document::new("sphere");
        doc.scene
            .insert(Node::new("Ball", ObjectKind::Sphere { radius: 50.0, segments }));
        doc
    }

    /// How often each triangle is reached from the first pair of boxes, and
    /// the most that waited at once.
    fn reached(nodes: &[Row], triangles: usize) -> (Vec<u32>, usize) {
        let mut seen = vec![0; triangles];
        let mut waiting = vec![0u32];
        let mut most = 0;
        while let Some(pair) = waiting.pop() {
            let first = usize::try_from(pair).unwrap() * 4;
            for child in nodes[first..first + 4].as_chunks::<2>().0 {
                let to = child[0][3];
                if to & LEAF == 0 {
                    waiting.push(to);
                } else {
                    let first = to & 0x0fff_ffff;
                    for place in first..=first + ((to >> 28) & 7) {
                        seen[usize::try_from(place).unwrap()] += 1;
                    }
                }
            }
            most = most.max(waiting.len());
        }
        (seen, most)
    }

    #[test]
    fn the_hierarchy_leads_to_every_triangle() {
        let packed = packed(&sphere(48));
        let triangles = packed.triangles.len() / 3;
        assert!(triangles > 1000);
        assert_eq!(packed.normals.len(), packed.triangles.len());
        let (seen, most) = reached(&packed.nodes, triangles);
        assert!(seen.iter().all(|&n| n == 1));
        assert!(most <= usize::try_from(packed.stack).unwrap() + 1, "{most} waited");
        // Each scene number once too, whatever the order.
        let mut faces: Vec<u32> = packed.triangles.as_chunks::<3>().0.iter().map(|t| t[0][3]).collect();
        faces.sort_unstable();
        assert!(faces.iter().zip(0..).all(|(&face, n)| face == n));
    }

    /// Triangles on top of each other cannot be told apart by boxes: they
    /// share a leaf, however many they are.
    #[test]
    fn leaves_of_any_size_keep_every_triangle() {
        for n in [1, 8, 9, 17, 100, 1000] {
            let leaf = BvhNode {
                min: Vec3::ZERO,
                max: Vec3::ONE,
                first: 0,
                count: n,
            };
            let (rows, stack) = pack_nodes(&[leaf]);
            let (seen, most) = reached(&rows, usize::try_from(n).unwrap());
            // The only leaf stands for both children of the first pair.
            assert!(seen.iter().all(|&times| times == 2), "{n}");
            assert!(most <= usize::try_from(stack).unwrap() + 1, "{n}: {most} of {stack}");
        }
    }

    #[test]
    fn scenes_with_next_to_nothing() {
        let nothing = packed(&Document::new("nothing"));
        assert!(nothing.nodes.is_empty() && nothing.triangles.is_empty());
        assert_eq!(nothing.globals[5][2], 0, "no triangles to look for");
        // A plane's two triangles fit in the root, which has no pair.
        let mut doc = Document::new("plane");
        doc.scene.insert(Node::new(
            "Plane",
            ObjectKind::Plane {
                width: 10.0,
                depth: 10.0,
                width_segments: 1,
                depth_segments: 1,
            },
        ));
        let plane = packed(&doc);
        assert_eq!((plane.nodes.len(), plane.triangles.len()), (4, 6));
        assert_eq!(plane.nodes[0], plane.nodes[2]);
        assert_eq!(plane.nodes[0][3], LEAF | (1 << 28));
    }

    /// What a row of the header or of `details` says.
    fn row_number(word: u32) -> usize {
        usize::try_from(word).unwrap()
    }

    #[test]
    fn only_what_moves_is_there_once_more_per_moment() {
        let (scene, camera, options) = crate::proof::surrounded(true, true);
        let packed = scene.packed(&camera, &options);
        assert!(packed.moving);
        let base = row_number(packed.globals[5][2]);
        assert_eq!(packed.globals[7][1], 3, "three moments");
        assert_eq!(packed.normals.len(), packed.triangles.len());
        let all = packed.triangles.as_chunks::<3>().0;
        let mut expected = base;
        for triangle in &all[..base] {
            let number = row_number(triangle[0][3]);
            let first = row_number(triangle[2][3] >> MOMENTS);
            let moments = scene.moving_triangle(number);
            assert_eq!(first == 0, moments.is_empty());
            for (moment, [corners, _]) in moments.iter().enumerate() {
                assert_eq!(all[first + moment], corners.map(|p| row(p, 0)));
            }
            if first > 0 {
                assert_eq!(first, expected);
                expected += 3;
            }
        }
        assert_eq!(expected, all.len(), "nothing else was added");
        // The floor and two of the balls stand still.
        let still = all[..base].iter().filter(|t| t[2][3] >> MOMENTS == 0).count();
        assert!(still > base / 3 && still < base);
        // Without the moments nothing is.
        let (scene, camera, options) = crate::proof::surrounded(true, false);
        let packed = scene.packed(&camera, &options);
        assert!(!packed.moving && packed.triangles.len() == base * 3);
        assert_eq!(packed.globals[7][1], 0);
    }

    #[test]
    fn the_surround_the_lens_and_the_way_are_found_from_the_header() {
        let ball = packed(&sphere(8));
        assert_eq!((ball.globals[4][2], ball.globals[5][3]), (CLAMP, NONE));
        assert_eq!(ball.globals[6], [0; 4]);

        let (scene, camera, options) = crate::proof::surrounded(true, false);
        let packed = scene.packed(&camera, &options);
        assert_eq!(packed.globals[4][2], CLAMP | LENS | SHUTTER);
        let lens = camera.lens.unwrap();
        assert_eq!(packed.globals[6][0], lens.radius.to_bits());
        assert_eq!(packed.globals[6][3], lens.blades);
        let around = row_number(packed.globals[5][3]);
        assert_eq!(packed.details[around][0], SKY);
        let way = row_number(packed.globals[7][0]);
        let eye = camera.world.transform_point3(Vec3::ZERO);
        assert_eq!(packed.details[way], row_f(eye, 1.0));
        // A Sky is the light: no other is made up.
        assert!(packed.lights.is_empty());

        let (scene, camera, options) = crate::proof::surrounded(false, false);
        let packed = scene.packed(&camera, &options);
        assert_eq!(packed.globals[4][2], CLAMP | LENS);
        assert_eq!(packed.globals[7][0], NONE);
        let around = row_number(packed.globals[5][3]);
        assert_eq!(packed.details[around][..2], [PICTURE, 1]);
        assert_eq!(packed.pictures.len(), 2, "the holes and the surround");
    }

    #[test]
    fn groups_ids_and_what_scatters_are_packed() {
        let (scene, camera, options) = crate::proof::waxen();
        let packed = scene.packed(&camera, &options);
        assert!(packed.scattering && !packed.moving);
        // The lamp, the window and what is around: a group of its own each.
        let around = row_number(packed.globals[5][3]);
        let lamp = packed.lights[0][3];
        assert_eq!(lamp & ((1 << GROUP) - 1), 0, "still an Omni light");
        let window = packed.areas.last().unwrap()[3];
        let mut groups = [lamp >> GROUP, window, packed.details[around + 3][3]];
        groups.sort_unstable();
        assert_eq!(groups, [1, 2, 3]);
        // Every object its own ID, and its material's.
        let ids = packed.objects.as_chunks::<5>().0.iter().map(|rows| rows[4][3]);
        let (own, materials): (Vec<u32>, Vec<u32>) = ids.map(|ids| (ids & 0xffff, ids >> 16)).unzip();
        assert_eq!(
            own,
            scene.object_ids()[..own.len()]
                .iter()
                .map(|&(id, _)| id)
                .collect::<Vec<_>>()
        );
        assert!(own.is_sorted_by(|a, b| a < b) && materials.is_sorted_by(|a, b| a < b));
        assert_eq!(materials[0], 1);
        let (scene, camera, options) = crate::proof::scene();
        assert!(!scene.packed(&camera, &options).scattering);
    }

    #[test]
    fn the_automatic_light_is_packed_when_there_is_no_other() {
        let ball = packed(&sphere(8));
        assert_eq!(ball.lights.len(), 4);
        assert_eq!(ball.globals[4][3], 1);
        assert!(ball.entries.is_empty() && ball.areas.is_empty());
        let demo = packed(&Document::with_demo_scene());
        assert_eq!(demo.lights.len() % 4, 0);
        assert!(!demo.lights.is_empty() && !demo.objects.is_empty());
    }
}
