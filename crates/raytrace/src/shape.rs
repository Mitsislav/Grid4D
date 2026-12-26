//! What a render scene is made of that takes long to make — where its
//! triangles are, the hierarchy over them, what their corners have for
//! pictures — apart from what is quick: materials and lights. The next scene
//! ([`RenderScene::textured_after`](crate::RenderScene::textured_after)) takes
//! over what would come out the same (see `docs/reference/render-gpu.md` ▸ *The
//! Render View*).

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use glam::{Affine2, Mat4, Vec2, Vec3, Vec4};
use grid4d_eval::{MeshKey, Shading};
use grid4d_geom::{Bvh, BvhSplit, PolyMesh};
use grid4d_scene::{Projection, TextureSlot};

use crate::{environment::EnvironmentLight, picture::Picture};

/// A number no scene or shape in this process had before.
pub(crate) fn unique() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Where the triangles are over the shutter interval (motion blur): their
/// corners and smoothed normals at each of its moments, evenly spread from
/// its opening (0) to its closing (1); in between, blended from the two
/// moments around.
#[derive(Clone, Debug)]
pub(crate) struct Motion {
    pub points: Vec<Vec<Vec3>>,
    pub normals: Vec<Vec<Vec3>>,
}

/// Where a scene's triangles are.
#[derive(Clone, Debug)]
pub(crate) struct Shape {
    /// Shapes with the same number are the same.
    pub id: u64,
    /// Every triangle as its own face of three points, in world space.
    pub triangles: PolyMesh,
    pub bvh: Bvh,
    /// Three smoothed normals per triangle.
    pub normals: Vec<Vec3>,
    /// The object of each triangle.
    pub object_of: Vec<u32>,
    /// The first triangle of each object.
    pub firsts: Vec<usize>,
    pub bounds: Option<(Vec3, Vec3)>,
    /// The triangles over the shutter interval; `None`: they stand still.
    pub motion: Option<Motion>,
    /// Objects displacement split less than asked (the budget ran out).
    pub split_less: usize,
}

/// Triangles as they are gathered, object by object.
#[derive(Default)]
pub(crate) struct Gathered {
    pub points: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub object_of: Vec<u32>,
    pub firsts: Vec<usize>,
    pub bounds: Option<(Vec3, Vec3)>,
    pub split_less: usize,
}

impl Gathered {
    pub fn finish(self) -> Shape {
        let faces = (0..self.object_of.len()).map(|t| {
            let first = u32::try_from(t * 3).unwrap_or(u32::MAX - 2);
            [first, first + 1, first + 2]
        });
        let triangles = PolyMesh::from_faces(self.points, faces).unwrap_or_default();
        Shape {
            id: unique(),
            bvh: Bvh::build_with(&triangles, &[], BvhSplit::SurfaceArea),
            triangles,
            normals: self.normals,
            object_of: self.object_of,
            firsts: self.firsts,
            bounds: self.bounds,
            motion: None,
            split_less: self.split_less,
        }
    }
}

/// What layers have for the corners of their objects' triangles.
#[derive(Debug, Default)]
pub(crate) struct Corners {
    /// Data with the same number are the same.
    pub id: u64,
    pub uvs: Vec<Vec2>,
    pub tangents: Vec<Vec4>,
    pub colours: Vec<Vec4>,
    /// Per layer, object by object: where its own start.
    pub places: Vec<Place>,
}

/// Where a layer's data start in [`Corners`]: three per triangle.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Place {
    pub uvs: Option<usize>,
    pub tangents: Option<usize>,
    pub colours: Option<usize>,
    /// The layer's Bump picture moved the surface.
    pub displaced: bool,
}

/// What an object's triangles are made from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Form {
    /// Names a mesh for good: an edited one gets another.
    pub mesh: MeshKey,
    pub world: Mat4,
    pub scale: Vec3,
    pub shading: Shading,
    pub relief: Option<Relief>,
}

/// What displaces an object.
#[derive(Clone, Debug)]
pub(crate) struct Relief {
    pub layer: usize,
    pub picture: Arc<Picture>,
    pub slot: TextureSlot,
    pub mid_level: f32,
    pub height: f32,
    pub level: u32,
    pub uvs: UvSource,
    /// The triangles all displacement may make.
    pub budget: usize,
}

impl PartialEq for Relief {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.picture, &other.picture)
            && (self.layer, self.slot, self.level, self.uvs, self.budget)
                == (other.layer, other.slot, other.level, other.uvs, other.budget)
            && (self.mid_level, self.height) == (other.mid_level, other.height)
    }
}

/// What a layer's texture coordinates are made from, beside the mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UvSource {
    pub projection: Projection,
    /// From the object's space into the projection's shape's; `None`: the
    /// mesh's own coordinates.
    pub to_unit: Option<Mat4>,
    pub transform: Affine2,
}

/// What a layer's part of [`Corners`] is made from, beside its object's [`Form`].
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CornerSource {
    /// Pictures are read through coordinates.
    pub uvs: Option<UvSource>,
    /// A Normal picture is read through them.
    pub tangents: bool,
    /// Vertex colours, one per corner of the mesh.
    pub colours: Option<Vec<[f32; 4]>>,
}

/// What a scene's [`Shape`] and [`Corners`] are made from, object by object.
#[derive(Debug, Default)]
pub(crate) struct Sources {
    pub forms: Vec<Form>,
    /// Per layer, object by object.
    pub corners: Vec<Vec<CornerSource>>,
}

/// What the next render scene may take over from one: whatever comes out the
/// same is not made again. Cheap to have (nothing is copied), but it holds on
/// to the memory.
#[derive(Clone, Debug)]
pub struct Kept {
    pub(crate) shape: Arc<Shape>,
    pub(crate) corners: Arc<Corners>,
    /// `None`: they cannot be told from others (things moved).
    pub(crate) sources: Option<Arc<Sources>>,
    pub(crate) environment: Option<Arc<EnvironmentLight>>,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use grid4d_eval::EvaluatedScene;
    use grid4d_scene::{
        Channel, Document, LightType, Material, MaterialId, MaterialTag, Node, NodeId, ObjectKind, ObjectKindTag, Tag,
        Texture, TextureId,
    };

    use super::*;
    use crate::{
        Pictures, RenderCamera, RenderOptions, RenderScene, Texels, Texturing,
        pack::{Origin, Packed},
        render,
    };

    /// A ball and a glowing cube over a plane, a lamp and two pictures.
    struct Room {
        doc: Document,
        pictures: Pictures,
        evaluated: EvaluatedScene,
        camera: RenderCamera,
        options: RenderOptions,
        ball: NodeId,
        lamp: NodeId,
        paint: MaterialId,
        textures: [TextureId; 2],
    }

    impl Room {
        fn new() -> Self {
            let mut doc = Document::new("room");
            let mut pictures = Pictures::new();
            let textures = [40u8, 200].map(|grey| {
                let id = doc.scene.textures_mut().insert(Texture::linked("t.png".into()));
                let texels: Vec<u8> = (0..16u8).flat_map(|i| [grey, i * 15, 90, 255]).collect();
                let picture = Picture::new(4, 4, Texels::Linear8(texels.into())).unwrap();
                pictures.insert(id, Arc::new(picture));
                id
            });
            let paint = doc.scene.materials_mut().insert(Material::new("Paint"));
            let mut glow = Material::new("Glow");
            glow.emission = [3.0, 2.0, 1.0];
            let glow = doc.scene.materials_mut().insert(glow);
            let mut add = |kind: ObjectKindTag, material: Option<MaterialId>, at: Vec3| {
                let mut node = Node::new("Object", kind.default_kind()).with_position(at);
                node.data.transform.scale = Vec3::splat(0.5);
                node.data.tags = material
                    .map(|m| Tag::Material(MaterialTag::new(Some(m))))
                    .into_iter()
                    .collect();
                doc.scene.insert(node)
            };
            let ball = add(ObjectKindTag::Sphere, Some(paint), Vec3::new(0.0, 60.0, 0.0));
            add(ObjectKindTag::Cube, Some(glow), Vec3::new(120.0, 50.0, 0.0));
            add(ObjectKindTag::Plane, None, Vec3::ZERO);
            let lamp = doc.scene.insert(
                Node::new("Lamp", ObjectKind::light([1.0; 3], 1.0)).with_position(Vec3::new(-200.0, 300.0, 200.0)),
            );
            let mut room = Self {
                doc,
                pictures,
                evaluated: EvaluatedScene::for_render(),
                camera: RenderCamera::framing(Vec3::splat(-150.0), Vec3::splat(150.0), 0.7),
                options: RenderOptions {
                    width: 48,
                    height: 27,
                    samples: 2,
                    ..RenderOptions::default()
                },
                ball,
                lamp,
                paint,
                textures,
            };
            room.evaluated.update(&room.doc.scene);
            room
        }

        /// The scene now, taking over what it can.
        fn scene(&mut self, kept: Option<Kept>) -> RenderScene {
            self.evaluated.update(&self.doc.scene);
            let texturing = Texturing {
                materials: self.doc.scene.materials(),
                pictures: &self.pictures,
                camera: self.camera,
                aspect: 16.0 / 9.0,
                cameras: &[],
                displacement_budget: 100_000,
            };
            RenderScene::textured_after(&self.evaluated, &texturing, kept)
        }

        fn paint(&mut self, edit: impl FnOnce(&mut Material)) {
            edit(self.doc.scene.materials_mut().get_mut(self.paint).unwrap());
        }

        fn tag(&mut self, edit: impl FnOnce(&mut MaterialTag)) {
            for tag in &mut self.doc.scene.get_mut(self.ball).unwrap().data.tags {
                if let Tag::Material(tag) = tag {
                    edit(tag);
                    return;
                }
            }
        }
    }

    /// Puts the tables that were left out of `packed` back in from `earlier`.
    fn complete(mut packed: Packed, earlier: &Packed) -> Packed {
        let same = std::mem::take(&mut packed.same);
        if same.nodes {
            assert!(packed.nodes.is_empty());
            packed.nodes.clone_from(&earlier.nodes);
        }
        if same.triangles {
            assert!(packed.triangles.is_empty());
            packed.triangles.clone_from(&earlier.triangles);
        }
        if same.normals {
            assert!(packed.normals.is_empty());
            packed.normals.clone_from(&earlier.normals);
        }
        if same.looks {
            assert!(!same.corners && packed.objects.is_empty());
            assert!(packed.details.is_empty() && packed.pictures.is_empty());
            packed.objects.clone_from(&earlier.objects);
            packed.details.clone_from(&earlier.details);
            packed.corner_rows = earlier.corner_rows;
            packed.pictures.clone_from(&earlier.pictures);
        }
        if same.corners {
            let behind = earlier.details.len() - packed.corner_rows;
            packed.details.extend_from_slice(&earlier.details[behind..]);
        }
        packed
    }

    /// One change after another: what is taken over, and that it makes no
    /// difference to the picture nor to what a graphics card gets.
    #[test]
    fn only_what_changed_is_made_again() {
        type Change = (&'static str, fn(&mut Room), bool, bool);
        let changes: [Change; 14] = [
            ("nothing", |_| {}, true, true),
            ("a colour", |r| r.paint(|m| m.color = [0.9, 0.1, 0.1]), true, true),
            ("glass", |r| r.paint(|m| m.transmission = 1.0), true, true),
            (
                "a light",
                |r| {
                    let node = r.doc.scene.get_mut(r.lamp).unwrap();
                    node.data.transform.position.x += 90.0;
                    if let ObjectKind::Light { light_type, .. } = &mut node.data.kind {
                        *light_type = LightType::Spot;
                    }
                },
                true,
                true,
            ),
            ("glowing", |r| r.paint(|m| m.emission = [0.5; 3]), true, true),
            (
                "a picture",
                |r| {
                    let texture = r.textures[0];
                    r.paint(|m| *m.map_mut(Channel::BaseColor) = Some(TextureSlot::new(texture)));
                },
                true,
                false,
            ),
            (
                "another picture",
                |r| {
                    let texture = r.textures[1];
                    r.paint(|m| *m.map_mut(Channel::BaseColor) = Some(TextureSlot::new(texture)));
                },
                true,
                true,
            ),
            (
                "its projection",
                |r| r.tag(|tag| tag.projection = Projection::Box),
                true,
                false,
            ),
            (
                "a picture of normals",
                |r| {
                    let texture = r.textures[1];
                    r.paint(|m| *m.map_mut(Channel::Normal) = Some(TextureSlot::new(texture)));
                },
                true,
                false,
            ),
            (
                "relief",
                |r| {
                    let texture = r.textures[0];
                    r.paint(|m| {
                        *m.map_mut(Channel::Bump) = Some(TextureSlot::new(texture));
                        (m.displace, m.bump_height, m.displacement_level) = (true, 8.0, 1);
                    });
                },
                false,
                false,
            ),
            ("its height", |r| r.paint(|m| m.bump_height = 4.0), false, false),
            (
                "a colour under it",
                |r| r.paint(|m| m.color = [0.2, 0.3, 0.9]),
                true,
                true,
            ),
            (
                "a place",
                |r| {
                    r.doc.scene.get_mut(r.ball).unwrap().data.transform.position.y += 20.0;
                },
                false,
                false,
            ),
            (
                "one object less",
                |r| {
                    r.doc.scene.remove(r.ball);
                },
                false,
                false,
            ),
        ];
        let mut room = Room::new();
        let mut last = room.scene(None);
        let mut with_corners_left_out = 0;
        let (mut packed, mut origin): (Packed, Origin) = last.packed_after(&room.camera, &room.options, None);
        for (what, change, shape, corners) in changes {
            change(&mut room);
            let scene = room.scene(Some(last.kept()));
            assert_eq!(
                Arc::ptr_eq(&scene.kept().shape, &last.kept().shape),
                shape,
                "{what}: the shape"
            );
            assert_eq!(
                Arc::ptr_eq(&scene.kept().corners, &last.kept().corners),
                corners,
                "{what}: the corners"
            );
            let fresh = room.scene(None);
            let (camera, options) = (room.camera, room.options);
            let picture = |scene: &RenderScene| render(scene, &camera, &options).pixels;
            assert_eq!(picture(&scene), picture(&fresh), "{what}: the picture");
            let (next, now) = scene.packed_after(&camera, &options, Some(&origin));
            assert_eq!(next.same.nodes, shape, "{what}: the hierarchy is left out");
            assert!(!next.same.looks, "{what}: another scene");
            // The first picture brings the first corners' data into the table.
            assert!(!next.same.corners || corners, "{what}: what corners have is left out");
            with_corners_left_out += u32::from(next.same.corners && next.corner_rows > 0);
            let next = complete(next, &packed);
            assert_eq!(
                format!("{next:?}"),
                format!("{:?}", fresh.packed(&camera, &options)),
                "{what}: packed"
            );
            (last, packed, origin) = (scene, next, now);
        }
        assert_eq!(with_corners_left_out, 2, "another picture, a colour under relief");
        // The camera alone: only numbers.
        room.camera.world.w_axis.x += 30.0;
        let (next, _) = last.packed_after(&room.camera, &room.options, Some(&origin));
        assert!(next.same.nodes && next.same.triangles && next.same.normals && next.same.looks);
        let next = complete(next, &packed);
        assert_eq!(
            format!("{next:?}"),
            format!("{:?}", last.packed(&room.camera, &room.options))
        );
    }

    #[test]
    fn a_shutter_over_a_still_scene_builds_it_once() {
        let mut room = Room::new();
        let first = room.scene(None);
        let kept = first.kept();
        let second = room.scene(Some(kept.clone()));
        let (scene, still) = RenderScene::moving(vec![first, second], 0);
        assert!(Arc::ptr_eq(&scene.kept().shape, &kept.shape) && still == 0);
        // Rays still have their moments, as when something else moves.
        assert!(scene.is_moving() && scene.moments() == 0);
        assert!(!scene.packed(&room.camera, &room.options).moving);

        // Something that moves is not taken for what it was at one moment.
        let first = room.scene(None);
        room.doc.scene.get_mut(room.ball).unwrap().data.transform.position.x += 10.0;
        let second = room.scene(Some(first.kept()));
        let (scene, _) = RenderScene::moving(vec![first, second], 0);
        assert!(scene.moments() == 2 && scene.kept().sources.is_none());
        let after = room.scene(Some(scene.kept()));
        assert!(!Arc::ptr_eq(&after.kept().shape, &scene.kept().shape));
    }
}
