//! The trial another renderer passes before its pictures are trusted (the
//! graphics card, see `docs/reference/render-gpu.md`): small scenes with
//! everything it renders, and how far apart two pictures of a scene are.
//! Drivers build a shader wrong now and then without saying so, and a picture
//! that is a little wrong is worse than none.

use std::sync::Arc;

use glam::{Mat4, Vec3, camera::rh};
use grid4d_eval::EvaluatedScene;
use grid4d_geom::PolyMesh;
use grid4d_scene::{
    AreaShape, Channel, Document, Environment, LightDetails, LightShadow, LightType, LinkMode, Linking, Material,
    MaterialTag, MeshHandle, Node, NodeId, ObjectKind, PictureChannel, Projection, Sky, SunPlacement, Tag, Texture,
    TextureId, TextureSlot, Transform, VertexColour,
};
use half::f16;

use crate::{
    Adaptive, CameraProjection, Image, PassLayer, Picture, Pictures, RenderCamera, RenderOptions, RenderScene, Texels,
    Texturing, ThinLens,
};

/// How far apart two pictures of the same scene are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Apart {
    /// The share of pixels (0 – 1) more than 2 levels of 255 apart.
    pub off: f64,
    /// How much brighter the first is on average (a share of the second).
    pub brighter: f64,
    /// Of the pass that differs most, the share of values more than a
    /// hundredth apart.
    pub passes: f64,
}

impl Apart {
    /// The most that rounding explains: 10 times what was measured, a
    /// fifteenth of what a glass shadow without its tint gives.
    pub const OFF: f64 = 0.002;
    pub const BRIGHTER: f64 = 0.0005;

    /// `got` compared with `expected`. Pictures of another size, or with other
    /// passes, have nothing in common.
    #[must_use]
    pub fn of(got: &Image, expected: &Image) -> Self {
        let names = |image: &Image| image.passes.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        if (got.width, got.height) != (expected.width, expected.height) || names(got) != names(expected) {
            return Self {
                off: 1.0,
                brighter: f64::INFINITY,
                passes: 1.0,
            };
        }
        let (a, b) = (got.to_rgb8(), expected.to_rgb8());
        let pairs = a.as_chunks::<3>().0.iter().zip(b.as_chunks::<3>().0);
        let off = pairs
            .filter(|(x, y)| x.iter().zip(*y).any(|(x, y)| x.abs_diff(*y) > 2))
            .count();
        let layers = got.passes.iter().zip(&expected.passes);
        Self {
            off: share(off, expected.pixels.len()),
            brighter: brightness(got) / brightness(expected).max(1e-12) - 1.0,
            passes: layers.map(|(a, b)| values_apart(a, b)).fold(0.0, f64::max),
        }
    }

    /// Whether rounding explains it all.
    #[must_use]
    pub fn is_rounding(&self) -> bool {
        self.off <= Self::OFF && self.brighter.abs() < Self::BRIGHTER && self.passes <= Self::OFF
    }
}

fn share(part: usize, whole: usize) -> f64 {
    let number = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    number(part) / number(whole).max(1.0)
}

/// The sum of a picture's linear values.
fn brightness(image: &Image) -> f64 {
    let values = image.pixels.iter().flat_map(|p| p.iter().take(3));
    values.map(|&v| f64::from(v)).sum()
}

/// The share of a pass's values that are more than a hundredth apart (for
/// large ones: a hundredth of themselves).
fn values_apart(a: &PassLayer, b: &PassLayer) -> f64 {
    let apart = a.values.iter().zip(&b.values).filter(|(a, b)| {
        let near = (*a - *b).abs() <= 0.01 * b.abs().max(1.0);
        // Nothing met: the same infinity in both; never "not a number".
        !(near || a == b)
    });
    share(apart.count(), b.values.len())
}

/// All the trials: [`scene`]; under a Sky, seen by a camera that moves,
/// through a lens with blades; inside an Environment's picture, through a round
/// lens; the same with things that move; [`waxen`].
#[must_use]
pub fn scenes() -> Vec<(RenderScene, RenderCamera, RenderOptions)> {
    vec![
        scene(),
        surrounded(true, false),
        surrounded(false, false),
        surrounded(false, true),
        waxen(),
    ]
}

/// Every kind of light with every shape and shadow, one of them not lighting
/// an object, over a matte floor, glass, metal, coated plastic, a glowing ball
/// and one that is cut out; and pictures on every channel, stored and
/// projected in every way ([`add_pictured`]). Rendered with adaptive sampling
/// at a small size.
#[must_use]
pub fn scene() -> (RenderScene, RenderCamera, RenderOptions) {
    let mut doc = Document::new("proof");
    let red = add_objects(&mut doc);
    let pictures = add_pictured(&mut doc);
    add_lights(&mut doc, red);
    let camera = RenderCamera::framing(Vec3::new(-200.0, 0.0, -160.0), Vec3::new(220.0, 110.0, 120.0), 0.75);
    let options = RenderOptions {
        width: 160,
        height: 90,
        samples: 16,
        bounces: 3,
        adaptive: Some(Adaptive {
            min_samples: 8,
            threshold: 0.05,
        }),
        ..RenderOptions::default()
    };
    let mut evaluated = EvaluatedScene::for_render();
    evaluated.update(&doc.scene);
    let texturing = Texturing {
        materials: doc.scene.materials(),
        pictures: &pictures,
        camera,
        aspect: 16.0 / 9.0,
        cameras: &[],
        displacement_budget: options.displacement_budget,
    };
    (RenderScene::textured(&evaluated, &texturing), camera, options)
}

/// Things that scatter light inside: wax, some with a coat, half of it glass, with
/// a picture and with holes; beside glass and metal, under a grey surround, a
/// soft light and one that is seen, each in a light group of its own.
#[must_use]
pub fn waxen() -> (RenderScene, RenderCamera, RenderOptions) {
    let mut doc = Document::new("proof");
    let mut pictures = Pictures::new();
    let mut picture = |doc: &mut Document, picture: Option<Picture>| {
        let id = doc.scene.textures_mut().insert(Texture::linked("trial.png".into()));
        if let Some(picture) = picture {
            pictures.insert(id, Arc::new(picture));
        }
        id
    };
    let patches = texels(6, 3, |x, y| {
        [noise(x, y, 1) / 2 + 120, noise(x, y, 2) / 2 + 100, noise(x, y, 3), 255]
    });
    let patches = picture(&mut doc, Picture::new(6, 3, Texels::Srgb8(patches.into())));
    let holes = texels(4, 4, |x, y| [if (x + y) % 4 == 0 { 0 } else { 255 }; 4]);
    let holes = picture(&mut doc, Picture::new(4, 4, Texels::Linear8(holes.into())));

    let sphere = |radius: f32| ObjectKind::Sphere { radius, segments: 32 };
    let floor = ObjectKind::Plane {
        width: 700.0,
        depth: 500.0,
        width_segments: 1,
        depth_segments: 1,
    };
    add_object(&mut doc, floor, Vec3::ZERO, |_| {});
    add_object(&mut doc, sphere(42.0), Vec3::new(-125.0, 43.0, 30.0), |m| {
        m.color = [0.9, 0.7, 0.45];
        m.roughness = 0.4;
        m.subsurface = 1.0;
        m.subsurface_radius = [3.0, 1.5, 0.8];
        m.subsurface_scale = 2.0;
    });
    // Its own colour inside, a coat over it, partly glass.
    add_object(&mut doc, sphere(36.0), Vec3::new(-30.0, 37.0, 70.0), |m| {
        m.color = [0.5, 0.8, 0.6];
        m.roughness = 0.2;
        m.transmission = 0.3;
        m.clearcoat = 1.0;
        m.subsurface = 0.6;
        m.subsurface_color = Some([0.9, 0.3, 0.2]);
        m.subsurface_radius = [10.0, 4.0, 2.0];
    });
    let block = ObjectKind::Cube {
        size: Vec3::new(60.0, 80.0, 20.0),
        segments: [1; 3],
    };
    add_object(&mut doc, block, Vec3::new(50.0, 41.0, 20.0), |m| {
        *m.map_mut(Channel::BaseColor) = Some(TextureSlot::new(patches));
        *m.map_mut(Channel::Opacity) = Some(TextureSlot::new(holes));
        m.subsurface = 0.7;
        m.subsurface_radius = [8.0, 8.0, 8.0];
    });
    add_object(&mut doc, sphere(30.0), Vec3::new(130.0, 31.0, 60.0), |m| {
        m.color = [0.8, 0.95, 0.9];
        m.roughness = 0.1;
        m.transmission = 1.0;
    });
    add_object(&mut doc, sphere(45.0), Vec3::new(140.0, 46.0, -80.0), |m| {
        m.color = [0.9, 0.75, 0.5];
        m.roughness = 0.2;
        m.metallic = 1.0;
    });
    add_object(&mut doc, sphere(10.0), Vec3::new(20.0, 11.0, 120.0), |m| {
        m.emission = [2.0, 1.4, 0.6];
    });
    doc.scene.insert(Node::new(
        "Around",
        ObjectKind::Environment(Environment {
            intensity: 0.3,
            group: "Room".to_owned(),
            ..Environment::default()
        }),
    ));
    let mut light = |light_type, details, intensity, group: &str, transform| {
        let kind = ObjectKind::Light {
            color: [1.0, 0.95, 0.9],
            intensity,
            light_type,
            details,
            shadow: LightShadow::Area,
            linking: Linking::default(),
            group: group.to_owned(),
        };
        doc.scene.insert(Node::new("Light", kind).with_transform(transform));
    };
    let at = |x: f32, y: f32, z: f32| Transform::from_position(Vec3::new(x, y, z));
    let plain = LightDetails::default();
    light(LightType::Omni, plain, 0.35, "Key", at(180.0, 260.0, 200.0));
    let window = LightDetails {
        area_shape: AreaShape::Rectangle,
        area_size: [120.0, 90.0],
        area_visible: true,
        two_sided: true,
        ..plain
    };
    // Behind them, turned towards the camera.
    let behind = at(-90.0, 110.0, -170.0).with_rotation_deg(Vec3::new(180.0, 0.0, 0.0));
    light(LightType::Area, window, 0.25, "Rim", behind);

    let camera = RenderCamera::framing(Vec3::new(-190.0, 0.0, -160.0), Vec3::new(200.0, 110.0, 130.0), 0.75);
    let options = RenderOptions {
        width: 160,
        height: 90,
        samples: 16,
        bounces: 2,
        ..RenderOptions::default()
    };
    let mut evaluated = EvaluatedScene::for_render();
    evaluated.update(&doc.scene);
    let texturing = Texturing {
        materials: doc.scene.materials(),
        pictures: &pictures,
        camera,
        aspect: 16.0 / 9.0,
        cameras: &[],
        displacement_budget: options.displacement_budget,
    };
    (RenderScene::textured(&evaluated, &texturing), camera, options)
}

/// A few things under a Sky or inside an Environment's picture, without any
/// other light but a glowing ball. If they are `moving`: a block with holes
/// that turns, a ring that rolls by, and the ball, which grows on its way.
#[must_use]
pub fn surrounded(sky: bool, moving: bool) -> (RenderScene, RenderCamera, RenderOptions) {
    let mut doc = Document::new("proof");
    let mut pictures = Pictures::new();
    let mut picture = |doc: &mut Document, picture: Option<Picture>| {
        let id = doc.scene.textures_mut().insert(Texture::linked("trial.exr".into()));
        if let Some(picture) = picture {
            pictures.insert(id, Arc::new(picture));
        }
        id
    };
    let around = if sky {
        ObjectKind::Sky(Sky {
            placement: SunPlacement::Angles,
            elevation: 0.7,
            azimuth: 2.4,
            ..Sky::default()
        })
    } else {
        // Dim patches and a lamp, on a floor that is nearly black.
        let values = (0..16u32).flat_map(|y| {
            (0..32u32).flat_map(move |x| {
                let dim = |salt| f32::from(noise(x / 3, y / 2, salt)) / if y < 9 { 400.0 } else { 4000.0 };
                let lamp = (20..23).contains(&x) && (4..6).contains(&y);
                let color = if lamp {
                    [14.0, 13.0, 11.0]
                } else {
                    [dim(1), dim(2), dim(3)]
                };
                [color[0], color[1], color[2], 1.0].map(f16::from_f32)
            })
        });
        let panorama = Picture::new(32, 16, Texels::Half(values.collect()));
        ObjectKind::Environment(Environment {
            texture: Some(picture(&mut doc, panorama)),
            rotation: 0.8,
            // Things that move are seen before nothing.
            visible: !moving,
            ..Environment::default()
        })
    };
    let holes = texels(4, 4, |x, y| [if (x + y) % 2 == 0 { 0 } else { 255 }; 4]);
    let holes = picture(&mut doc, Picture::new(4, 4, Texels::Linear8(holes.into())));
    doc.scene.insert(Node::new("Around", around));

    let mut add = |kind: ObjectKind, at: Vec3, edit: &dyn Fn(&mut Material)| add_object(&mut doc, kind, at, edit);
    let sphere = |radius: f32| ObjectKind::Sphere { radius, segments: 32 };
    let floor = ObjectKind::Plane {
        width: 700.0,
        depth: 500.0,
        width_segments: 1,
        depth_segments: 1,
    };
    add(floor, Vec3::ZERO, &|_| {});
    add(sphere(45.0), Vec3::new(-120.0, 46.0, 40.0), &|m| {
        m.color = [0.6, 0.9, 0.95];
        m.roughness = 0.1;
        m.transmission = 1.0;
    });
    add(sphere(40.0), Vec3::new(120.0, 41.0, -60.0), &|m| {
        m.color = [0.9, 0.75, 0.5];
        m.roughness = 0.2;
        m.metallic = 1.0;
    });
    let block = ObjectKind::Cube {
        size: Vec3::new(70.0, 80.0, 50.0),
        segments: [1; 3],
    };
    let block = add(block, Vec3::new(-10.0, 48.0, -70.0), &|m| {
        m.color = [0.75, 0.2, 0.15];
        *m.map_mut(Channel::Opacity) = Some(TextureSlot {
            tiling: [1.5, 1.0],
            ..TextureSlot::new(holes)
        });
    });
    let ring = ObjectKind::Torus {
        ring_radius: 32.0,
        pipe_radius: 11.0,
        ring_segments: 32,
        pipe_segments: 16,
    };
    let ring = add(ring, Vec3::new(20.0, 60.0, 70.0), &|m| {
        m.color = [0.2, 0.35, 0.8];
        m.clearcoat = 1.0;
    });
    let lamp = add(sphere(12.0), Vec3::new(100.0, 25.0, 90.0), &|m| {
        m.emission = [2.0, 1.4, 0.6];
    });

    let place = |doc: &mut Document, id: NodeId, change: &dyn Fn(&mut Transform)| {
        if let Some(node) = doc.scene.get_mut(id) {
            change(&mut node.data.transform);
        }
    };
    let eye = |x: f32| {
        let eye = Vec3::new(x, 150.0, 420.0);
        rh::view::look_at_mat4(eye, Vec3::new(0.0, 40.0, 0.0), Vec3::Y).inverse()
    };
    let camera = RenderCamera {
        lens: Some(ThinLens {
            radius: 4.0,
            focus_distance: 380.0,
            blades: if sky { 6 } else { 0 },
            rotation: 0.3,
        }),
        end: (sky || moving).then(|| eye(12.0) * Mat4::from_rotation_z(0.03)),
        ..RenderCamera::still(eye(0.0), CameraProjection::Perspective { fov_y: 0.6 })
    };
    let options = RenderOptions {
        width: 160,
        height: 90,
        samples: 16,
        bounces: 2,
        ..RenderOptions::default()
    };
    let times: &[f32] = if moving { &[0.0, 0.5, 1.0] } else { &[0.5] };
    let moments = times.iter().map(|&time| {
        place(&mut doc, block, &|t| t.rotation.x = 0.3 + 0.5 * time);
        place(&mut doc, ring, &|t| {
            t.position.x = 20.0 + 40.0 * time;
            t.rotation.y = 0.4 + time;
        });
        place(&mut doc, lamp, &|t| {
            t.position.y = 25.0 + 30.0 * time;
            t.scale = Vec3::splat(1.0 + time);
        });
        let mut evaluated = EvaluatedScene::for_render();
        evaluated.update(&doc.scene);
        let texturing = Texturing {
            materials: doc.scene.materials(),
            pictures: &pictures,
            camera,
            aspect: 16.0 / 9.0,
            cameras: &[],
            displacement_budget: options.displacement_budget,
        };
        RenderScene::textured(&evaluated, &texturing)
    });
    let (scene, _) = RenderScene::moving(moments.collect(), times.len() / 2);
    (scene, camera, options)
}

/// An object with a material of its own, a rough grey one before `edit`.
fn add_object(doc: &mut Document, kind: ObjectKind, at: Vec3, edit: impl Fn(&mut Material)) -> NodeId {
    let mut material = Material::new("Material");
    material.color = [0.6, 0.6, 0.6];
    material.roughness = 0.6;
    edit(&mut material);
    let id = doc.scene.materials_mut().insert(material);
    let mut node = Node::new("Object", kind).with_position(at);
    node.data.tags = vec![Tag::Material(MaterialTag::new(Some(id)))];
    doc.scene.insert(node)
}

/// The objects; returns the red one, which some lights leave out.
fn add_objects(doc: &mut Document) -> NodeId {
    let mut add = |kind: ObjectKind, at: Vec3, edit: &dyn Fn(&mut Material)| add_object(doc, kind, at, edit);
    let sphere = |radius: f32| ObjectKind::Sphere { radius, segments: 32 };
    let floor = ObjectKind::Plane {
        width: 900.0,
        depth: 900.0,
        width_segments: 1,
        depth_segments: 1,
    };
    add(floor, Vec3::ZERO, &|_| {});
    let red = add(sphere(45.0), Vec3::new(-110.0, 45.0, 20.0), &|m| {
        m.color = [0.7, 0.1, 0.08];
        m.clearcoat = 0.8;
    });
    add(sphere(40.0), Vec3::new(0.0, 40.0, 60.0), &|m| {
        m.color = [0.55, 0.95, 0.75];
        m.roughness = 0.1;
        m.transmission = 0.9;
    });
    add(sphere(50.0), Vec3::new(110.0, 50.0, 0.0), &|m| {
        m.color = [0.9, 0.7, 0.35];
        m.roughness = 0.25;
        m.metallic = 1.0;
    });
    add(sphere(14.0), Vec3::new(-55.0, 14.0, 95.0), &|m| {
        m.emission = [1.5, 0.9, 0.4];
    });
    // In front of everything, but not there.
    add(sphere(60.0), Vec3::new(40.0, 60.0, 150.0), &|m| m.opacity = 0.0);
    red
}

/// A number from 0 to 255 that looks like chance.
fn noise(x: u32, y: u32, salt: u32) -> u8 {
    let mixed = (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ salt.wrapping_mul(2_147_483_647))
        .wrapping_mul(1_274_126_177);
    (mixed ^ (mixed >> 15)).to_le_bytes()[2]
}

/// The bytes of a `width` × `height` picture made by `texel(x, y)`.
fn texels(width: u32, height: u32, texel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let places = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
    places.flat_map(|(x, y)| texel(x, y)).collect()
}

/// Objects whose materials read pictures: each channel, colour and grey, as
/// sRGB, data and half floats, wider than high, through the object's own
/// coordinates, a Box and a camera; layers that let the ones below show;
/// Normal and Bump pictures; a vertex colour.
fn add_pictured(doc: &mut Document) -> Pictures {
    let mut pictures = Pictures::new();
    let mut add = |doc: &mut Document, width: u32, height: u32, texels: Texels| -> TextureId {
        let id = doc.scene.textures_mut().insert(Texture::linked("trial.png".into()));
        if let Some(picture) = Picture::new(width, height, texels) {
            pictures.insert(id, Arc::new(picture));
        }
        id
    };
    let of = |v: Vec<u8>| -> Arc<[u8]> { v.into() };
    // Patches of colour, 8 × 4.
    let patches = texels(8, 4, |x, y| {
        [noise(x, y, 1), noise(x, y, 2) / 2 + 60, noise(x, y, 3), 255]
    });
    let patches = add(doc, 8, 4, Texels::Srgb8(of(patches)));
    // Different data in each channel.
    let data = texels(6, 7, |x, y| [4, 5, 6, 7].map(|salt| noise(x, y, salt)));
    let data = add(doc, 6, 7, Texels::Linear8(of(data)));
    // Spots of grey light brighter than white, as half floats.
    let bright = (0..25u32).flat_map(|i| {
        let v = f16::from_f32(if i % 3 == 0 { 3.0 } else { 0.05 });
        [v, v, v, f16::ONE]
    });
    let bright = add(doc, 5, 5, Texels::Half(bright.collect()));
    // Bends to all sides.
    let bends = texels(5, 5, |x, y| {
        [noise(x, y, 8) / 2 + 64, noise(x, y, 9) / 2 + 64, 220, 255]
    });
    let bends = add(doc, 5, 5, Texels::Linear8(of(bends)));

    let slot = |texture: TextureId, tiling: [f32; 2], source: PictureChannel| TextureSlot {
        tiling,
        source,
        ..TextureSlot::new(texture)
    };
    let (red, green) = (PictureChannel::Red, PictureChannel::Green);
    let (blue, alpha) = (PictureChannel::Blue, PictureChannel::Alpha);
    let material = |doc: &mut Document, slots: &[(Channel, TextureSlot)], edit: &dyn Fn(&mut Material)| {
        let mut material = Material::new("Pictured");
        for &(channel, slot) in slots {
            *material.map_mut(channel) = Some(slot);
        }
        edit(&mut material);
        MaterialTag::new(Some(doc.scene.materials_mut().insert(material)))
    };
    // Patches of colour that shine differently, coated and bent.
    let glazed = material(
        doc,
        &[
            (Channel::BaseColor, slot(patches, [3.0, 2.0], red)),
            (Channel::Roughness, slot(data, [2.0, 2.0], green)),
            (Channel::Metallic, slot(data, [1.0, 1.0], blue)),
            (Channel::Specular, slot(data, [-1.0, 1.0], alpha)),
            (Channel::Clearcoat, slot(data, [1.5, 1.0], red)),
            (Channel::Normal, slot(bends, [4.0, 3.0], red)),
        ],
        &|_| {},
    );
    // Holes in it, a bumpy layer with holes of its own below it.
    let holes = |texture, source| TextureSlot {
        offset: [0.2, 0.1],
        ..slot(texture, [2.0, 2.0], source)
    };
    let sheet = material(doc, &[(Channel::Opacity, holes(data, green))], &|m| {
        m.color = [0.2, 0.5, 0.8];
        m.roughness = 0.4;
    });
    let bumpy = material(
        doc,
        &[
            (Channel::Bump, slot(data, [2.0, 1.0], red)),
            (Channel::Opacity, holes(data, alpha)),
        ],
        &|m| {
            m.color = [0.8, 0.75, 0.6];
            m.bump_height = 4.0;
        },
    );
    // Glass in patches, half as clear as its picture says.
    let window = TextureSlot {
        strength: 0.5,
        range: [1.0, 0.1],
        ..slot(data, [2.0, 2.0], red)
    };
    let window = material(doc, &[(Channel::Transmission, window)], &|m| {
        m.color = [0.95, 0.7, 0.6];
        m.roughness = 0.2;
        m.transmission = 1.0;
    });
    let lamp = material(doc, &[(Channel::Emission, slot(bright, [1.0, 1.0], red))], &|m| {
        m.color = [0.1, 0.1, 0.1];
        m.emission = [0.9, 0.6, 0.3];
    });
    let screen = material(doc, &[(Channel::Emission, slot(patches, [1.0, 1.0], red))], &|m| {
        m.emission_strength = 0.8;
    });
    let bent = material(doc, &[(Channel::Normal, slot(bends, [6.0, 4.0], red))], &|m| {
        m.normal_strength = 0.7;
        m.roughness = 0.3;
    });
    let painted = material(doc, &[], &|m| m.vertex_colour = VertexColour::DEFAULT_NAME.to_owned());

    let through = |tag: MaterialTag, projection: Projection| MaterialTag { projection, ..tag };
    let mut place = |kind: ObjectKind, at: Transform, tags: Vec<Tag>| {
        let mut node = Node::new("Pictured", kind).with_transform(at);
        node.data.tags = tags;
        doc.scene.insert(node);
    };
    let at = |x: f32, y: f32, z: f32| Transform::from_position(Vec3::new(x, y, z));
    let cube = |x: f32, y: f32, z: f32| ObjectKind::Cube {
        size: Vec3::new(x, y, z),
        segments: [1; 3],
    };
    let ball = ObjectKind::Sphere {
        radius: 30.0,
        segments: 24,
    };
    // Nothing touches the floor: which of two surfaces in one place a ray
    // meets first is a matter of rounding, which differs between devices.
    place(ball, at(-175.0, 31.0, 80.0), vec![Tag::Material(glazed)]);
    place(
        cube(70.0, 90.0, 40.0),
        at(-40.0, 46.0, -50.0).with_rotation_deg(Vec3::new(25.0, 0.0, 0.0)),
        vec![
            Tag::Material(through(bumpy, Projection::Box)),
            Tag::Material(through(sheet, Projection::Camera)),
        ],
    );
    place(
        cube(50.0, 70.0, 12.0),
        at(185.0, 36.0, 60.0),
        vec![Tag::Material(window)],
    );
    place(cube(30.0, 30.0, 30.0), at(60.0, 16.0, 100.0), vec![Tag::Material(lamp)]);
    place(
        cube(60.0, 34.0, 4.0),
        at(30.0, 110.0, -90.0),
        vec![Tag::Material(through(screen, Projection::Flat))],
    );
    place(
        cube(60.0, 60.0, 60.0),
        at(190.0, 31.0, -50.0).with_rotation_deg(Vec3::new(-30.0, 0.0, 0.0)),
        vec![Tag::Material(through(bent, Projection::Camera))],
    );
    // A tent with a colour at each point.
    let points = [
        (-30.0, 0.0, 30.0),
        (30.0, 0.0, 30.0),
        (0.0, 0.0, -30.0),
        (0.0, 55.0, 0.0),
    ];
    let faces = [[0u32, 1, 3], [1, 2, 3], [2, 0, 3]];
    if let Ok(tent) = PolyMesh::from_faces(points.map(Vec3::from).to_vec(), faces) {
        let mut colours = VertexColour::white(4);
        for (i, colour) in [[1.0, 0.1, 0.1, 1.0], [0.1, 1.0, 0.2, 0.8], [0.2, 0.2, 1.0, 1.0]]
            .into_iter()
            .enumerate()
        {
            if let Some(value) = colours.values.get_mut(i) {
                *value = colour;
            }
        }
        let tent = ObjectKind::polygon(MeshHandle::new(tent));
        place(
            tent,
            at(-120.0, 1.0, 130.0),
            vec![Tag::VertexColour(colours), Tag::Material(painted)],
        );
    }
    pictures
}

fn add_lights(doc: &mut Document, red: NodeId) {
    // One after the other: no group, and two that have names.
    let mut groups = ["", "Key", "Fill"].into_iter().cycle();
    let mut light = |light_type, details, shadow, intensity, linking, transform| {
        let kind = ObjectKind::Light {
            color: [1.0, 0.95, 0.9],
            intensity,
            light_type,
            details,
            shadow,
            linking,
            group: groups.next().unwrap_or_default().to_owned(),
        };
        doc.scene.insert(Node::new("Light", kind).with_transform(transform));
    };
    let at = |x: f32, y: f32, z: f32| Transform::from_position(Vec3::new(x, y, z));
    let turned = |x: f32, y: f32, z: f32, h: f32, p: f32| at(x, y, z).with_rotation_deg(Vec3::new(h, p, 0.0));
    let plain = LightDetails::default();
    let area = |area_shape, area_size, area_visible, two_sided| LightDetails {
        area_shape,
        area_size,
        area_visible,
        two_sided,
        ..plain
    };
    let open = Linking::default;
    let not_red = || Linking {
        mode: LinkMode::Exclude,
        objects: vec![red],
    };
    let (soft, sharp) = (LightShadow::Area, LightShadow::Raytraced);
    light(
        LightType::Omni,
        plain,
        LightShadow::ShadowMaps,
        0.15,
        open(),
        at(-200.0, 300.0, 200.0),
    );
    light(
        LightType::Spot,
        plain,
        sharp,
        0.3,
        not_red(),
        turned(0.0, 400.0, 100.0, 0.0, -75.0),
    );
    light(
        LightType::Infinite,
        plain,
        soft,
        0.15,
        open(),
        turned(0.0, 0.0, 0.0, 40.0, -50.0),
    );
    light(
        LightType::Area,
        area(AreaShape::Rectangle, [160.0, 100.0], true, true),
        soft,
        0.2,
        open(),
        turned(-300.0, 150.0, 0.0, -90.0, 0.0),
    );
    light(
        LightType::Area,
        area(AreaShape::Disc, [90.0, 90.0], false, false),
        soft,
        0.2,
        open(),
        turned(150.0, 350.0, 0.0, 0.0, -90.0),
    );
    light(
        LightType::Area,
        area(AreaShape::Sphere, [30.0, 30.0], true, false),
        soft,
        0.05,
        not_red(),
        at(210.0, 60.0, -120.0),
    );
    light(
        LightType::Area,
        area(AreaShape::Tube, [8.0, 160.0], true, false),
        LightShadow::None,
        0.05,
        open(),
        turned(0.0, 15.0, -160.0, 90.0, 0.0),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render;

    #[test]
    fn every_trial_can_be_packed_and_shows_something_else() {
        let trials: Vec<_> = scenes()
            .iter()
            .map(|(scene, camera, options)| {
                let packed = scene.packed(camera, options);
                ((packed.moving, packed.scattering), render(scene, camera, options))
            })
            .collect();
        assert_eq!(
            trials.iter().map(|t| t.0).collect::<Vec<_>>(),
            [
                (false, false),
                (false, false),
                (false, false),
                (true, false),
                (false, true)
            ]
        );
        for (i, (_, a)) in trials.iter().enumerate() {
            for (_, b) in &trials[i + 1..] {
                assert!(Apart::of(a, b).off > 0.2);
            }
        }
    }

    #[test]
    fn a_picture_is_itself_and_a_small_fault_is_not_rounding() {
        let (scene, camera, options) = scene();
        let picture = render(&scene, &camera, &options);
        assert_eq!(Apart::of(&picture, &picture), Apart::default());
        assert!(Apart::of(&picture, &picture).is_rounding());

        // Half a percent darker in a corner; one pixel in a hundred wrong; not a number.
        let mut darker = picture.clone();
        for pixel in darker.pixels.iter_mut().skip(8000) {
            *pixel = pixel.map(|v| v * 0.995);
        }
        assert!(!Apart::of(&darker, &picture).is_rounding());
        let mut specks = picture.clone();
        for pixel in specks.pixels.iter_mut().step_by(100) {
            *pixel = [0.0; 4];
        }
        assert!(!Apart::of(&specks, &picture).is_rounding());
        let mut broken = picture.clone();
        broken.pixels[4000][1] = f32::NAN;
        assert!(!Apart::of(&broken, &picture).is_rounding());
        assert!(!Apart::of(&Image::new(3, 2), &picture).is_rounding());
    }
}
