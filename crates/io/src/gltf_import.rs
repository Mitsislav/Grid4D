//! glTF 2.0 import (`.gltf` with external or embedded buffers, `.glb`); see
//! `docs/reference/interchange-gltf.md`. Lengths are metres in glTF and
//! centimetres here (× 100); both are right-handed and Y-up.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use glam::{Quat, Vec2, Vec3, Vec4};
use gltf::{
    accessor::{DataType, Dimensions},
    animation::util::ReadOutputs,
    buffer::Source,
    camera::Projection,
    mesh::Mode as PrimitiveMode,
};
use grid4d_geom::PolyMesh;
use grid4d_scene::{
    Channel, ColorSpace, LightDetails, LightType, Material, MaterialId, Materials, MeshHandle, NodeData, ObjectKind,
    PictureChannel, Tag, Texture, TextureId, TextureSlot, TextureSource, Textures, TimeSettings, TimeState, Transform,
};

use crate::{
    IoError,
    import::{ObjectEntry, Objects},
    motion::{self, Keys, Mode, Property},
};

/// glTF metres → Grid4D centimetres.
const UNIT: f32 = 100.0;

/// A glTF mesh, read once: its geometry, its first material's base colour and
/// that material's index; `None` if it has no triangles.
type ReadMesh = Option<(
    MeshHandle,
    Option<[f32; 3]>,
    Option<usize>,
    Option<grid4d_scene::VertexColour>,
)>;

fn invalid(message: impl Into<String>) -> IoError {
    IoError::Invalid(message.into())
}

/// The objects of a glTF file (`bytes`: a `.gltf` JSON or a `.glb` container).
/// External buffers are read relative to `base`, the file's directory; `into`
/// is the time of the document the animation goes in (see [`crate::import`]).
///
/// # Errors
///
/// [`IoError::Invalid`] for broken or unsupported content, [`IoError::Io`] if an
/// external buffer cannot be read.
pub fn import_gltf(bytes: &[u8], base: Option<&Path>, into: Option<TimeSettings>) -> Result<Objects, IoError> {
    let gltf = gltf::Gltf::from_slice(bytes).map_err(|err| invalid(format!("not a valid glTF file: {err}")))?;
    let buffers = load_buffers(&gltf, base)?;
    // Every material of the file, in its order; meshes refer to them by index.
    // Their pictures become textures, one per image and colour space.
    let mut materials = Materials::default();
    let mut pictures = Pictures {
        buffers: &buffers,
        base,
        textures: Textures::default(),
        made: HashMap::new(),
    };
    let material_ids: Vec<MaterialId> = gltf
        .materials()
        .map(|m| {
            let material = read_material(&m, &materials, &mut pictures);
            materials.insert(material)
        })
        .collect();
    let textures = pictures.textures;
    let mut meshes: Vec<Option<ReadMesh>> = vec![None; gltf.meshes().count()];
    let mut visited = vec![false; gltf.nodes().count()];
    // Each node's place in the list below.
    let mut placed: Vec<Option<usize>> = vec![None; visited.len()];
    let mut nodes = Vec::new();

    let roots: Vec<gltf::Node<'_>> = match gltf.default_scene().or_else(|| gltf.scenes().next()) {
        Some(scene) => scene.nodes().collect(),
        // No scene: every node that is nobody's child.
        None => {
            let mut is_child = vec![false; visited.len()];
            for node in gltf.nodes() {
                for child in node.children() {
                    if let Some(flag) = is_child.get_mut(child.index()) {
                        *flag = true;
                    }
                }
            }
            gltf.nodes()
                .filter(|n| !is_child.get(n.index()).copied().unwrap_or(false))
                .collect()
        }
    };
    let mut stack: Vec<(gltf::Node<'_>, Option<usize>)> = roots.into_iter().rev().map(|n| (n, None)).collect();
    while let Some((node, parent)) = stack.pop() {
        // A broken file may reference a node twice (or in a cycle): read it once.
        match visited.get_mut(node.index()) {
            Some(seen) if !*seen => *seen = true,
            _ => continue,
        }
        let index = nodes.len();
        placed[node.index()] = Some(index);
        let mut data = node_data(&node, &buffers, &mut meshes, &material_ids)?;
        crate::import::link_colours(&mut data, &mut materials);
        data.transform = transform(&node)?;
        // A mesh node that is also a camera or light: the other one as a child.
        let extra = data
            .kind
            .tag()
            .eq(&grid4d_scene::ObjectKindTag::Polygon)
            .then(|| camera_or_light(&node))
            .flatten();
        nodes.push(ObjectEntry { parent, data });
        if let Some(kind) = extra {
            let name = kind.tag().label();
            nodes.push(ObjectEntry {
                parent: Some(index),
                data: NodeData::new(name, kind),
            });
        }
        // Children reversed on the stack, so they come out in order.
        let first = stack.len();
        stack.extend(node.children().map(|child| (child, Some(index))));
        stack[first..].reverse();
    }
    let time = read_animations(&gltf, &buffers, &placed, &mut nodes, into)?;
    Ok(Objects {
        nodes,
        materials,
        textures,
        layers: grid4d_scene::Layers::default(),
        sources: Vec::new(),
        time,
        samples: Vec::new(),
    })
}

/// The file's animations as tracks of `nodes` (`placed`: where each glTF node
/// went): the first, then every other that moves none of the same nodes.
/// Returns the time they are on; `None` without any.
fn read_animations(
    gltf: &gltf::Gltf,
    buffers: &[Vec<u8>],
    placed: &[Option<usize>],
    nodes: &mut [ObjectEntry],
    into: Option<TimeSettings>,
) -> Result<Option<TimeSettings>, IoError> {
    let mut channels: Vec<motion::Channel> = Vec::new();
    let mut taken: HashSet<usize> = HashSet::new();
    let mut said = None;
    for animation in gltf.animations() {
        let mut own = Vec::new();
        for channel in animation.channels() {
            let target = channel.target();
            let property = match target.property() {
                gltf::animation::Property::Translation => Property::Translation,
                gltf::animation::Property::Rotation => Property::Rotation,
                gltf::animation::Property::Scale => Property::Scale,
                gltf::animation::Property::MorphTargetWeights => continue,
            };
            // (A node outside the scene was not read.)
            let Some(node) = placed.get(target.node().index()).copied().flatten() else {
                continue;
            };
            let keys = read_keys(&channel, property, buffers)
                .ok_or_else(|| invalid(format!("animation {} has broken keys", animation.index())))?;
            own.push(motion::Channel { node, property, keys });
        }
        if own.iter().any(|c| taken.contains(&c.node)) {
            continue; // another clip for the same objects
        }
        taken.extend(own.iter().map(|c| c.node));
        said = said.or_else(|| said_rate(&animation));
        channels.extend(own);
    }
    let last = channels
        .iter()
        .filter_map(|c| c.keys.times.last().copied())
        .reduce(f32::max);
    let Some(last) = last else { return Ok(None) };
    let time = into.unwrap_or_else(|| {
        let fps = said.unwrap_or_else(|| motion::rate_of(channels.iter().flat_map(|c| &c.keys.times)));
        TimeSettings {
            fps,
            start: 0,
            end: motion::last_frame(last, fps),
            looping: true,
        }
    });
    for channel in &channels {
        if let Some(entry) = nodes.get_mut(channel.node) {
            motion::set_tracks(&mut entry.data, channel.property, &channel.keys, time);
        }
    }
    Ok(Some(time))
}

/// The frame rate a Grid4D export notes in the animation's extras.
fn said_rate(animation: &gltf::Animation<'_>) -> Option<u32> {
    let extras: serde_json::Value = serde_json::from_str(animation.extras().as_ref()?.get()).ok()?;
    let fps = u32::try_from(extras.get("fps")?.as_u64()?).ok()?;
    (1..=TimeState::MAX_FPS).contains(&fps).then_some(fps)
}

/// A channel's keys; `None` if its data is missing, of the wrong type or not
/// finite, or its counts do not match.
fn read_keys(channel: &gltf::animation::Channel<'_>, property: Property, buffers: &[Vec<u8>]) -> Option<Keys> {
    let sampler = channel.sampler();
    // Checked here: the reader takes the types for granted.
    let (input, output) = (sampler.input(), sampler.output());
    let float = |a: &gltf::Accessor<'_>, shape| a.data_type() == DataType::F32 && a.dimensions() == shape;
    let fits = match property {
        Property::Translation | Property::Scale => float(&output, Dimensions::Vec3),
        Property::Rotation => output.dimensions() == Dimensions::Vec4 && output.data_type() != DataType::U32,
    };
    if !float(&input, Dimensions::Scalar) || !fits {
        return None;
    }
    let reader = channel.reader(|buffer| buffers.get(buffer.index()).map(Vec::as_slice));
    let times: Vec<f32> = reader.read_inputs()?.collect();
    let values: Vec<Vec4> = match reader.read_outputs()? {
        ReadOutputs::Translations(values) | ReadOutputs::Scales(values) => {
            values.map(|v| Vec3::from(v).extend(0.0)).collect()
        }
        ReadOutputs::Rotations(values) => values.into_f32().map(Vec4::from).collect(),
        ReadOutputs::MorphTargetWeights(_) => return None,
    };
    let (mode, per_key) = match sampler.interpolation() {
        gltf::animation::Interpolation::Step => (Mode::Step, 1),
        gltf::animation::Interpolation::Linear => (Mode::Linear, 1),
        gltf::animation::Interpolation::CubicSpline => (Mode::Cubic, 3),
    };
    let finite = times.iter().all(|t| t.abs() <= motion::MAX_SECONDS) && values.iter().all(|v| v.is_finite());
    if times.is_empty() || !finite || values.len() != times.len() * per_key {
        return None;
    }
    let values: Vec<Vec4> = values.into_iter().map(|v| motion::from_file(property, v)).collect();
    // Times must go up; files where some repeat or go back exist: in order, the
    // later key of two at one time.
    let mut order: Vec<usize> = (0..times.len()).collect();
    order.sort_by(|&a, &b| times[a].total_cmp(&times[b]));
    let mut kept: Vec<usize> = Vec::with_capacity(order.len());
    for i in order {
        if kept.last().is_some_and(|&last| times[last] == times[i]) {
            kept.pop();
        }
        kept.push(i);
    }
    Some(Keys {
        mode,
        times: kept.iter().map(|&i| times[i]).collect(),
        values: kept
            .iter()
            .flat_map(|&i| values[i * per_key..(i + 1) * per_key].iter().copied())
            .collect(),
    })
}

/// The file's images as the textures materials use, made on first use.
struct Pictures<'a> {
    buffers: &'a [Vec<u8>],
    base: Option<&'a Path>,
    textures: Textures,
    /// By image index and colour space: an image used for colour and for data
    /// is two textures (the colour space belongs to the texture).
    made: HashMap<(usize, bool), Option<TextureId>>,
}

impl Pictures<'_> {
    /// The texture of glTF texture `texture` read as `space`; `None` when its
    /// picture cannot be found (an absolute path, a broken view).
    fn texture(&mut self, texture: &gltf::Texture<'_>, space: ColorSpace) -> Option<TextureId> {
        let image = texture.source();
        let key = (image.index(), space == ColorSpace::Srgb);
        if let Some(&made) = self.made.get(&key) {
            return made;
        }
        let made = self.read(&image, space);
        self.made.insert(key, made);
        made
    }

    fn read(&mut self, image: &gltf::Image<'_>, space: ColorSpace) -> Option<TextureId> {
        let extension = |mime: Option<&str>| match mime {
            Some("image/jpeg") => "jpg",
            _ => "png",
        };
        let fallback = |mime: Option<&str>| format!("image{}.{}", image.index(), extension(mime));
        let source = match image.source() {
            gltf::image::Source::View { view, mime_type } => {
                let bytes = self.buffers.get(view.buffer().index())?;
                let start = view.offset();
                let data = bytes.get(start..start.checked_add(view.length())?)?;
                TextureSource::Embedded {
                    file_name: image
                        .name()
                        .map_or_else(|| fallback(Some(mime_type)), |n| named(n, mime_type)),
                    bytes: data.into(),
                }
            }
            gltf::image::Source::Uri { uri, mime_type } => {
                if uri.starts_with("data:") {
                    let bytes = load_uri(uri, None).ok()?;
                    TextureSource::Embedded {
                        file_name: image
                            .name()
                            .map_or_else(|| fallback(mime_type), |n| named(n, mime_type.unwrap_or("image/png"))),
                        bytes: bytes.into(),
                    }
                } else {
                    let relative = percent_decode(uri);
                    let path = Path::new(&relative);
                    if relative.contains(':') || path.is_absolute() || relative.starts_with(['/', '\\']) {
                        return None;
                    }
                    TextureSource::Linked(self.base.map_or_else(|| path.to_path_buf(), |base| base.join(path)))
                }
            }
        };
        let name = image.name().map_or_else(
            || {
                let file = source.file_name();
                Path::new(&file)
                    .file_stem()
                    .map_or_else(|| "Texture".to_owned(), |s| s.to_string_lossy().into_owned())
            },
            str::to_owned,
        );
        let texture = Texture {
            name: self.textures.unique_name(&name),
            source,
            color_space: space,
        };
        Some(self.textures.insert(texture))
    }
}

/// An embedded picture's file name: `name` with the extension its MIME type
/// says, unless it has one.
fn named(name: &str, mime: &str) -> String {
    if Path::new(name).extension().is_some() {
        return name.to_owned();
    }
    let extension = if mime == "image/jpeg" { "jpg" } else { "png" };
    format!("{name}.{extension}")
}

/// A channel's slot for `info` (its texture as `space`, its
/// `KHR_texture_transform` offset and scale; turning is not kept).
fn slot(info: &gltf::texture::Info<'_>, space: ColorSpace, pictures: &mut Pictures<'_>) -> Option<TextureSlot> {
    let texture = pictures.texture(&info.texture(), space)?;
    let mut slot = TextureSlot::new(texture);
    if let Some(transform) = info.texture_transform() {
        let [su, sv] = transform.scale();
        let [ou, ov] = transform.offset();
        if [su, sv, ou, ov].iter().all(|v| v.is_finite()) && su.abs() > 1e-6 && sv.abs() > 1e-6 {
            slot.tiling = [su, sv];
            slot.offset = [ou, ov];
        }
    }
    Some(slot)
}

/// A glTF material as a Grid4D one (non-finite factors fall back to the defaults).
fn read_material(material: &gltf::Material<'_>, taken: &Materials, pictures: &mut Pictures<'_>) -> Material {
    let name = material
        .name()
        .filter(|n| !n.trim().is_empty())
        .map_or_else(|| taken.unique_name("Mat"), str::to_owned);
    let mut out = Material::new(name);
    let pbr = material.pbr_metallic_roughness();
    let [r, g, b, _] = pbr.base_color_factor();
    if [r, g, b].iter().all(|c| c.is_finite()) {
        out.color = [r, g, b].map(|c| c.max(0.0));
    }
    if pbr.metallic_factor().is_finite() {
        out.metallic = pbr.metallic_factor().clamp(0.0, 1.0);
    }
    if pbr.roughness_factor().is_finite() {
        out.roughness = pbr.roughness_factor().clamp(0.0, 1.0);
    }
    let emissive = material.emissive_factor();
    if emissive.iter().all(|c| c.is_finite()) {
        out.emission = emissive.map(|c| c.max(0.0));
    }
    out.two_sided = material.double_sided();
    read_textures(material, &mut out, pictures);
    read_extensions(material, &mut out, pictures);
    out
}

/// A glTF material's pictures as channel textures.
fn read_textures(material: &gltf::Material<'_>, out: &mut Material, pictures: &mut Pictures<'_>) {
    let pbr = material.pbr_metallic_roughness();
    let base = pbr
        .base_color_texture()
        .and_then(|info| slot(&info, ColorSpace::Srgb, pictures));
    *out.map_mut(Channel::BaseColor) = base;
    // Roughness in green, metallic in blue; the factors scale the picture.
    if let Some(info) = pbr.metallic_roughness_texture()
        && let Some(packed) = slot(&info, ColorSpace::Linear, pictures)
    {
        *out.map_mut(Channel::Roughness) = Some(TextureSlot {
            range: [0.0, out.roughness],
            source: PictureChannel::Green,
            ..packed
        });
        *out.map_mut(Channel::Metallic) = Some(TextureSlot {
            range: [0.0, out.metallic],
            source: PictureChannel::Blue,
            ..packed
        });
    }
    if let Some(normal) = material.normal_texture()
        && let Some(texture) = pictures.texture(&normal.texture(), ColorSpace::Linear)
    {
        *out.map_mut(Channel::Normal) = Some(TextureSlot::new(texture));
        if normal.scale().is_finite() {
            out.normal_strength = normal.scale().clamp(0.0, 2.0);
        }
    }
    if let Some(info) = material.emissive_texture() {
        *out.map_mut(Channel::Emission) = slot(&info, ColorSpace::Srgb, pictures);
    }
    // Alpha: Mask cuts out below its cutoff; Blend is kept as a cut-out at
    // half (Grid4D has no partial see-through).
    let alpha = pbr.base_color_factor()[3];
    let cutoff = match material.alpha_mode() {
        gltf::material::AlphaMode::Opaque => None,
        gltf::material::AlphaMode::Mask => Some(material.alpha_cutoff().unwrap_or(0.5)),
        gltf::material::AlphaMode::Blend => Some(0.5),
    };
    if let Some(cutoff) = cutoff.filter(|c| c.is_finite()) {
        out.opacity_threshold = cutoff.clamp(0.0, 1.0);
        if alpha.is_finite() {
            out.opacity = alpha.clamp(0.0, 1.0);
        }
        if let Some(base) = base {
            *out.map_mut(Channel::Opacity) = Some(TextureSlot {
                range: [0.0, out.opacity],
                source: PictureChannel::Alpha,
                ..base
            });
        }
    }
}

/// The material extensions Grid4D has channels for: transmission, IOR,
/// emission strength, specular and the clear coat.
fn read_extensions(material: &gltf::Material<'_>, out: &mut Material, pictures: &mut Pictures<'_>) {
    if let Some(transmission) = material.transmission() {
        let factor = transmission.transmission_factor();
        if factor.is_finite() {
            out.transmission = factor.clamp(0.0, 1.0);
        }
        if let Some(info) = transmission.transmission_texture() {
            *out.map_mut(Channel::Transmission) = slot(&info, ColorSpace::Linear, pictures).map(|s| TextureSlot {
                range: [0.0, out.transmission],
                ..s
            });
        }
    }
    if let Some(ior) = material.ior().filter(|i| i.is_finite()) {
        out.ior = ior.clamp(Material::IOR_RANGE.0, Material::IOR_RANGE.1);
    }
    if let Some(strength) = material.emissive_strength().filter(|s| s.is_finite()) {
        out.emission_strength = strength.max(0.0);
    }
    if let Some(specular) = material.specular() {
        // glTF's factor scales the usual 4 %, Grid4D's Specular 0.5 is 4 %.
        let factor = specular.specular_factor();
        if factor.is_finite() {
            out.specular = (factor * 0.5).clamp(0.0, 1.0);
        }
    }
    let coat = material.extensions().and_then(|e| e.get("KHR_materials_clearcoat"));
    if let Some(coat) = coat {
        let number = |key: &str| coat.get(key).and_then(serde_json::Value::as_f64).map(|v| v as f32);
        if let Some(factor) = number("clearcoatFactor").filter(|v| v.is_finite()) {
            out.clearcoat = factor.clamp(0.0, 1.0);
        }
        if let Some(roughness) = number("clearcoatRoughnessFactor").filter(|v| v.is_finite()) {
            out.clearcoat_roughness = roughness.clamp(0.0, 1.0);
        }
    }
}

/// Each buffer's bytes: the `.glb` binary chunk, a `data:` URI or a file next to the glTF.
fn load_buffers(gltf: &gltf::Gltf, base: Option<&Path>) -> Result<Vec<Vec<u8>>, IoError> {
    let mut buffers = Vec::new();
    for buffer in gltf.buffers() {
        let data = match buffer.source() {
            Source::Bin => gltf
                .blob
                .clone()
                .ok_or_else(|| invalid("the binary chunk of the .glb file is missing"))?,
            Source::Uri(uri) => load_uri(uri, base)?,
        };
        if data.len() < buffer.length() {
            return Err(invalid(format!(
                "buffer {} holds {} bytes but declares {}",
                buffer.index(),
                data.len(),
                buffer.length()
            )));
        }
        buffers.push(data);
    }
    Ok(buffers)
}

fn load_uri(uri: &str, base: Option<&Path>) -> Result<Vec<u8>, IoError> {
    if let Some(rest) = uri.strip_prefix("data:") {
        let (_, payload) = rest
            .split_once(";base64,")
            .ok_or_else(|| invalid("only base64 data URIs are supported"))?;
        return decode_base64(payload).ok_or_else(|| invalid("a data URI is not valid base64"));
    }
    let relative = percent_decode(uri);
    let path = Path::new(&relative);
    if relative.contains(':') || path.is_absolute() || relative.starts_with('/') || relative.starts_with('\\') {
        return Err(invalid(format!(
            "external buffer \"{uri}\" must be a path relative to the glTF file"
        )));
    }
    let base = base.ok_or_else(|| invalid("external buffers need the glTF file's folder"))?;
    crate::read_file(&base.join(path))
}

/// `%20` and friends → bytes (URIs in glTF are percent-encoded).
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| char::from(b).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(&h), Some(&l)) = (bytes.get(i + 1), bytes.get(i + 2))
            && let (Some(h), Some(l)) = (hex(h), hex(l))
            && let Ok(byte) = u8::try_from(h * 16 + l)
        {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Standard base64 (with or without padding); `None` on any other character.
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(u32::from(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        }))
    };
    let trimmed = text.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(trimmed.len() * 3 / 4);
    for chunk in trimmed.chunks(4) {
        let mut acc = 0u32;
        for (k, &c) in chunk.iter().enumerate() {
            acc |= value(c)? << (18 - 6 * k);
        }
        let bytes = acc.to_be_bytes();
        match chunk.len() {
            4 => out.extend_from_slice(&bytes[1..4]),
            3 => out.extend_from_slice(&bytes[1..3]),
            2 => out.push(bytes[1]),
            _ => return None,
        }
    }
    Some(out)
}

/// What a node is: its mesh (with a Material tag for its material), else its
/// camera or light, else a Null.
fn node_data(
    node: &gltf::Node<'_>,
    buffers: &[Vec<u8>],
    meshes: &mut [Option<ReadMesh>],
    materials: &[MaterialId],
) -> Result<NodeData, IoError> {
    let named = |kind: ObjectKind, fallback: Option<&str>| {
        let name = node
            .name()
            .filter(|n| !n.trim().is_empty())
            .or(fallback.filter(|n| !n.trim().is_empty()))
            .map_or_else(|| kind.tag().label().to_owned(), str::to_owned);
        NodeData::new(name, kind)
    };
    if let Some(mesh) = node.mesh() {
        let slot = meshes
            .get_mut(mesh.index())
            .ok_or_else(|| invalid("a node refers to a missing mesh"))?;
        if slot.is_none() {
            *slot = Some(read_mesh(&mesh, buffers)?);
        }
        if let Some(Some((handle, colour, material, colours))) = slot {
            let mut data = named(ObjectKind::polygon(handle.clone()), mesh.name());
            if let Some(colour) = colour {
                data.display_color = *colour;
            }
            if let Some(&material) = material.and_then(|i| materials.get(i)) {
                data.tags
                    .push(Tag::Material(grid4d_scene::MaterialTag::new(Some(material))));
            }
            if let Some(layer) = colours {
                data.tags.push(Tag::VertexColour(layer.clone()));
            }
            return Ok(data);
        }
    }
    Ok(match camera_or_light(node) {
        Some(kind) => named(kind, None),
        None => named(ObjectKind::Null, None),
    })
}

/// The node's camera or light as an object kind.
fn camera_or_light(node: &gltf::Node<'_>) -> Option<ObjectKind> {
    if let Some(camera) = node.camera() {
        let fov_y_deg = match camera.projection() {
            Projection::Perspective(p) => p.yfov().to_degrees(),
            Projection::Orthographic(_) => 40.0,
        };
        let fov_y_deg = if fov_y_deg.is_finite() {
            fov_y_deg.clamp(1.0, 179.0)
        } else {
            40.0
        };
        return Some(ObjectKind::Camera {
            fov_y_deg,
            lens: grid4d_scene::Lens::default(),
        });
    }
    let light = node.light()?;
    let color = light.color();
    let intensity = light.intensity();
    let finite = color.iter().all(|c| c.is_finite()) && intensity.is_finite();
    let mut details = LightDetails::default();
    // glTF lights shine along −Z, like Grid4D's; cone angles are half openings.
    let light_type = match light.kind() {
        gltf::khr_lights_punctual::Kind::Point => LightType::Omni,
        gltf::khr_lights_punctual::Kind::Directional => LightType::Infinite,
        gltf::khr_lights_punctual::Kind::Spot {
            inner_cone_angle,
            outer_cone_angle,
        } => {
            let opening = |half: f32| (half.to_degrees() * 2.0).clamp(0.0, LightDetails::MAX_ANGLE_DEG);
            if outer_cone_angle.is_finite() && inner_cone_angle.is_finite() {
                let (inner, outer) = (opening(inner_cone_angle), opening(outer_cone_angle));
                details.outer_angle_deg = outer;
                // An inner cone as wide as the outer one is a hard edge.
                details.use_inner = inner < outer * 0.99;
                details.inner_angle_deg = if details.use_inner { inner } else { 0.0 };
            }
            LightType::Spot
        }
    };
    Some(ObjectKind::Light {
        color: if finite { color } else { [1.0; 3] },
        intensity: if finite { intensity } else { 1.0 },
        light_type,
        details,
        // glTF lights have no shadow setting.
        shadow: grid4d_scene::LightShadow::None,
        linking: grid4d_scene::Linking::default(),
        group: String::new(),
    })
}

/// The node's TRS (a matrix is decomposed), translation in centimetres.
fn transform(node: &gltf::Node<'_>) -> Result<Transform, IoError> {
    let (t, r, s) = node.transform().decomposed();
    let finite = t.iter().chain(&r).chain(&s).all(|v| v.is_finite());
    if !finite {
        return Err(invalid(format!("node {} has a non-finite transform", node.index())));
    }
    let mut transform = Transform {
        position: Vec3::from(t) * UNIT,
        scale: Vec3::from(s),
        ..Transform::default()
    };
    let rotation = Quat::from_xyzw(r[0], r[1], r[2], r[3]);
    if rotation.length_squared() > 0.0 {
        transform.set_rotation_quat(rotation);
    }
    Ok(transform)
}

/// One mesh: its triangle primitives merged into a polygon mesh with identical
/// positions welded, `TEXCOORD_0` per corner; the first material's base colour.
/// `None` if the mesh has no triangles.
fn read_mesh(mesh: &gltf::Mesh<'_>, buffers: &[Vec<u8>]) -> Result<ReadMesh, IoError> {
    let mut points: Vec<Vec3> = Vec::new();
    let mut colours = Vec::new();
    let mut has_colours = false;
    let mut welded: HashMap<([u32; 3], [u32; 4]), u32> = HashMap::new();
    let mut faces: Vec<[u32; 3]> = Vec::new();
    let mut uvs: Vec<Vec2> = Vec::new();
    let mut any_uvs = false;
    let mut colour = None;
    let mut material = None;

    for primitive in mesh.primitives() {
        let mode = primitive.mode();
        if !matches!(
            mode,
            PrimitiveMode::Triangles | PrimitiveMode::TriangleStrip | PrimitiveMode::TriangleFan
        ) {
            continue; // points and lines
        }
        let reader = primitive.reader(|buffer| buffers.get(buffer.index()).map(Vec::as_slice));
        let Some(positions) = reader.read_positions() else {
            continue;
        };
        let mut local: Vec<u32> = Vec::new();
        let mut rgba = reader.read_colors(0).map(|c| c.into_rgba_f32());
        has_colours |= rgba.is_some();
        if rgba.as_ref().is_some_and(|c| c.len() != positions.len()) {
            return Err(invalid("COLOR_0 count differs from POSITION"));
        }
        for p in positions {
            let colour = rgba.as_mut().and_then(Iterator::next).unwrap_or([1.; 4]);
            if !colour.iter().all(|v| (0.0..=1.0).contains(v)) {
                return Err(invalid("Invalid COLOR_0"));
            }
            if !p.iter().all(|v| v.is_finite()) {
                return Err(invalid(format!("mesh {} has a non-finite position", mesh.index())));
            }
            // `+ 0.0` turns -0.0 into 0.0: the same point, whatever the sign of a zero.
            let key = (p.map(|v| (v + 0.0).to_bits()), colour.map(f32::to_bits));
            let next = u32::try_from(points.len()).map_err(|_| invalid("a mesh has too many points"))?;
            let index = *welded.entry(key).or_insert_with(|| {
                points.push(Vec3::from(p) * UNIT);
                colours.push(colour);
                next
            });
            local.push(index);
        }
        let texcoords: Option<Vec<[f32; 2]>> = reader.read_tex_coords(0).map(|t| t.into_f32().collect());
        let indices: Vec<u32> = match reader.read_indices() {
            Some(indices) => indices.into_u32().collect(),
            None => (0..u32::try_from(local.len()).map_err(|_| invalid("a mesh has too many points"))?).collect(),
        };
        let triangles = triangles(mode, &indices);
        if material.is_none()
            && let Some(index) = primitive.material().index()
        {
            material = Some(index);
            let [r, g, b, _] = primitive.material().pbr_metallic_roughness().base_color_factor();
            if [r, g, b].iter().all(|c| c.is_finite()) {
                colour = Some([r, g, b]);
            }
        }
        for corners in triangles {
            let lookup = |i: u32| {
                usize::try_from(i)
                    .ok()
                    .and_then(|i| local.get(i).copied())
                    .ok_or_else(|| invalid(format!("mesh {} has an index out of range", mesh.index())))
            };
            let face = [lookup(corners[0])?, lookup(corners[1])?, lookup(corners[2])?];
            if face[0] == face[1] || face[1] == face[2] || face[0] == face[2] {
                continue; // degenerate once welded
            }
            faces.push(face);
            for &corner in &corners {
                let uv = texcoords
                    .as_ref()
                    .and_then(|t| usize::try_from(corner).ok().and_then(|c| t.get(c)))
                    .copied();
                if let Some(uv) = uv {
                    any_uvs = true;
                    uvs.push(if uv.iter().all(|v| v.is_finite()) {
                        Vec2::from(uv)
                    } else {
                        Vec2::ZERO
                    });
                } else {
                    uvs.push(Vec2::ZERO);
                }
            }
        }
    }
    if faces.is_empty() {
        return Ok(None);
    }
    // (Points used only by dropped degenerate triangles stay as loose points.)
    let mut mesh_out =
        PolyMesh::from_faces(points, faces).map_err(|err| invalid(format!("mesh {}: {err}", mesh.index())))?;
    if any_uvs {
        mesh_out
            .set_uvs(Some(uvs))
            .map_err(|err| invalid(format!("mesh {}: {err}", mesh.index())))?;
    }
    let layer = has_colours.then(|| grid4d_scene::VertexColour {
        name: grid4d_scene::VertexColour::DEFAULT_NAME.into(),
        values: colours.as_slice().into(),
    });
    Ok(Some((MeshHandle::new(mesh_out), colour, material, layer)))
}

/// The triangles of a primitive (corner indices into its vertices).
fn triangles(mode: PrimitiveMode, indices: &[u32]) -> Vec<[u32; 3]> {
    match mode {
        PrimitiveMode::Triangles => indices.as_chunks::<3>().0.to_vec(),
        // Every other triangle is flipped, so all keep the same winding.
        PrimitiveMode::TriangleStrip => indices
            .windows(3)
            .enumerate()
            .map(|(i, w)| {
                if i % 2 == 0 {
                    [w[0], w[1], w[2]]
                } else {
                    [w[0], w[2], w[1]]
                }
            })
            .collect(),
        PrimitiveMode::TriangleFan => match indices.split_first() {
            Some((&first, rest)) => rest.windows(2).map(|w| [w[0], w[1], first]).collect(),
            None => Vec::new(),
        },
        PrimitiveMode::Points | PrimitiveMode::Lines | PrimitiveMode::LineLoop | PrimitiveMode::LineStrip => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::{f32::consts::FRAC_PI_2, fs};

    use grid4d_geom::Topology;
    use grid4d_scene::ObjectKindTag;
    use serde_json::{Value, json};

    use super::*;

    fn b64(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            for k in 0..4 {
                if k <= chunk.len() {
                    out.push(char::from(ALPHABET[((n >> (18 - 6 * k)) & 63) as usize]));
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    /// A 2 m cube with split vertices (4 per face, 24 in all), UVs and u16 indices:
    /// positions (288 bytes), UVs (192), indices (72).
    fn cube_buffer() -> Vec<u8> {
        let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
            ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]),
            ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
            ([0.0, -1.0, 0.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]),
            ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ];
        let mut positions = Vec::new();
        let mut uvs = Vec::new();
        let mut indices: Vec<u16> = Vec::new();
        for (f, (n, u, v)) in faces.iter().enumerate() {
            let (n, u, v) = (Vec3::from(*n), Vec3::from(*u), Vec3::from(*v));
            // Counter-clockwise seen from outside: u × v = n.
            let (u, v) = if u.cross(v).dot(n) > 0.0 { (u, v) } else { (v, u) };
            for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                positions.push(n + u * a + v * b);
                uvs.push([(a + 1.0) * 0.5, (b + 1.0) * 0.5]);
            }
            let base = u16::try_from(f * 4).unwrap();
            indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        let mut bytes = Vec::new();
        for p in &positions {
            for c in p.to_array() {
                bytes.extend(c.to_le_bytes());
            }
        }
        for uv in &uvs {
            for c in uv {
                bytes.extend(c.to_le_bytes());
            }
        }
        for i in &indices {
            bytes.extend(i.to_le_bytes());
        }
        bytes
    }

    /// The test scene: Root (a matrix) > Box (TRS, the cube), Box2 (the same mesh),
    /// Cam (a camera), Lamp (a point light), an unnamed empty node.
    fn document(buffer: Value) -> Value {
        json!({
            "asset": { "version": "2.0" },
            "extensionsUsed": ["KHR_lights_punctual"],
            "extensions": { "KHR_lights_punctual": { "lights": [
                { "type": "point", "color": [1.0, 0.5, 0.25], "intensity": 20.0 }
            ] } },
            "scene": 0,
            "scenes": [ { "nodes": [0] } ],
            "nodes": [
                { "name": "Root", "children": [1, 2, 3, 4, 5],
                  "matrix": [1,0,0,0, 0,1,0,0, 0,0,1,0, 1,0,0,1] },
                { "name": "Box", "mesh": 0, "translation": [0.0, 2.0, 0.0],
                  "rotation": [0.0, 0.70710677, 0.0, 0.70710677], "scale": [1.0, 2.0, 1.0] },
                { "name": "Box2", "mesh": 0 },
                { "name": "Cam", "camera": 0 },
                { "name": "Lamp", "extensions": { "KHR_lights_punctual": { "light": 0 } } },
                { }
            ],
            "cameras": [ { "type": "perspective", "perspective": { "yfov": 0.7, "znear": 0.1 } } ],
            "materials": [ { "pbrMetallicRoughness": { "baseColorFactor": [0.8, 0.2, 0.1, 1.0] } } ],
            "meshes": [ { "name": "CubeMesh", "primitives": [ {
                "attributes": { "POSITION": 0, "TEXCOORD_0": 1 }, "indices": 2, "material": 0
            } ] } ],
            "buffers": [ buffer ],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": 288 },
                { "buffer": 0, "byteOffset": 288, "byteLength": 192 },
                { "buffer": 0, "byteOffset": 480, "byteLength": 72 }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 24, "type": "VEC3",
                  "min": [-1.0, -1.0, -1.0], "max": [1.0, 1.0, 1.0] },
                { "bufferView": 1, "componentType": 5126, "count": 24, "type": "VEC2" },
                { "bufferView": 2, "componentType": 5123, "count": 36, "type": "SCALAR" }
            ]
        })
    }

    fn embedded() -> Vec<u8> {
        let data = cube_buffer();
        let uri = format!("data:application/octet-stream;base64,{}", b64(&data));
        serde_json::to_vec(&document(json!({ "byteLength": data.len(), "uri": uri }))).unwrap()
    }

    fn glb() -> Vec<u8> {
        let mut bin = cube_buffer();
        let mut json = serde_json::to_vec(&document(json!({ "byteLength": bin.len() }))).unwrap();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let total = 12 + 8 + json.len() + 8 + bin.len();
        let mut out = Vec::new();
        out.extend(b"glTF");
        out.extend(2u32.to_le_bytes());
        out.extend(u32::try_from(total).unwrap().to_le_bytes());
        out.extend(u32::try_from(json.len()).unwrap().to_le_bytes());
        out.extend(0x4E4F_534Au32.to_le_bytes());
        out.extend(&json);
        out.extend(u32::try_from(bin.len()).unwrap().to_le_bytes());
        out.extend(0x004E_4942u32.to_le_bytes());
        out.extend(&bin);
        out
    }

    fn names(imported: &Objects) -> Vec<(&str, Option<usize>, ObjectKindTag)> {
        imported
            .nodes
            .iter()
            .map(|n| (n.data.name.as_str(), n.parent, n.data.kind.tag()))
            .collect()
    }

    fn mesh_of(imported: &Objects, name: &str) -> MeshHandle {
        let node = imported.nodes.iter().find(|n| n.data.name == name).unwrap();
        let ObjectKind::Polygon { mesh, .. } = &node.data.kind else {
            panic!("{name} is not a polygon object")
        };
        mesh.clone()
    }

    #[test]
    fn a_scene_with_hierarchy_mesh_camera_and_light_imports() {
        let imported = import_gltf(&embedded(), None, None).unwrap();
        assert_eq!(
            names(&imported),
            [
                ("Root", None, ObjectKindTag::Null),
                ("Box", Some(0), ObjectKindTag::Polygon),
                ("Box2", Some(0), ObjectKindTag::Polygon),
                ("Cam", Some(0), ObjectKindTag::Camera),
                ("Lamp", Some(0), ObjectKindTag::Light),
                ("Null", Some(0), ObjectKindTag::Null),
            ]
        );
        let node = |i: usize| &imported.nodes[i].data;
        assert!(
            node(0).transform.position.abs_diff_eq(Vec3::new(100.0, 0.0, 0.0), 1e-4),
            "matrix, in cm"
        );
        let boxed = node(1).transform;
        assert!(boxed.position.abs_diff_eq(Vec3::new(0.0, 200.0, 0.0), 1e-4));
        assert!(boxed.scale.abs_diff_eq(Vec3::new(1.0, 2.0, 1.0), 1e-6));
        assert!(
            boxed.rotation.abs_diff_eq(Vec3::new(FRAC_PI_2, 0.0, 0.0), 1e-5),
            "{}",
            boxed.rotation
        );
        assert_eq!(node(1).display_color, [0.8, 0.2, 0.1], "the base colour");
        assert_eq!(
            node(3).kind,
            ObjectKind::Camera {
                fov_y_deg: 0.7f32.to_degrees(),
                lens: grid4d_scene::Lens::default(),
            }
        );
        assert_eq!(node(4).kind, ObjectKind::light([1.0, 0.5, 0.25], 20.0));
        assert_eq!(
            mesh_of(&imported, "Box").id(),
            mesh_of(&imported, "Box2").id(),
            "one shared mesh"
        );
    }

    #[test]
    fn split_vertices_are_welded_into_a_closed_mesh_in_centimetres() {
        let imported = import_gltf(&embedded(), None, None).unwrap();
        let handle = mesh_of(&imported, "Box");
        let mesh = handle.mesh();
        assert_eq!(
            (mesh.point_count(), mesh.face_count()),
            (8, 12),
            "24 split vertices → 8 points"
        );
        let topology = Topology::build(mesh);
        assert!(topology.is_closed() && topology.is_manifold());
        let (min, max) = mesh.bounds().unwrap();
        assert!(min.abs_diff_eq(Vec3::splat(-100.0), 1e-4) && max.abs_diff_eq(Vec3::splat(100.0), 1e-4));
        let uvs = mesh.uvs().unwrap();
        assert_eq!(uvs.len(), 36, "per corner, so the seams survive the welding");
        assert!(
            uvs.iter()
                .all(|uv| (0.0..=1.0).contains(&uv.x) && (0.0..=1.0).contains(&uv.y))
        );
        // Faces point outwards (counter-clockwise, as in glTF).
        for f in 0..mesh.face_count() {
            assert!(mesh.face_normal(f).dot(mesh.face_center(f)) > 0.0, "face {f}");
        }
    }

    #[test]
    fn glb_and_external_buffers_give_the_same_model() {
        let embedded = import_gltf(&embedded(), None, None).unwrap();
        let from_glb = import_gltf(&glb(), None, None).unwrap();
        assert_eq!(names(&from_glb), names(&embedded));
        assert_eq!(mesh_of(&from_glb, "Box").mesh(), mesh_of(&embedded, "Box").mesh());

        let dir = std::env::temp_dir().join(format!("grid4d-gltf-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let data = cube_buffer();
        fs::write(dir.join("cube data.bin"), &data).unwrap();
        let json =
            serde_json::to_vec(&document(json!({ "byteLength": data.len(), "uri": "cube%20data.bin" }))).unwrap();
        let path = dir.join("model.gltf");
        fs::write(&path, json).unwrap();
        let from_file = crate::import(&path, None).unwrap();
        assert_eq!(mesh_of(&from_file, "Box").mesh(), mesh_of(&embedded, "Box").mesh());

        // A missing external buffer is an I/O error.
        fs::remove_file(dir.join("cube data.bin")).unwrap();
        assert!(matches!(crate::import(&path, None), Err(IoError::Io(_))));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_files_are_errors_not_panics() {
        assert!(import_gltf(b"{ not json", None, None).is_err());
        assert!(
            import_gltf(b"glTF\x02\x00\x00\x00", None, None).is_err(),
            "truncated .glb"
        );

        let data = cube_buffer();
        let short = format!("data:application/octet-stream;base64,{}", b64(&data[..400]));
        let json = serde_json::to_vec(&document(json!({ "byteLength": data.len(), "uri": short }))).unwrap();
        let err = import_gltf(&json, None, None).unwrap_err();
        assert!(err.to_string().contains("declares"), "{err}");

        for uri in ["C:/models/cube.bin", "/etc/cube.bin", "https://example.com/cube.bin"] {
            let json = serde_json::to_vec(&document(json!({ "byteLength": data.len(), "uri": uri }))).unwrap();
            assert!(import_gltf(&json, Some(Path::new(".")), None).is_err(), "{uri}");
        }

        let mut nan = cube_buffer();
        nan[..4].copy_from_slice(&f32::NAN.to_le_bytes());
        let uri = format!("data:application/octet-stream;base64,{}", b64(&nan));
        let json = serde_json::to_vec(&document(json!({ "byteLength": nan.len(), "uri": uri }))).unwrap();
        let err = import_gltf(&json, None, None).unwrap_err();
        assert!(err.to_string().contains("non-finite"), "{err}");
    }

    #[test]
    fn a_node_cycle_is_cut_and_scenes_are_optional() {
        let json = serde_json::to_vec(&json!({
            "asset": { "version": "2.0" },
            "nodes": [ { "name": "A", "children": [1] }, { "name": "B" }, { "name": "C" } ]
        }))
        .unwrap();
        let imported = import_gltf(&json, None, None).unwrap();
        assert_eq!(
            names(&imported),
            [
                ("A", None, ObjectKindTag::Null),
                ("B", Some(0), ObjectKindTag::Null),
                ("C", None, ObjectKindTag::Null)
            ],
            "without a scene, the nodes that are nobody's children are the roots"
        );

        // A → B → A: rejected by validation or read once each, never an endless loop.
        let json = serde_json::to_vec(&json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [ { "nodes": [0] } ],
            "nodes": [ { "name": "A", "children": [1] }, { "name": "B", "children": [0] } ]
        }))
        .unwrap();
        match import_gltf(&json, None, None) {
            Ok(imported) => assert_eq!(imported.nodes.len(), 2),
            Err(err) => assert!(!err.to_string().is_empty()),
        }
    }

    #[test]
    fn zeros_of_either_sign_are_one_point() {
        // A fan of three triangles around a point written once as 0 and once as -0.
        let mut bin = Vec::new();
        let points: [[f32; 3]; 6] = [
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [-0.0, 1.0, -0.0],
            [0.0, 0.0, 1.0],
            [-1.0, 0.0, 0.0],
        ];
        for p in points {
            for c in p {
                bin.extend(c.to_le_bytes());
            }
        }
        let uri = format!("data:application/octet-stream;base64,{}", b64(&bin));
        let json = serde_json::to_vec(&json!({
            "asset": { "version": "2.0" },
            "scene": 0, "scenes": [ { "nodes": [0] } ],
            "nodes": [ { "name": "Fan", "mesh": 0 } ],
            "meshes": [ { "primitives": [ { "attributes": { "POSITION": 0 } } ] } ],
            "buffers": [ { "byteLength": bin.len(), "uri": uri } ],
            "bufferViews": [ { "buffer": 0, "byteLength": bin.len() } ],
            "accessors": [ { "bufferView": 0, "componentType": 5126, "count": 6, "type": "VEC3",
                             "min": [-1.0, 0.0, 0.0], "max": [1.0, 1.0, 1.0] } ]
        }))
        .unwrap();
        let imported = import_gltf(&json, None, None).unwrap();
        let mesh = mesh_of(&imported, "Fan");
        assert_eq!(mesh.mesh().point_count(), 4, "the apex once");
        assert!(
            Topology::build(mesh.mesh()).boundary_edge_count() < 6,
            "the triangles share an edge"
        );
    }

    #[test]
    fn strips_and_fans_become_triangles_with_one_winding() {
        assert_eq!(
            triangles(PrimitiveMode::TriangleStrip, &[0, 1, 2, 3]),
            [[0, 1, 2], [1, 3, 2]]
        );
        assert_eq!(
            triangles(PrimitiveMode::TriangleFan, &[0, 1, 2, 3]),
            [[1, 2, 0], [2, 3, 0]]
        );
        assert_eq!(triangles(PrimitiveMode::Triangles, &[0, 1, 2, 3]), [[0, 1, 2]]);
        assert!(triangles(PrimitiveMode::Lines, &[0, 1]).is_empty());
    }

    #[test]
    fn base64_and_percent_decoding() {
        assert_eq!(decode_base64("TWFu").unwrap(), b"Man");
        assert_eq!(decode_base64("TWE=").unwrap(), b"Ma");
        assert_eq!(decode_base64("TQ==").unwrap(), b"M");
        assert_eq!(decode_base64(&b64(&[0, 255, 7, 128, 1])).unwrap(), [0, 255, 7, 128, 1]);
        assert_eq!(decode_base64("TW!u"), None);
        assert_eq!(percent_decode("my%20cube%2Bv2.bin"), "my cube+v2.bin");
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn a_sample_with_pictures_and_extensions_brings_its_textures() {
        use grid4d_scene::{Channel, ColorSpace, PictureChannel, TextureSource};
        let dir = std::env::temp_dir().join(format!("grid4d-gltf-pictures-{}", std::process::id()));
        fs::create_dir_all(dir.join("maps")).unwrap();
        let png = crate::png_bytes(1, 1, crate::Channels::Rgba, &[10, 20, 30, 255]).unwrap();
        fs::write(dir.join("maps").join("wood grain.png"), &png).unwrap();
        let data = cube_buffer();
        let uri = format!("data:application/octet-stream;base64,{}", b64(&data));
        let mut sample = document(json!({ "byteLength": data.len(), "uri": uri }));
        sample["images"] = json!([
            { "name": "Checker", "uri": format!("data:image/png;base64,{}", b64(&png)) },
            { "uri": "maps/wood%20grain.png" },
            { "uri": "/elsewhere/normal.png" }
        ]);
        sample["textures"] = json!([{ "source": 0 }, { "source": 1 }, { "source": 2 }]);
        sample["extensionsUsed"] = json!([
            "KHR_lights_punctual",
            "KHR_texture_transform",
            "KHR_materials_clearcoat"
        ]);
        sample["materials"] = json!([{
            "name": "Painted",
            "alphaMode": "MASK",
            "alphaCutoff": 0.3,
            "pbrMetallicRoughness": {
                "baseColorFactor": [1.0, 1.0, 1.0, 0.9],
                "baseColorTexture": { "index": 0, "extensions": {
                    "KHR_texture_transform": { "offset": [0.5, 0.0], "scale": [4.0, 4.0] }
                } },
                "metallicRoughnessTexture": { "index": 1 },
                "roughnessFactor": 0.6
            },
            "normalTexture": { "index": 2 },
            "extensions": { "KHR_materials_clearcoat": { "clearcoatFactor": 0.7 } }
        }]);
        let imported = import_gltf(&serde_json::to_vec(&sample).unwrap(), Some(&dir), None).unwrap();
        let (_, painted) = imported.materials.iter().find(|(_, m)| m.name == "Painted").unwrap();
        let base = *painted.map(Channel::BaseColor).unwrap();
        assert_eq!((base.tiling, base.offset), ([4.0, 4.0], [0.5, 0.0]));
        let checker = imported.textures.get(base.texture).unwrap();
        assert_eq!(checker.name, "Checker");
        assert!(matches!(&checker.source, TextureSource::Embedded { file_name, .. } if file_name == "Checker.png"));
        // The cut-out reads the base colour's alpha.
        let opacity = *painted.map(Channel::Opacity).unwrap();
        assert_eq!((opacity.texture, opacity.source), (base.texture, PictureChannel::Alpha));
        assert!((painted.opacity - 0.9).abs() < 1e-6 && (painted.opacity_threshold - 0.3).abs() < 1e-6);
        // Roughness from the picture next to the file, in green, as data.
        let rough = *painted.map(Channel::Roughness).unwrap();
        assert_eq!(rough.source, PictureChannel::Green);
        assert!((rough.range[1] - 0.6).abs() < 1e-6);
        let wood = imported.textures.get(rough.texture).unwrap();
        assert_eq!(
            wood.source,
            TextureSource::Linked(dir.join("maps").join("wood grain.png"))
        );
        assert_eq!(wood.color_space, ColorSpace::Linear);
        // An absolute path is not followed.
        assert!(painted.map(Channel::Normal).is_none());
        assert!((painted.clearcoat - 0.7).abs() < 1e-6);
        assert_eq!(imported.textures.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }
}
