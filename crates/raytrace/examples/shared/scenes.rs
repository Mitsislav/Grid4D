//! The render budget's scenes and how pictures are compared: shared by the
//! `budget` example here and `compare` in `grid4d-raytrace-gpu`.

use std::{error::Error, fs::File, io::BufWriter, path::Path, sync::Arc, time::Duration};

use glam::{Mat4, Vec3, camera::rh};
use grid4d_eval::EvaluatedScene;
use grid4d_raytrace::{
    CameraProjection, Image, Picture, Pictures, RenderCamera, RenderOptions, RenderScene, Texels, Texturing, ThinLens,
};
use grid4d_scene::{
    Channel, Document, Falloff, LightDetails, LightShadow, LightType, Material, MaterialTag, Node, ObjectKind,
    Projection, Sky, SunPlacement, Tag, Texture, TextureId, TextureSlot, Transform,
};

/// A reference scene: its document, camera and bounces.
pub struct Scene {
    pub name: &'static str,
    pub doc: Document,
    pub camera: RenderCamera,
    pub bounces: u32,
    /// The pictures its materials read.
    pub pictures: Pictures,
    /// Where things are at the moments of the shutter interval; empty: they
    /// stand still.
    pub moments: Vec<Document>,
}

fn looking(eye: Vec3, target: Vec3, fov_y_deg: f32) -> RenderCamera {
    RenderCamera {
        world: rh::view::look_at_mat4(eye, target, Vec3::Y).inverse(),
        projection: CameraProjection::Perspective {
            fov_y: fov_y_deg.to_radians(),
        },
        lens: None,
        end: None,
    }
}

/// Adds `kind`, placed by `transform`, with `material` (named after it).
fn add(doc: &mut Document, kind: ObjectKind, transform: Transform, material: Material) {
    let id = doc.scene.materials_mut().insert(material);
    let mut node = Node::new(material_name(doc, id), kind).with_transform(transform);
    node.data.tags = vec![Tag::Material(MaterialTag::new(Some(id)))];
    doc.scene.insert(node);
}

fn material_name(doc: &Document, id: grid4d_scene::MaterialId) -> String {
    doc.scene
        .materials()
        .get(id)
        .map_or_else(|| "Object".to_owned(), |m| m.name.clone())
}

fn material(name: &str, color: [f32; 3], roughness: f32, edit: impl FnOnce(&mut Material)) -> Material {
    let mut material = Material::new(name);
    material.color = color;
    material.roughness = roughness;
    edit(&mut material);
    material
}

fn light(kind: LightType, intensity: f32, shadow: LightShadow, details: LightDetails) -> ObjectKind {
    ObjectKind::Light {
        color: [1.0, 0.96, 0.9],
        intensity,
        light_type: kind,
        details,
        shadow,
        linking: grid4d_scene::Linking::default(),
        group: String::new(),
    }
}

fn at(position: Vec3) -> Transform {
    Transform::from_position(position)
}

/// The demo scene through its camera (1.1's first reference picture).
pub fn demo() -> Scene {
    let doc = Document::with_demo_scene();
    let (id, fov) = doc
        .scene
        .iter()
        .find_map(|(id, node)| match node.data.kind {
            ObjectKind::Camera { fov_y_deg, .. } => Some((id, fov_y_deg)),
            _ => None,
        })
        .unwrap_or_default();
    let camera = RenderCamera {
        world: doc.scene.world_matrix(id),
        projection: CameraProjection::Perspective {
            fov_y: fov.to_radians(),
        },
        lens: None,
        end: None,
    };
    Scene {
        name: "demo",
        doc,
        camera,
        bounces: 2,
        pictures: Pictures::new(),
        moments: Vec::new(),
    }
}

/// A product on a sweep: glass, polished and brushed metal, a coated
/// plastic, a soft key light, a glowing panel (lights only through bounces in
/// 1.1).
pub fn studio() -> Scene {
    let mut doc = Document::new("studio");
    let grey = |name| material(name, [0.6, 0.6, 0.62], 0.7, |_| {});
    add(
        &mut doc,
        ObjectKind::Plane {
            width: 1200.0,
            depth: 1200.0,
            width_segments: 1,
            depth_segments: 1,
        },
        at(Vec3::ZERO),
        grey("Floor"),
    );
    add(
        &mut doc,
        ObjectKind::Plane {
            width: 1200.0,
            depth: 600.0,
            width_segments: 1,
            depth_segments: 1,
        },
        Transform::from_position(Vec3::new(0.0, 300.0, -300.0)).with_rotation_deg(Vec3::new(0.0, 90.0, 0.0)),
        grey("Backdrop"),
    );
    add(
        &mut doc,
        ObjectKind::Sphere {
            radius: 60.0,
            segments: 64,
        },
        at(Vec3::new(-110.0, 60.0, 40.0)),
        material("Glass", [0.95, 0.97, 1.0], 0.02, |m| m.transmission = 1.0),
    );
    add(
        &mut doc,
        ObjectKind::Torus {
            ring_radius: 55.0,
            pipe_radius: 18.0,
            ring_segments: 64,
            pipe_segments: 24,
        },
        Transform::from_position(Vec3::new(30.0, 18.0, 70.0)),
        material("Brushed", [0.9, 0.7, 0.45], 0.35, |m| m.metallic = 1.0),
    );
    add(
        &mut doc,
        ObjectKind::Cylinder {
            radius: 35.0,
            height: 160.0,
            rotation_segments: 64,
            height_segments: 1,
        },
        at(Vec3::new(140.0, 80.0, -40.0)),
        material("Chrome", [0.95, 0.95, 0.95], 0.05, |m| m.metallic = 1.0),
    );
    add(
        &mut doc,
        ObjectKind::Cube {
            size: Vec3::new(90.0, 90.0, 90.0),
            segments: [1, 1, 1],
        },
        Transform::from_position(Vec3::new(-10.0, 45.0, -110.0)).with_rotation_deg(Vec3::new(25.0, 0.0, 0.0)),
        material("Coated", [0.7, 0.08, 0.05], 0.6, |m| m.clearcoat = 1.0),
    );
    add(
        &mut doc,
        ObjectKind::Plane {
            width: 200.0,
            depth: 80.0,
            width_segments: 1,
            depth_segments: 1,
        },
        Transform::from_position(Vec3::new(-250.0, 260.0, 150.0)).with_rotation_deg(Vec3::new(-60.0, 0.0, -110.0)),
        material("Panel", [0.0; 3], 1.0, |m| {
            m.emission = [1.0, 0.95, 0.85];
            m.emission_strength = 4.0;
        }),
    );
    let mut details = LightDetails {
        outer_angle_deg: 50.0,
        inner_angle_deg: 20.0,
        ..LightDetails::default()
    };
    details.falloff = Falloff::None;
    doc.scene.insert(
        Node::new("Key", light(LightType::Spot, 1.4, LightShadow::Area, details)).with_transform(
            Transform::from_position(Vec3::new(260.0, 420.0, 320.0)).with_rotation_deg(Vec3::new(38.0, -45.0, 0.0)),
        ),
    );
    Scene {
        name: "studio",
        doc,
        camera: looking(Vec3::new(40.0, 170.0, 520.0), Vec3::new(10.0, 50.0, 0.0), 35.0),
        bounces: 4,
        pictures: Pictures::new(),
        moments: Vec::new(),
    }
}

/// A closed room lit by one small soft lamp: almost all light is bounced.
pub fn interior() -> Scene {
    let mut doc = Document::new("interior");
    add(
        &mut doc,
        ObjectKind::Cube {
            size: Vec3::new(800.0, 300.0, 800.0),
            segments: [1, 1, 1],
        },
        at(Vec3::new(0.0, 150.0, 0.0)),
        material("Walls", [0.8, 0.78, 0.72], 0.9, |_| {}),
    );
    add(
        &mut doc,
        ObjectKind::Cube {
            size: Vec3::new(200.0, 80.0, 100.0),
            segments: [1, 1, 1],
        },
        at(Vec3::new(-120.0, 40.0, -200.0)),
        material("Sofa", [0.15, 0.3, 0.55], 0.8, |_| {}),
    );
    add(
        &mut doc,
        ObjectKind::Cylinder {
            radius: 60.0,
            height: 70.0,
            rotation_segments: 48,
            height_segments: 1,
        },
        at(Vec3::new(120.0, 35.0, 20.0)),
        material("Table", [0.55, 0.35, 0.2], 0.4, |_| {}),
    );
    add(
        &mut doc,
        ObjectKind::Sphere {
            radius: 25.0,
            segments: 32,
        },
        at(Vec3::new(120.0, 95.0, 20.0)),
        material("Vase", [0.9, 0.85, 0.2], 0.25, |m| m.metallic = 1.0),
    );
    let details = LightDetails {
        falloff: Falloff::InverseSquare,
        radius: 250.0,
        ..LightDetails::default()
    };
    doc.scene.insert(
        Node::new("Lamp", light(LightType::Omni, 0.5, LightShadow::Area, details))
            .with_transform(at(Vec3::new(-200.0, 260.0, 150.0))),
    );
    Scene {
        name: "interior",
        doc,
        camera: looking(Vec3::new(330.0, 170.0, 330.0), Vec3::new(-60.0, 70.0, -120.0), 60.0),
        bounces: 4,
        pictures: Pictures::new(),
        moments: Vec::new(),
    }
}

/// One sphere of about a million triangles on a floor in the sun.
pub fn dense() -> Scene {
    let mut doc = Document::new("dense");
    add(
        &mut doc,
        ObjectKind::Plane {
            width: 1000.0,
            depth: 1000.0,
            width_segments: 1,
            depth_segments: 1,
        },
        at(Vec3::ZERO),
        material("Floor", [0.5, 0.5, 0.5], 0.8, |_| {}),
    );
    add(
        &mut doc,
        ObjectKind::Sphere {
            radius: 100.0,
            segments: 1000,
        },
        at(Vec3::new(0.0, 100.0, 0.0)),
        material("Ball", [0.7, 0.4, 0.3], 0.4, |_| {}),
    );
    doc.scene.insert(
        Node::new(
            "Sun",
            light(
                LightType::Infinite,
                1.2,
                LightShadow::ShadowMaps,
                LightDetails::default(),
            ),
        )
        .with_transform(Transform::default().with_rotation_deg(Vec3::new(30.0, -50.0, 0.0))),
    );
    Scene {
        name: "dense",
        doc,
        camera: looking(Vec3::new(180.0, 200.0, 320.0), Vec3::new(0.0, 80.0, 0.0), 40.0),
        bounces: 2,
        pictures: Pictures::new(),
        moments: Vec::new(),
    }
}

/// A side of the pictures of [`pictured`], in texels.
const SIDE: u32 = 2048;

/// Adds a [`SIDE`] × [`SIDE`] picture made by `texel(x, y)`.
fn painted(scene: &mut Scene, srgb: bool, texel: impl Fn(u32, u32) -> [u8; 4]) -> TextureId {
    let places = (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y)));
    let bytes: Vec<u8> = places.flat_map(|(x, y)| texel(x, y)).collect();
    let texels = if srgb {
        Texels::Srgb8(bytes.into())
    } else {
        Texels::Linear8(bytes.into())
    };
    let id = scene
        .doc
        .scene
        .textures_mut()
        .insert(Texture::linked("painted.png".into()));
    if let Some(picture) = Picture::new(SIDE, SIDE, texels) {
        scene.pictures.insert(id, Arc::new(picture));
    }
    id
}

/// A courtyard full of pictures of 2048 × 2048: a floor of planks (colour,
/// roughness and bends, tiled), a plastered wall (bumps), a coated ball, a
/// crate with a label that has holes, and 1 500 leaves cut out of squares, in
/// the sun.
pub fn pictured() -> Scene {
    let mut scene = Scene {
        name: "pictures",
        doc: Document::new("pictures"),
        camera: looking(Vec3::new(260.0, 190.0, 520.0), Vec3::new(-10.0, 80.0, -40.0), 42.0),
        bounces: 3,
        pictures: Pictures::new(),
        moments: Vec::new(),
    };
    let speck = |x: u32, y: u32| {
        let mixed = (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263)).wrapping_mul(1_274_126_177);
        u32::from((mixed ^ (mixed >> 15)).to_le_bytes()[2])
    };
    let byte = |v: u32| u8::try_from(v).unwrap_or(u8::MAX);
    // Specks `cell` texels wide that run into each other, 0 to 255.
    let soft = |x: u32, y: u32, cell: u32| {
        let mix = |a: u32, b: u32, at: u32| (a * (cell - at) + b * at) / cell;
        let (i, j) = (x / cell, y / cell);
        let row = |j: u32| mix(speck(i, j), speck(i + 1, j), x % cell);
        mix(row(j), row(j + 1), y % cell)
    };
    let wood = painted(&mut scene, true, |x, y| {
        let gap = y % 256 < 6;
        let shade = if gap {
            30
        } else {
            110 + (y / 256 % 3) * 25 + speck(x / 64, y) / 8
        };
        [byte(shade), byte(shade * 3 / 4), byte(shade / 2), 255]
    });
    let worn = painted(&mut scene, false, |x, y| {
        let v = byte(90 + soft(x, y, 40) / 2);
        [v, v, v, 255]
    });
    let grooves = painted(&mut scene, false, |_, y| {
        let up = match y % 256 {
            0..6 => 40,
            6..12 => 215,
            _ => 128,
        };
        [128, up, 230, 255]
    });
    let plaster = painted(&mut scene, false, |x, y| {
        let v = byte(soft(x, y, 24) / 3 + soft(x, y, 90) * 2 / 3);
        [v, v, v, 255]
    });
    let round = |x: u32, y: u32| i64::from(x).pow(2) + i64::from(y).pow(2);
    let holes = painted(&mut scene, false, |x, y| {
        let inside = round((x % 512).abs_diff(256), (y % 512).abs_diff(256)) < 180 * 180;
        let v = if inside { 0 } else { 255 };
        [v, v, v, 255]
    });
    let leaf = painted(&mut scene, true, |x, y| {
        // Two arcs that meet: a leaf from corner to corner.
        let inside = round(x, SIDE - y) < 1900 * 1900 && round(SIDE - x, y) < 1900 * 1900;
        [
            40,
            byte(110 + speck(x / 8, y / 8) / 4),
            30,
            if inside { 255 } else { 0 },
        ]
    });
    let slot = |texture: TextureId, tiling: f32| TextureSlot {
        tiling: [tiling; 2],
        ..TextureSlot::new(texture)
    };
    let mut place = |kind: ObjectKind, transform: Transform, tags: Vec<(Projection, Material)>| {
        let tags = tags.into_iter().map(|(projection, material)| {
            let id = scene.doc.scene.materials_mut().insert(material);
            Tag::Material(MaterialTag {
                projection,
                ..MaterialTag::new(Some(id))
            })
        });
        let tags = tags.collect();
        let mut node = Node::new("Object", kind).with_transform(transform);
        node.data.tags = tags;
        scene.doc.scene.insert(node);
    };
    let plane = |width: f32, depth: f32| ObjectKind::Plane {
        width,
        depth,
        width_segments: 1,
        depth_segments: 1,
    };
    place(
        plane(1400.0, 1400.0),
        at(Vec3::ZERO),
        vec![(
            Projection::Uv,
            material("Planks", [1.0; 3], 0.5, |m| {
                *m.map_mut(Channel::BaseColor) = Some(slot(wood, 6.0));
                *m.map_mut(Channel::Roughness) = Some(slot(worn, 6.0));
                *m.map_mut(Channel::Normal) = Some(slot(grooves, 6.0));
            }),
        )],
    );
    place(
        plane(1400.0, 500.0),
        at(Vec3::new(0.0, 250.0, -260.0)).with_rotation_deg(Vec3::new(0.0, 90.0, 0.0)),
        vec![(
            Projection::Uv,
            material("Plaster", [0.75, 0.7, 0.62], 0.9, |m| {
                m.bump_height = 1.0;
                *m.map_mut(Channel::Bump) = Some(slot(plaster, 1.0));
            }),
        )],
    );
    place(
        ObjectKind::Sphere {
            radius: 60.0,
            segments: 64,
        },
        at(Vec3::new(120.0, 61.0, 60.0)),
        vec![(
            Projection::Uv,
            material("Coated", [0.6, 0.12, 0.08], 0.5, |m| {
                m.clearcoat = 1.0;
                *m.map_mut(Channel::Roughness) = Some(slot(worn, 1.0));
                *m.map_mut(Channel::Metallic) = Some(slot(holes, 2.0));
            }),
        )],
    );
    place(
        ObjectKind::Cube {
            size: Vec3::new(130.0, 110.0, 110.0),
            segments: [1, 1, 1],
        },
        at(Vec3::new(-150.0, 56.0, -20.0)).with_rotation_deg(Vec3::new(20.0, 0.0, 0.0)),
        vec![
            (
                Projection::Box,
                material("Crate", [1.0; 3], 0.6, |m| {
                    *m.map_mut(Channel::BaseColor) = Some(slot(wood, 1.0));
                }),
            ),
            (
                Projection::Uv,
                material("Label", [0.1, 0.25, 0.5], 0.3, |m| {
                    *m.map_mut(Channel::Opacity) = Some(slot(holes, 1.0));
                }),
            ),
        ],
    );
    let green = scene
        .doc
        .scene
        .materials_mut()
        .insert(material("Leaf", [1.0; 3], 0.5, |m| {
            *m.map_mut(Channel::BaseColor) = Some(slot(leaf, 1.0));
            *m.map_mut(Channel::Opacity) = Some(TextureSlot {
                source: grid4d_scene::PictureChannel::Alpha,
                ..slot(leaf, 1.0)
            });
        }));
    for i in 0..1500u32 {
        let chance = |salt: u32| speck(i, salt) as f32 / 255.0;
        let turned = Vec3::new(chance(1) * 360.0, chance(2) * 180.0, 0.0);
        let (angle, height) = (chance(3) * std::f32::consts::TAU, chance(4));
        let reach = 90.0 * (1.0 - height * 0.7) * chance(5).sqrt();
        let to = Vec3::new(
            angle.cos() * reach - 10.0,
            40.0 + height * 190.0,
            angle.sin() * reach - 110.0,
        );
        let mut node = Node::new("Leaf", plane(22.0, 22.0)).with_transform(at(to).with_rotation_deg(turned));
        node.data.tags = vec![Tag::Material(MaterialTag::new(Some(green)))];
        scene.doc.scene.insert(node);
    }
    scene.doc.scene.insert(
        Node::new(
            "Sun",
            light(LightType::Infinite, 1.6, LightShadow::Area, LightDetails::default()),
        )
        .with_transform(Transform::default().with_rotation_deg(Vec3::new(35.0, -48.0, 0.0))),
    );
    scene
}

/// [`studio`] with its ring, its glass ball and its box made of wax.
pub fn wax() -> Scene {
    let mut scene = studio();
    let ids: Vec<_> = scene.doc.scene.materials().iter().map(|(id, _)| id).collect();
    for id in ids {
        if let Some(material) = scene.doc.scene.materials_mut().get_mut(id)
            && ["Glass", "Brushed", "Coated"].contains(&material.name.as_str())
        {
            material.transmission = 0.0;
            material.metallic = 0.0;
            material.subsurface = 1.0;
            material.subsurface_radius = [6.0, 3.0, 2.0];
        }
    }
    scene.name = "wax";
    scene
}

/// The things of [`studio`] outdoors: a Sky instead of its lights, and a lens
/// that is sharp at the glass ball.
pub fn daylight() -> Scene {
    let mut scene = studio();
    let indoors = ["Key", "Panel", "Backdrop"];
    let lights: Vec<_> = scene
        .doc
        .scene
        .iter()
        .filter(|(_, node)| indoors.contains(&node.data.name.as_str()))
        .map(|(id, _)| id)
        .collect();
    for id in lights {
        scene.doc.scene.remove(id);
    }
    let sky = Sky {
        placement: SunPlacement::Angles,
        elevation: 0.75,
        azimuth: 2.3,
        ..Sky::default()
    };
    scene.doc.scene.insert(Node::new("Sky", ObjectKind::Sky(sky)));
    scene.camera.lens = Some(ThinLens {
        radius: 6.0,
        focus_distance: 500.0,
        blades: 6,
        rotation: 0.2,
    });
    scene.name = "daylight";
    scene
}

/// [`daylight`] with everything but the floor on its way, and the camera too.
pub fn motion() -> Scene {
    let mut scene = daylight();
    let moving: Vec<_> = scene
        .doc
        .scene
        .iter()
        .filter(|(_, node)| !matches!(node.data.name.as_str(), "Floor" | "Sky"))
        .map(|(id, _)| id)
        .collect();
    for time in [0.0, 0.5, 1.0] {
        for &id in &moving {
            if let Some(node) = scene.doc.scene.get_mut(id) {
                node.data.transform.position.x += time * 12.0;
                node.data.transform.rotation.x += time * 0.2;
            }
        }
        scene.moments.push(scene.doc.clone());
    }
    scene.camera.end = Some(Mat4::from_translation(Vec3::new(4.0, 0.0, 0.0)) * scene.camera.world);
    scene.name = "motion";
    scene
}

pub fn build(scene: &Scene, aspect: f32) -> RenderScene {
    let at = |doc: &Document| {
        let mut evaluated = EvaluatedScene::for_render();
        evaluated.update(&doc.scene);
        let texturing = Texturing {
            materials: doc.scene.materials(),
            pictures: &scene.pictures,
            camera: scene.camera,
            aspect,
            cameras: &[],
            displacement_budget: 20_000_000,
        };
        RenderScene::textured(&evaluated, &texturing)
    };
    if scene.moments.is_empty() {
        return at(&scene.doc);
    }
    let middle = scene.moments.len() / 2;
    RenderScene::moving(scene.moments.iter().map(at).collect(), middle).0
}

pub fn options(scene: &Scene, width: u32, height: u32, samples: u32, seed: u32) -> RenderOptions {
    RenderOptions {
        width,
        height,
        samples,
        bounces: scene.bounces,
        seed,
        auto_light: true,
        clamp_indirect: true,
        emissive_lights: true,
        adaptive: None,
        region: None,
        displacement_budget: 20_000_000,
    }
}

/// Root mean square difference of two pictures' 8-bit sRGB values.
pub fn rmse(a: &Image, b: &Image) -> f64 {
    let (a, b) = (a.to_rgb8(), b.to_rgb8());
    let sum: f64 = a
        .iter()
        .zip(&b)
        .map(|(x, y)| {
            let d = f64::from(*x) - f64::from(*y);
            d * d
        })
        .sum();
    (sum / a.len().max(1) as f64).sqrt()
}

pub fn save(image: &Image, path: &Path) -> Result<(), Box<dyn Error>> {
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path)?), image.width, image.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&image.to_rgb8())?;
    Ok(())
}

pub fn ms(d: Duration) -> String {
    if d.as_secs_f64() >= 10.0 {
        format!("{:.1} s", d.as_secs_f64())
    } else {
        format!("{:.0} ms", d.as_secs_f64() * 1000.0)
    }
}
