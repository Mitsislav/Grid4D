//! Sculpt map jobs own an immutable snapshot. Only the completion command
//! can attach their output to the live document.
use crate::{
    EditorState,
    file::Alert,
    i18n::{key, tr, trf},
};
use grid4d_geom::bake::{self, Settings};
use grid4d_scene::{
    Channel, ColorSpace, Document, Material, MaterialTag, NodeData, NodeId, ObjectKind, SceneEdit, Tag, Tags, Texture,
    TextureSlot, TextureSource,
};
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::JoinHandle,
};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Options {
    pub source: usize,
    pub target: usize,
    pub settings: Settings,
    pub png: bool,
    pub linked: bool,
    pub connect: bool,
}

const LEVELS: &str = key("Choose a source level above the target. Subdivide first if needed.");
const UVS: &str = key("The target mesh needs UV coordinates.");
const SIZE: &str = key("Use a positive search distance and at most 16,777,216 pixels.");
const STALE: &str = key("The sculpted object changed. Start another bake.");
const FAILED: &str = key("Could not bake the sculpt levels.");
const CANCELLED: &str = key("Bake cancelled");

impl Options {
    pub fn validate(self, data: &NodeData) -> Result<(), &'static str> {
        let ObjectKind::Polygon { mesh, .. } = &data.kind else {
            return Err(STALE);
        };
        let tag = data.tags.sculpt().ok_or(STALE)?;
        if self.source > tag.highest() || self.target >= self.source {
            return Err(LEVELS);
        }
        if mesh.mesh().uvs().is_none() {
            return Err(UVS);
        }
        if !self.settings.valid() {
            return Err(SIZE);
        }
        Ok(())
    }
}

#[derive(Default, Debug)]
pub struct Bake {
    pub(crate) node: Option<NodeId>,
    pub(crate) options: Options,
    job: Option<Job>,
}

#[derive(Debug, Default)]
struct Control {
    cancel: AtomicBool,
    progress: AtomicU32,
}

impl Control {
    fn report(&self, fraction: f32) -> bool {
        self.progress.store((fraction * 1000.) as u32, Ordering::Relaxed);
        !self.cancel.load(Ordering::Relaxed)
    }
}

#[derive(Debug)]
struct Job {
    input: NodeData,
    control: Arc<Control>,
    worker: JoinHandle<Result<Product, &'static str>>,
}

impl Drop for Bake {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Bake {
    pub(crate) fn open(&mut self, doc: &Document, id: NodeId) {
        if self.job.is_none()
            && let Some(tag) = doc.scene.get(id).and_then(|n| n.data.tags.sculpt())
        {
            self.node = Some(id);
            self.options = Options {
                source: tag.highest(),
                ..Options::default()
            };
        }
    }

    pub(crate) fn start(&mut self, data: &NodeData, folder: Option<PathBuf>) -> Result<(), &'static str> {
        let options = self.options;
        options.validate(data)?;
        if self.job.is_some() || options.linked != folder.is_some() {
            return Err(FAILED);
        }
        let input = data.clone();
        let control = Arc::new(Control::default());
        let signal = control.clone();
        let worker = std::thread::Builder::new()
            .name("sculpt-bake".into())
            .spawn(move || compute(&input, options, folder.as_deref(), &signal))
            .map_err(|_| FAILED)?;
        self.job = Some(Job {
            input: data.clone(),
            control,
            worker,
        });
        Ok(())
    }

    pub(crate) fn progress(&self) -> Option<(f32, bool)> {
        self.job.as_ref().map(|j| {
            (
                j.control.progress.load(Ordering::Relaxed) as f32 / 1000.,
                j.worker.is_finished(),
            )
        })
    }

    pub(crate) fn cancel(&mut self) {
        if let Some(job) = self.job.take() {
            job.control.cancel.store(true, Ordering::Relaxed);
        }
        self.node = None;
    }
}

/// A worker only creates new files. Dropping an unaccepted result rolls
/// back all its files, including a partial pair or a cancelled write.
#[derive(Debug, Default)]
struct PendingFiles(Vec<PathBuf>);
impl Drop for PendingFiles {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[derive(Debug)]
struct Product {
    maps: Vec<(Channel, Texture)>,
    hits: usize,
    misses: usize,
    files: PendingFiles,
}

impl Product {
    fn add(&mut self, channel: Channel, ext: &str, bytes: Vec<u8>, folder: Option<&Path>) -> Result<(), &'static str> {
        let name = if channel == Channel::Normal {
            "Sculpt Normal"
        } else {
            "Sculpt Displacement"
        };
        let source = if let Some(dir) = folder {
            let failed = key("Could not write the maps in the selected folder.");
            let mut suffix = 0u32;
            loop {
                let file = if suffix == 0 {
                    format!("{name}.{ext}")
                } else {
                    format!("{name}.{suffix}.{ext}")
                };
                let path = dir.join(file);
                match std::fs::File::create_new(&path) {
                    Ok(mut file) => {
                        self.files.0.push(path.clone());
                        file.write_all(&bytes).and_then(|()| file.flush()).map_err(|_| failed)?;
                        break TextureSource::Linked(path);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        suffix = suffix.checked_add(1).ok_or(failed)?;
                    }
                    Err(_) => return Err(failed),
                }
            }
        } else {
            TextureSource::Embedded {
                file_name: format!("{name}.{ext}"),
                bytes: bytes.into(),
            }
        };
        self.maps.push((
            channel,
            Texture {
                name: name.into(),
                source,
                color_space: ColorSpace::Linear,
            },
        ));
        Ok(())
    }
}

fn compute(
    input: &NodeData,
    options: Options,
    folder: Option<&Path>,
    control: &Control,
) -> Result<Product, &'static str> {
    let ObjectKind::Polygon { mesh, components } = &input.kind else {
        return Err(STALE);
    };
    let tag = input.tags.sculpt().ok_or(STALE)?;
    let check = |v| control.report(v).then_some(()).ok_or(CANCELLED);
    check(0.)?;
    let low = grid4d_eval::sculpt_surface(mesh, components, tag, options.target).ok_or(FAILED)?;
    check(0.04)?;
    let high = grid4d_eval::sculpt_surface(mesh, components, tag, options.source).ok_or(FAILED)?;
    let s = options.settings;
    let output = bake::project(&low, &high, input.tags.smoothing(), s, |v| {
        control.report(0.12 + 0.68 * v)
    })
    .map_err(|e| match e {
        bake::Error::MissingUvs => UVS,
        bake::Error::NoCoverage => key("No UV triangle covers a pixel in the target image."),
        bake::Error::Cancelled => CANCELLED,
        bake::Error::Settings => SIZE,
    })?;
    drop((high, low));
    let mut result = Product {
        maps: Vec::new(),
        hits: output.hits,
        misses: output.misses,
        files: PendingFiles::default(),
    };
    if let Some(normals) = output.normals {
        let bytes = grid4d_io::normal_png(s.width, s.height, &normals).map_err(|_| FAILED)?;
        check(0.88)?;
        result.add(Channel::Normal, "png", bytes, folder)?;
    }
    check(0.90)?;
    if let Some(values) = output.displacement {
        let (ext, bytes) = if options.png {
            (
                "png",
                grid4d_io::displacement_png(s.width, s.height, &values, s.distance),
            )
        } else {
            ("exr", grid4d_io::displacement_exr(s.width, s.height, &values))
        };
        check(0.98)?;
        result.add(Channel::Bump, ext, bytes.map_err(|_| FAILED)?, folder)?;
    }
    check(1.)?;
    Ok(result)
}

fn edits(doc: &Document, id: NodeId, mut data: NodeData, options: Options, product: &mut Product) -> Vec<SceneEdit> {
    let mut textures = doc.scene.textures().clone();
    let mut slots = Vec::new();
    for (channel, mut texture) in product.maps.drain(..) {
        texture.name = textures.unique_name(&texture.name);
        slots.push((channel, TextureSlot::new(textures.insert(texture))));
    }
    let mut edits = vec![SceneEdit::SetTextures(textures)];
    if options.connect {
        // Keep shared materials intact. The new UV material starts with
        // the object's surface settings, then receives the selected maps.
        let mut table = doc.scene.materials().clone();
        let name = table.unique_name("Baked Sculpt");
        let mut material = doc
            .scene
            .effective_material(id)
            .and_then(|m| table.get(m))
            .cloned()
            .unwrap_or_else(|| Material::new(&name));
        material.name = name;
        for (channel, slot) in slots {
            *material.map_mut(channel) = Some(slot);
            if channel == Channel::Normal {
                material.normal_strength = 1.;
            }
            if channel == Channel::Bump {
                material.displace = true;
                material.displacement_mid = if options.png { 0.5 } else { 0. };
                material.bump_height = if options.png {
                    options.settings.distance * 2.
                } else {
                    1.
                };
                material.displacement_level = (options.source - options.target) as u32;
            }
        }
        let material = Tag::Material(MaterialTag::new(Some(table.insert(material))));
        if let Some(tag) = data.tags.iter_mut().rev().find(|t| matches!(t, Tag::Material(_))) {
            *tag = material;
        } else {
            data.tags.push(material);
        }
        if let Some(Tag::Sculpt(tag)) = data.tags.iter_mut().find(|t| matches!(t, Tag::Sculpt(_))) {
            Arc::make_mut(tag).render = options.target as u8;
        }
        edits.push(SceneEdit::SetMaterials(table));
        edits.push(SceneEdit::SetData { id, data });
    }
    edits
}

pub(crate) fn finish(doc: &mut Document, editor: &mut EditorState) {
    if !editor.bake.job.as_ref().is_some_and(|job| job.worker.is_finished()) {
        return;
    }
    let (Some(id), Some(job)) = (editor.bake.node.take(), editor.bake.job.take()) else {
        return;
    };
    let result = job.worker.join().unwrap_or(Err(FAILED));
    let message = match result {
        Err(reason) => tr(reason).to_owned(),
        Ok(_) if doc.scene.get(id).is_none_or(|node| node.data != job.input) => tr(STALE).to_owned(),
        Ok(mut product) => {
            let edits = edits(doc, id, job.input, editor.bake.options, &mut product);
            let before = editor.history.state_id();
            crate::commands::commit(doc, editor, key("Bake Sculpt Maps"), edits, |_, _| {});
            if editor.history.state_id() == before {
                tr(FAILED).to_owned()
            } else {
                product.files.0.clear();
                trf(
                    "Baked {0} pixels. {1} missed the source and kept neutral values.",
                    &[&product.hits, &product.misses],
                )
            }
        }
    };
    editor.file.alert = Some(Alert {
        title: key("Bake Sculpt Maps"),
        message,
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test fixtures")]
    use super::*;
    use glam::Vec3;
    use grid4d_geom::{bake::Maps, primitives};
    use grid4d_scene::{MeshHandle, Node, Sculpt};

    fn patch() -> (Document, NodeId) {
        let mut doc = Document::new("Patch");
        let mesh = MeshHandle::new(primitives::plane(4., 4., 1, 1));
        let mut tag = Sculpt::zero(4).subdivided(9);
        let fine = grid4d_eval::sculpt_mesh(&mesh, &Default::default(), &tag, 1).unwrap();
        for (i, p) in fine.points().iter().enumerate() {
            *tag.layers[0].levels[1].get_mut(i).unwrap() = Vec3::Y * (0.4 * p.x);
        }
        let mut node = Node::new("Patch", ObjectKind::polygon(mesh));
        node.data.tags.push(Tag::Sculpt(tag.into()));
        let id = doc.scene.insert(node);
        (doc, id)
    }

    fn options() -> Options {
        Options {
            source: 1,
            connect: true,
            settings: Settings {
                width: 32,
                height: 32,
                maps: Maps::Both,
                ..Settings::default()
            },
            ..Options::default()
        }
    }

    fn run(doc: &mut Document, id: NodeId, opts: Options) -> EditorState {
        let mut editor = EditorState::default();
        editor.bake.open(doc, id);
        editor.bake.options = opts;
        editor.bake.start(&doc.scene.get(id).unwrap().data, None).unwrap();
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !editor.bake.progress().unwrap().1 {
            assert!(std::time::Instant::now() < limit);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        finish(doc, &mut editor);
        assert_eq!(editor.history.undo_len(), 1, "{:?}", editor.file.alert);
        editor
    }

    #[test]
    fn bake_level_zero_uses_visible_faces_and_split_hard_edges() {
        let cube = MeshHandle::new(primitives::cube(Vec3::splat(2.), [1, 1, 1]));
        let tag = Sculpt::zero(cube.mesh().point_count());
        let mut components = grid4d_scene::Components::default();
        components.make_mut().hard.extend(0..cube.mesh().corner_count());
        components.make_mut().hidden.polygons.insert(0);
        let low = grid4d_eval::sculpt_surface(&cube, &components, &tag, 0).unwrap();
        assert_eq!(low.face_count(), 5);
        assert!(low.point_count() >= 20);
        assert_eq!(low.uvs().unwrap().len(), low.corner_count());
    }

    #[test]
    fn bake_copies_the_inherited_material_without_changing_the_parent() {
        let (mut doc, id) = patch();
        let mut original = Material::new("Inherited");
        original.roughness = 0.27;
        let source = doc.scene.materials_mut().insert(original.clone());
        let mut group = Node::new("Group", ObjectKind::Null);
        group.data.tags.push(Tag::Material(MaterialTag::new(Some(source))));
        let parent = doc.scene.insert(group);
        doc.scene.reparent(id, Some(parent), false).unwrap();
        run(&mut doc, id, options());
        let assigned = doc.scene.effective_material(id).unwrap();
        assert_ne!(assigned, source);
        assert_eq!(
            doc.scene.materials().get(assigned).unwrap().roughness,
            original.roughness
        );
        assert_eq!(doc.scene.effective_material(parent), Some(source));
        assert_eq!(doc.scene.materials().get(source), Some(&original));
    }

    #[test]
    fn bake_job_and_both_links_round_trip_in_one_undo_step() {
        for png in [false, true] {
            let (mut doc, id) = patch();
            let before = grid4d_io::to_bytes(&doc).unwrap();
            let mut editor = run(&mut doc, id, Options { png, ..options() });
            let tags = &doc.scene.get(id).unwrap().data.tags;
            let material = doc.scene.materials().get(tags.material().unwrap()).unwrap();
            assert!(material.displace);
            assert_eq!(tags.sculpt().unwrap().render, 0);
            let textures = doc.scene.textures();
            assert_eq!(textures.len(), 2);
            let (pictures, missing) = crate::textures::decode_all(textures);
            assert!(missing.is_empty());
            let normal = material.map(Channel::Normal).unwrap().texture;
            assert_eq!(textures.get(normal).unwrap().color_space, ColorSpace::Linear);
            let height = material.map(Channel::Bump).unwrap().texture;
            let sample = |u| {
                (pictures.get(height).unwrap().sample(glam::Vec2::new(u, 0.5)).x - material.displacement_mid)
                    * material.bump_height
            };
            assert!((sample(0.25) + 0.4).abs() < 0.01 && (sample(0.75) - 0.4).abs() < 0.01);
            let after = grid4d_io::to_bytes(&doc).unwrap();
            let loaded = grid4d_io::from_bytes(&after).unwrap();
            assert_eq!(grid4d_io::to_bytes(&loaded).unwrap(), after);
            assert_eq!(
                editor.history.undo(&mut doc, &mut editor.selection),
                Some("Bake Sculpt Maps")
            );
            assert_eq!(grid4d_io::to_bytes(&doc).unwrap(), before);
            editor.history.redo(&mut doc, &mut editor.selection);
            assert_eq!(grid4d_io::to_bytes(&doc).unwrap(), after);
        }
    }

    #[test]
    fn bake_preflight_cancellation_and_stale_results_do_not_edit_the_document() {
        let (mut doc, id) = patch();
        let data = doc.scene.get(id).unwrap().data.clone();
        let mut missing = data.clone();
        let mut mesh = primitives::plane(4., 4., 1, 1);
        mesh.set_uvs(None).unwrap();
        missing.kind = ObjectKind::polygon(MeshHandle::new(mesh));
        let mut editor = EditorState::default();
        editor.bake.open(&doc, id);
        editor.bake.options = options();
        assert_eq!(editor.bake.start(&missing, None), Err(UVS));
        editor.bake.options.target = 1;
        assert_eq!(editor.bake.start(&data, None), Err(LEVELS));
        assert!(editor.bake.job.is_none());
        let before = grid4d_io::to_bytes(&doc).unwrap();
        editor.bake.options = options();
        editor.bake.start(&data, None).unwrap();
        editor.bake.cancel();
        finish(&mut doc, &mut editor);
        assert_eq!(grid4d_io::to_bytes(&doc).unwrap(), before);
        editor.bake.open(&doc, id);
        editor.bake.options = options();
        editor.bake.start(&data, None).unwrap();
        doc.scene.get_mut(id).unwrap().data.name = "Changed".into();
        while !editor.bake.progress().unwrap().1 {
            std::thread::yield_now();
        }
        finish(&mut doc, &mut editor);
        assert_eq!(editor.history.undo_len(), 0);
        assert!(doc.scene.textures().is_empty());
    }

    #[test]
    fn bake_linked_outputs_use_fresh_names_and_discard_unaccepted_files() {
        let (doc, id) = patch();
        let dir = std::env::temp_dir().join(format!(
            "grid4d-bake-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir(&dir).unwrap();
        let existing = dir.join("Sculpt Normal.png");
        std::fs::write(&existing, b"keep").unwrap();
        let data = &doc.scene.get(id).unwrap().data;
        let result = compute(
            data,
            Options {
                linked: true,
                ..options()
            },
            Some(&dir),
            &Control::default(),
        )
        .unwrap();
        assert_eq!(result.maps.len(), 2);
        assert!(result.files.0.iter().all(|p| p.is_file()));
        drop(result);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        assert_eq!(std::fs::read(&existing).unwrap(), b"keep");
        std::fs::remove_file(existing).unwrap();
        std::fs::remove_dir(&dir).unwrap();
        assert!(compute(data, options(), Some(&dir), &Control::default()).is_err());
    }

    #[test]
    fn baked_normal_render_matches_the_high_level_slope() {
        use grid4d_raytrace::{CameraProjection, RenderCamera, RenderOptions, RenderScene, Texturing, render};
        let (mut doc, id) = patch();
        let material = doc.scene.materials_mut().insert(Material::new("Surface"));
        doc.scene
            .get_mut(id)
            .unwrap()
            .data
            .tags
            .push(Tag::Material(MaterialTag::new(Some(material))));
        let render_patch = |doc: &Document| {
            let mut evaluated = grid4d_eval::EvaluatedScene::for_render();
            evaluated.update(&doc.scene);
            let (pictures, missing) = crate::textures::decode_all(doc.scene.textures());
            assert!(missing.is_empty());
            let camera = RenderCamera {
                world: glam::camera::rh::view::look_at_mat4(Vec3::Y * 10., Vec3::ZERO, -Vec3::Z).inverse(),
                projection: CameraProjection::Parallel { half_height: 1.5 },
                lens: None,
                end: None,
            };
            let scene = RenderScene::textured(
                &evaluated,
                &Texturing {
                    materials: doc.scene.materials(),
                    pictures: &pictures,
                    camera,
                    aspect: 1.,
                    cameras: &[],
                    displacement_budget: 10000,
                },
            );
            render(
                &scene,
                &camera,
                &RenderOptions {
                    width: 12,
                    height: 12,
                    samples: 1,
                    bounces: 0,
                    ..Default::default()
                },
            )
        };
        let high = render_patch(&doc);
        let mut opts = options();
        opts.settings.maps = Maps::Normal;
        run(&mut doc, id, opts);
        let baked = render_patch(&doc);
        assert!(high.pixels.iter().all(|v| v[3] > 0.99 && v[0] > 0.01));
        for (a, b) in high.pixels.iter().zip(baked.pixels) {
            assert!((a[0] - b[0]).abs() < 0.005, "{a:?} {b:?}");
        }
    }
}
