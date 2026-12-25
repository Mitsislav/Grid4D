//! The trial another renderer passes before its pictures are trusted (the
//! graphics card, see `docs/reference/render-gpu.md`): a small scene with
//! every kind of surface and light it renders, and how far apart two pictures
//! of a scene are. Drivers build a shader wrong now and then without saying
//! so, and a picture that is a little wrong is worse than none.

use glam::Vec3;
use grid4d_eval::EvaluatedScene;
use grid4d_scene::{
    AreaShape, Document, LightDetails, LightShadow, LightType, LinkMode, Linking, Material, MaterialTag, Node, NodeId,
    ObjectKind, Tag, Transform,
};

use crate::{Adaptive, Image, PassLayer, Pictures, RenderCamera, RenderOptions, RenderScene, Texturing};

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

/// Every kind of light with every shape and shadow, one of them not lighting
/// an object, over a matte floor, glass, metal, coated plastic, a glowing ball
/// and one that is cut out. Rendered with adaptive sampling at a small size.
#[must_use]
pub fn scene() -> (RenderScene, RenderCamera, RenderOptions) {
    let mut doc = Document::new("proof");
    let red = add_objects(&mut doc);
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
        pictures: &Pictures::new(),
        camera,
        aspect: 16.0 / 9.0,
        cameras: &[],
        displacement_budget: options.displacement_budget,
    };
    (RenderScene::textured(&evaluated, &texturing), camera, options)
}

/// The objects; returns the red one, which some lights leave out.
fn add_objects(doc: &mut Document) -> NodeId {
    let mut add = |kind: ObjectKind, at: Vec3, edit: &dyn Fn(&mut Material)| {
        let mut material = Material::new("Material");
        material.color = [0.6, 0.6, 0.6];
        material.roughness = 0.6;
        edit(&mut material);
        let id = doc.scene.materials_mut().insert(material);
        let mut node = Node::new("Object", kind).with_position(at);
        node.data.tags = vec![Tag::Material(MaterialTag::new(Some(id)))];
        doc.scene.insert(node)
    };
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

fn add_lights(doc: &mut Document, red: NodeId) {
    let mut light = |light_type, details, shadow, intensity, linking, transform| {
        let kind = ObjectKind::Light {
            color: [1.0, 0.95, 0.9],
            intensity,
            light_type,
            details,
            shadow,
            linking,
            group: String::new(),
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
    fn a_picture_is_itself_and_a_small_fault_is_not_rounding() {
        let (scene, camera, options) = scene();
        assert!(scene.packed(&camera, &options).is_ok(), "the card can render it");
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
