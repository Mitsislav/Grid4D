//! Scenes with pictures that more than one renderer's tests render: the
//! reference pictures here, and the graphics card's in `grid4d-raytrace-gpu`.

use std::sync::Arc;

use glam::Vec3;
use grid4d_eval::EvaluatedScene;
use grid4d_raytrace::{Kept, Picture, Pictures, RenderCamera, RenderOptions, RenderScene, Texels, Texturing};
use grid4d_scene::{
    Channel, Document, Influence, Joint, LightDetails, LightShadow, LightType, Material, MaterialTag, MeshHandle, Node,
    NodeId, ObjectKind, ObjectKindTag, Projection, Sky, Tag, Texture, TextureId, TextureSlot, Transform, Weights,
};

/// A `size` × `size` picture made by `texel(x, y)`.
pub fn picture(size: u32, srgb: bool, texel: impl Fn(u32, u32) -> [u8; 4]) -> Arc<Picture> {
    let bytes: Vec<u8> = (0..size)
        .flat_map(|y| (0..size).map(move |x| (x, y)))
        .flat_map(|(x, y)| texel(x, y))
        .collect();
    let texels = if srgb {
        Texels::Srgb8(bytes.into())
    } else {
        Texels::Linear8(bytes.into())
    };
    Arc::new(Picture::new(size, size, texels).expect("a whole picture"))
}

/// Adds a texture named `name` with `picture` and returns its slot.
pub fn add(doc: &mut Document, pictures: &mut Pictures, name: &str, picture: Arc<Picture>) -> (TextureId, TextureSlot) {
    let id = doc.scene.textures_mut().insert(Texture::linked(name.into()));
    pictures.insert(id, picture);
    (id, TextureSlot::new(id))
}

/// A tube bound to three joints and bent by them, on a floor. Returns the
/// tube's id too.
pub fn bent_scene() -> (Document, NodeId) {
    let mut doc = Document::new("Bent");
    let mesh = grid4d_geom::primitives::cylinder(18.0, 160.0, 24, 16);
    let mut above: Option<NodeId> = None;
    let mut influences = Vec::new();
    for i in 0..3u8 {
        let mut joint = Node::new("Joint", ObjectKind::Joint(Joint::default()));
        joint.data.transform.position = Vec3::Y * if i == 0 { -80.0 } else { 55.0 };
        // H first: it bends where the others twist.
        joint.data.transform.rotation = Vec3::new(0.3, 0.6, 0.0);
        let along = f32::from(i) * 55.0 - 80.0;
        let id = match above {
            Some(above) => doc.scene.insert_child(above, joint).ok(),
            None => Some(doc.scene.insert(joint)),
        };
        above = id;
        let weight = |p: &Vec3| (1.0 - (p.y - along).abs() / 80.0).max(0.0);
        influences.push(Influence {
            object: id,
            bind: glam::Mat4::from_translation(Vec3::Y * -along),
            weights: mesh.points().iter().map(weight).collect::<Vec<_>>().as_slice().into(),
            locked: false,
        });
    }
    let mut tube = Node::new("Tube", ObjectKind::polygon(MeshHandle::new(mesh)));
    tube.data.tags = vec![Tag::Weights(Weights::new(influences).into())];
    let tube = doc.scene.insert(tube);
    let skin = Node::new("Skin", ObjectKindTag::Skin.default_kind());
    let _ = doc.scene.insert_child(tube, skin);
    let floor = ObjectKind::Plane {
        width: 600.0,
        depth: 600.0,
        width_segments: 1,
        depth_segments: 1,
    };
    doc.scene
        .insert(Node::new("Floor", floor).with_position(Vec3::Y * -90.0));
    (doc, tube)
}

pub fn tagged(kind: ObjectKind, position: Vec3, tags: Vec<MaterialTag>) -> Node {
    let mut node = Node::new("Object", kind).with_position(position);
    node.data.tags = tags.into_iter().map(Tag::Material).collect();
    node
}

/// A floor of checked tiles, a planked box with a round label over it, a
/// bumpy coated ball and a glass block, in one sun with soft shadows.
pub fn textured_scene() -> (Document, Pictures) {
    let mut doc = Document::new("textured");
    let mut pictures = Pictures::new();
    let checker = picture(8, true, |x, y| {
        if (x + y) % 2 == 0 {
            [200, 190, 170, 255]
        } else {
            [70, 80, 95, 255]
        }
    });
    let planks = picture(16, true, |x, y| {
        let shade = u8::try_from(140 + (y / 4) * 20 + (x % 5) * 3).unwrap_or(255);
        [shade, shade / 2 + 30, shade / 4 + 10, 255]
    });
    let disc = picture(16, false, |x, y| {
        let (dx, dy) = (
            f32::from(u8::try_from(x).unwrap_or(0)) - 7.5,
            f32::from(u8::try_from(y).unwrap_or(0)) - 7.5,
        );
        let inside = dx * dx + dy * dy < 36.0;
        [if inside { 255 } else { 0 }, 0, 0, 255]
    });
    let ridges = picture(16, false, |x, _| {
        let v = u8::try_from((x % 4) * 80).unwrap_or(255);
        [v, v, v, 255]
    });

    // The floor: tiles tiled four times across.
    let (_, mut slot) = add(&mut doc, &mut pictures, "checker.png", checker);
    slot.tiling = [4.0, 4.0];
    let mut floor = Material::new("Floor");
    floor.roughness = 0.8;
    *floor.map_mut(Channel::BaseColor) = Some(slot);
    let floor = doc.scene.materials_mut().insert(floor);
    doc.scene.insert(tagged(
        ObjectKind::Plane {
            width: 800.0,
            depth: 800.0,
            width_segments: 1,
            depth_segments: 1,
        },
        Vec3::ZERO,
        vec![MaterialTag::new(Some(floor))],
    ));

    // A box in planks (Box projection) with a red label on each side (its UVs,
    // cut out round).
    let (_, slot) = add(&mut doc, &mut pictures, "planks.png", planks);
    let mut wood = Material::new("Wood");
    wood.roughness = 0.6;
    *wood.map_mut(Channel::BaseColor) = Some(slot);
    let wood = doc.scene.materials_mut().insert(wood);
    let (_, slot) = add(&mut doc, &mut pictures, "disc.png", disc);
    let mut label = Material::new("Label");
    label.color = [0.8, 0.05, 0.03];
    label.roughness = 0.3;
    *label.map_mut(Channel::Opacity) = Some(slot);
    let label = doc.scene.materials_mut().insert(label);
    let mut planked = MaterialTag::new(Some(wood));
    planked.projection = Projection::Box;
    let stuck = MaterialTag::new(Some(label));
    doc.scene.insert(tagged(
        ObjectKind::Cube {
            size: Vec3::new(160.0, 120.0, 120.0),
            segments: [1, 1, 1],
        },
        Vec3::new(-170.0, 60.0, 0.0),
        vec![planked, stuck],
    ));

    // A ball with ridges (Bump) under a clear coat.
    let (_, mut slot) = add(&mut doc, &mut pictures, "ridges.png", ridges);
    slot.tiling = [3.0, 1.0];
    let mut ball = Material::new("Ball");
    ball.color = [0.05, 0.25, 0.6];
    ball.roughness = 0.7;
    ball.bump_height = 6.0;
    ball.clearcoat = 1.0;
    *ball.map_mut(Channel::Bump) = Some(slot);
    let ball = doc.scene.materials_mut().insert(ball);
    doc.scene.insert(tagged(
        ObjectKind::Sphere {
            radius: 70.0,
            segments: 32,
        },
        Vec3::new(60.0, 70.0, 40.0),
        vec![MaterialTag::new(Some(ball))],
    ));

    // A block of tinted glass.
    let mut glass = Material::new("Glass");
    glass.color = [0.75, 0.95, 0.85];
    glass.roughness = 0.05;
    glass.transmission = 1.0;
    let glass = doc.scene.materials_mut().insert(glass);
    doc.scene.insert(tagged(
        ObjectKind::Cube {
            size: Vec3::new(80.0, 160.0, 80.0),
            segments: [1, 1, 1],
        },
        Vec3::new(220.0, 80.0, -60.0),
        vec![MaterialTag::new(Some(glass))],
    ));

    let sun = ObjectKind::Light {
        color: [1.0; 3],
        intensity: 1.2,
        light_type: LightType::Infinite,
        details: LightDetails::default(),
        shadow: LightShadow::Raytraced,
        linking: grid4d_scene::Linking::default(),
        group: String::new(),
    };
    doc.scene.insert(
        Node::new("Sun", sun).with_transform(Transform::default().with_rotation_deg(Vec3::new(30.0, -55.0, 0.0))),
    );

    (doc, pictures)
}

/// [`textured_scene`] as its reference picture shows it.
pub fn textured_view(doc: &Document, pictures: &Pictures) -> (RenderScene, RenderCamera, RenderOptions) {
    textured_view_after(doc, pictures, None)
}

/// The same, taking over what it can from an earlier scene.
pub fn textured_view_after(
    doc: &Document,
    pictures: &Pictures,
    kept: Option<Kept>,
) -> (RenderScene, RenderCamera, RenderOptions) {
    let mut evaluated = EvaluatedScene::for_render();
    evaluated.update(&doc.scene);
    let camera = RenderCamera::framing(Vec3::new(-180.0, 0.0, -60.0), Vec3::new(200.0, 120.0, 60.0), 0.7);
    let options = RenderOptions {
        width: 160,
        height: 90,
        samples: 16,
        bounces: 3,
        seed: 0,
        auto_light: false,
        clamp_indirect: true,
        emissive_lights: true,
        adaptive: None,
        region: None,
        displacement_budget: 20_000_000,
    };
    let texturing = Texturing {
        materials: doc.scene.materials(),
        pictures,
        camera,
        aspect: 160.0 / 90.0,
        cameras: &[],
        displacement_budget: 20_000_000,
    };
    let scene = RenderScene::textured_after(&evaluated, &texturing, kept);
    (scene, camera, options)
}

/// A brick pavement whose height picture displaces it (bricks up, mortar
/// down), lit low from the side so the bricks cast shadows, a ball on it.
pub fn bricks_scene() -> (Document, Pictures) {
    let mut doc = Document::new("bricks");
    let mut pictures = Pictures::new();
    // 64 × 64: four rows of bricks, every other one shifted half a brick.
    let height = picture(64, false, |x, y| {
        let row = y / 16;
        let shifted = (x + row * 16) % 32;
        let mortar = y % 16 < 2 || shifted < 2;
        let v = if mortar {
            0
        } else {
            200 + u8::try_from((x * 7 + y * 3) % 40).unwrap()
        };
        [v, v, v, 255]
    });
    let (_, mut slot) = add(&mut doc, &mut pictures, "Bricks", height);
    slot.tiling = [6.0, 6.0];
    let mut brick = Material::new("Brick");
    (brick.color, brick.roughness) = ([0.55, 0.22, 0.14], 0.8);
    (brick.displace, brick.bump_height, brick.displacement_level) = (true, 6.0, 8);
    *brick.map_mut(Channel::Bump) = Some(slot);
    let brick = doc.scene.materials_mut().insert(brick);
    doc.scene.insert(tagged(
        ObjectKind::Plane {
            width: 600.0,
            depth: 600.0,
            width_segments: 1,
            depth_segments: 1,
        },
        Vec3::ZERO,
        vec![MaterialTag::new(Some(brick))],
    ));
    let mut grey = Material::new("Grey");
    (grey.color, grey.roughness) = ([0.7, 0.7, 0.7], 0.3);
    let grey = doc.scene.materials_mut().insert(grey);
    doc.scene.insert(tagged(
        ObjectKind::Sphere {
            radius: 40.0,
            segments: 32,
        },
        Vec3::new(40.0, 43.0, 40.0),
        vec![MaterialTag::new(Some(grey))],
    ));
    let place = glam::camera::rh::view::look_at_mat4(Vec3::new(-400.0, 90.0, 100.0), Vec3::ZERO, Vec3::Y).inverse();
    doc.scene.insert(
        Node::new(
            "Low Sun",
            ObjectKind::Light {
                color: [1.0, 0.95, 0.85],
                intensity: 2.0,
                light_type: LightType::Infinite,
                details: LightDetails::default(),
                shadow: LightShadow::Raytraced,
                linking: grid4d_scene::Linking::default(),
                group: String::new(),
            },
        )
        .with_transform(Transform::from_matrix(&place)),
    );
    doc.scene.insert(Node::new(
        "Sky",
        ObjectKind::Sky(Sky {
            sun: false,
            intensity: 0.3,
            ..Sky::default()
        }),
    ));
    (doc, pictures)
}
