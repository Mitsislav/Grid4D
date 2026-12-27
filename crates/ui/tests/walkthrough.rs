//! The interface rendered to pictures for review, in English and Greek and
//! in the Dark and Light themes: the workspace, every menu, the managers'
//! tabs, the windows and dialogs, and the viewport's menus — what the manual
//! shows, without a window or a mouse. Run by hand (it needs a graphics
//! adapter; a software one will do) and look at the pictures:
//!
//! `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored`

#![allow(clippy::unwrap_used, reason = "test code")]

use std::path::{Path, PathBuf};

use egui::accesskit::Role;
use egui_kittest::{Harness, kittest::Queryable, wgpu::WgpuTestRenderer};
use grid4d_scene::{Document, NodeId};
use grid4d_ui::{
    EditorState, ViewportPanel,
    i18n::Language,
    shell::Shell,
    theme::ColorTheme,
    workspace::{Pane, Workspace},
};

const SIZE: [f32; 2] = [1600.0, 900.0];

fn harness(language: Language, theme: ColorTheme) -> Harness<'static, Shell> {
    harness_with(Document::with_demo_scene(), language, theme)
}

fn harness_with(doc: Document, language: Language, theme: ColorTheme) -> Harness<'static, Shell> {
    let render_state = egui_kittest::wgpu::create_render_state(
        egui_kittest::wgpu::default_wgpu_setup(),
        egui_wgpu::RendererOptions::PREDICTABLE,
    );
    let viewport = ViewportPanel::new(Some(&render_state));
    let mut editor = EditorState::default();
    if let Some(&first) = doc.scene.roots().first() {
        editor.selection.set_single(first);
    }
    // What About shows: this checkout's commit (as build.rs gives the app).
    let commit = git(&["rev-parse", "--short=7", "HEAD"]);
    let date = git(&["log", "-1", "--format=%cs"]);
    editor.build = grid4d_ui::BuildInfo {
        version: env!("CARGO_PKG_VERSION"),
        commit: Box::leak(commit.into_boxed_str()),
        date: Box::leak(date.into_boxed_str()),
        licences: include_str!("../../../assets/THIRD_PARTY_LICENSES.txt"),
    };
    editor.preferences.language = language;
    editor.preferences.theme = theme;
    let shell = Shell::new(doc, editor, viewport, Workspace::default());
    let mut harness = Harness::builder()
        .with_size(SIZE)
        .with_step_dt(1.0 / 60.0)
        .renderer(WgpuTestRenderer::from_render_state(render_state))
        // The harness sets its own theme after the setup: name the same one.
        .with_theme(match theme {
            ColorTheme::Dark | ColorTheme::Darker => egui::Theme::Dark,
            ColorTheme::Light => egui::Theme::Light,
        })
        .with_context_setup(move |ctx| grid4d_ui::theme::apply(ctx, theme))
        .build_ui_state(|ui, shell: &mut Shell| shell.ui(ui), shell);
    harness.run_steps(4);
    harness
}

/// A line of git's output, empty without git.
fn git(args: &[&str]) -> String {
    std::process::Command::new("git")
        .args(args)
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// Runs frames until every texture's picture has loaded (or is known missing).
fn wait_for_textures(harness: &mut Harness<'_, Shell>) {
    for _ in 0..2000 {
        harness.run_steps(1);
        let shell = harness.state();
        let loading = shell.doc.scene.textures().iter().any(|(id, t)| {
            matches!(
                shell.editor.textures.status(id, t),
                grid4d_ui::textures::Status::Loading
            )
        });
        if !loading {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    harness.run_steps(1);
}

/// Runs frames until every material's preview ball is rendered.
fn wait_for_previews(harness: &mut Harness<'_, Shell>) {
    for _ in 0..2000 {
        harness.run_steps(1);
        let shell = harness.state();
        if !shell
            .editor
            .previews
            .pending(shell.doc.scene.materials(), &shell.editor.textures)
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    harness.run_steps(1);
}

fn save(harness: &mut Harness<'_, Shell>, dir: &Path, name: &str) {
    harness.run_steps(2);
    let image = harness.render().unwrap();
    let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), image.width(), image.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(image.as_raw())
        .unwrap();
}

/// The buttons in a row of the interface (`top`..`bottom` in points), left to
/// right: the main menu, a view's header.
fn buttons_in_row(harness: &Harness<'_, Shell>, top: f32, bottom: f32, left: f32, right: f32) -> Vec<egui::Pos2> {
    let mut centres: Vec<egui::Pos2> = harness
        .get_all_by_role(Role::Button)
        .map(|node| node.rect().center())
        .filter(|c| c.y > top && c.y < bottom && c.x > left && c.x < right)
        .collect();
    centres.sort_by(|a, b| a.x.total_cmp(&b.x));
    centres
}

fn click(harness: &mut Harness<'_, Shell>, at: egui::Pos2) {
    harness.hover_at(at);
    harness.run_steps(1);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    harness.run_steps(2);
}

fn close_popups(harness: &mut Harness<'_, Shell>) {
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
}

fn named(shell: &Shell, name: &str) -> NodeId {
    shell.doc.scene.iter().find(|(_, n)| n.data.name == name).unwrap().0
}

/// Opens a window by setting the editor state that shows it.
type Open = fn(&mut EditorState);

fn pass(dir: &Path, language: Language, theme: ColorTheme) {
    let tag = format!(
        "{}-{}",
        match language {
            Language::English => "en",
            Language::Greek => "el",
        },
        match theme {
            ColorTheme::Dark => "dark",
            ColorTheme::Darker => "darker",
            ColorTheme::Light => "light",
        }
    );
    let mut h = harness(language, theme);
    save(&mut h, dir, &format!("{tag}-00-workspace"));

    // Every main menu.
    let menus = buttons_in_row(&h, 0.0, 26.0, 0.0, SIZE[0] - 200.0);
    for (k, at) in menus.iter().enumerate() {
        click(&mut h, *at);
        save(&mut h, dir, &format!("{tag}-01-menu-{k:02}"));
        close_popups(&mut h);
    }

    // The viewport's header menus (the row under the command palette).
    let view = buttons_in_row(&h, 66.0, 90.0, 40.0, SIZE[0] * 0.65);
    for (k, at) in view.iter().take(6).enumerate() {
        click(&mut h, *at);
        save(&mut h, dir, &format!("{tag}-02-view-menu-{k}"));
        close_popups(&mut h);
    }

    // The managers that start as tabs behind others.
    for (k, pane) in [
        Pane::Takes,
        Pane::Layers,
        Pane::Coordinates,
        Pane::DopeSheet,
        Pane::FCurve,
        Pane::Materials,
        Pane::Textures,
        Pane::UvEditor,
    ]
    .into_iter()
    .enumerate()
    {
        h.state_mut().editor.panes.show = Some(pane);
        h.run_steps(3);
        save(&mut h, dir, &format!("{tag}-03-pane-{k}"));
    }

    // Materials and UVs (Grid4D 1.1): a material's page with a texture on a
    // number channel, its Material tag, the UV Editor on an unwrapped
    // sphere and its menus.
    {
        use grid4d_scene::{Channel, Material, MaterialTag, Tag, Texture, TextureSlot};
        let shell = h.state_mut();
        let picture = shell
            .doc
            .scene
            .textures_mut()
            .insert(Texture::linked(PathBuf::from("maps/rough.png")));
        let mut rough = Material::new("Rough");
        *rough.map_mut(Channel::Roughness) = Some(TextureSlot::new(picture));
        let rough = shell.doc.scene.materials_mut().insert(rough);
        let sphere = named(shell, "Sphere");
        shell.doc.scene.get_mut(sphere).unwrap().data.tags = vec![Tag::Material(MaterialTag::new(Some(rough)))];
        shell.editor.materials.selected = Some(rough);
        shell.editor.materials.shown = true;
        shell.editor.panes.show = Some(Pane::Attributes);
    }
    h.run_steps(3);
    save(&mut h, dir, &format!("{tag}-06-material"));
    {
        let shell = h.state_mut();
        shell.editor.materials.selected = None;
        shell.editor.materials.shown = false;
        let sphere = named(shell, "Sphere");
        shell.editor.selection.set_single(sphere);
        let tags = &shell.doc.scene.get(sphere).unwrap().data.tags;
        shell.editor.tag_selection = grid4d_ui::TagRef::at(sphere, tags, 0);
    }
    h.run_steps(3);
    save(&mut h, dir, &format!("{tag}-07-material-tag"));
    {
        let shell = h.state_mut();
        shell.editor.tag_selection = None;
        shell.editor.commands.push(grid4d_ui::EditorCommand::MakeEditable);
        shell
            .editor
            .commands
            .push(grid4d_ui::EditorCommand::UvCommand(grid4d_ui::uv_tools::UvOp::Unwrap));
        shell.panels.uv_editor.stretch = true;
        shell.editor.panes.show = Some(Pane::UvEditor);
    }
    h.run_steps(4);
    save(&mut h, dir, &format!("{tag}-08-uv-editor"));
    // The UV Editor's header menus: its pane is in the bottom tab group.
    for (k, label) in ["UV", "View", "Options"].into_iter().enumerate() {
        let text = grid4d_ui::i18n::tr(label);
        let buttons: Vec<egui::Pos2> = h.get_all_by_label(text).map(|node| node.rect().center()).collect();
        // The pane's own menu: the lowest one of that name on screen.
        if let Some(&at) = buttons.iter().max_by(|a, b| a.y.total_cmp(&b.y)) {
            click(&mut h, at);
            save(&mut h, dir, &format!("{tag}-09-uv-menu-{k}"));
            close_popups(&mut h);
        }
    }

    // The Attribute Manager on a few kinds of object.
    for (k, name) in ["Sphere", "Light", "Camera", "Group"].into_iter().enumerate() {
        let id = named(h.state(), name);
        h.state_mut().editor.selection.set_single(id);
        h.state_mut().editor.panes.show = Some(Pane::Attributes);
        h.run_steps(3);
        save(&mut h, dir, &format!("{tag}-04-attributes-{k}"));
    }

    // The windows and dialogs.
    let windows: [(&str, Open); 9] = [
        ("about", |e| e.show_about = true),
        ("licences", |e| {
            e.show_about = true;
            e.show_licences = true;
        }),
        ("preferences", |e| e.show_preferences = true),
        ("render-settings", |e| e.show_render_settings = true),
        ("optimize", |e| e.show_optimize = true),
        ("script-manager", |e| e.scripts.show = true),
        ("picture-viewer", |e| e.renders.viewer_open = true),
        ("render-queue", |e| {
            use grid4d_ui::render_queue::{JobStatus, JobTake, QueueJob};
            let mut done = QueueJob::new(PathBuf::from("bottle.g4d"), JobTake::Named("Wide".to_owned()));
            (done.status, done.done, done.total) = (JobStatus::Finished, 24, 24);
            let ready = QueueJob::new(PathBuf::from("bottle.g4d"), JobTake::Main);
            e.render_queue.jobs = vec![done, ready];
            e.show_render_queue = true;
        }),
        ("crash-report", |e| {
            e.crash.new_report = Some(PathBuf::from("crash-2026-11-01T13-41-07-4242.txt"))
        }),
    ];
    for (k, (name, open)) in windows.into_iter().enumerate() {
        open(&mut h.state_mut().editor);
        h.run_steps(3);
        save(&mut h, dir, &format!("{tag}-05-window-{k}-{name}"));
        let editor = &mut h.state_mut().editor;
        editor.show_about = false;
        editor.show_licences = false;
        editor.show_preferences = false;
        editor.show_render_settings = false;
        editor.show_optimize = false;
        editor.scripts.show = false;
        editor.renders.viewer_open = false;
        editor.show_render_queue = false;
        editor.crash.new_report = None;
        h.run_steps(2);
    }

    // The Render Settings' pages (the Sampling page with Adaptive and the
    // denoiser on, as new documents have them).
    h.state_mut().doc.render = grid4d_scene::RenderSettings::for_new_documents();
    h.state_mut().editor.show_render_settings = true;
    h.run_steps(3);
    for (k, page) in ["Sampling", "Passes"].into_iter().enumerate() {
        let label = grid4d_ui::i18n::tr(page).to_owned();
        let at = h.get_by_label(&label).rect().center();
        click(&mut h, at);
        h.run_steps(3);
        save(
            &mut h,
            dir,
            &format!("{tag}-07-render-settings-{k}-{}", page.to_lowercase()),
        );
    }
    h.state_mut().editor.show_render_settings = false;
    h.run_steps(2);

    // Modelling 2 (Grid4D 1.3): the Object pages of Phase 17's objects and
    // deformers, then its tools' pages on the editable sphere.
    use grid4d_scene::ObjectKindTag as K;
    for (k, kind) in [
        K::Boolean,
        K::Symmetry,
        K::Join,
        K::SplineBoolean,
        K::Reduce,
        K::Wrap,
        K::FollowSpline,
        K::Displace,
        K::ProjectToSurface,
        K::Smooth,
        K::Explode,
    ]
    .into_iter()
    .enumerate()
    {
        let id = h
            .state_mut()
            .doc
            .scene
            .insert(grid4d_scene::Node::new(kind.label(), kind.default_kind()));
        h.state_mut().editor.selection.set_single(id);
        h.state_mut().editor.panes.show = Some(Pane::Attributes);
        h.run_steps(3);
        let tab = h
            .get_all_by_label(grid4d_ui::i18n::tr("Object"))
            .map(|node| node.rect())
            .filter(|rect| rect.top() > SIZE[1] * 0.5)
            .min_by(|a, b| a.top().total_cmp(&b.top()));
        if let Some(tab) = tab {
            click(&mut h, tab.center());
        }
        save(
            &mut h,
            dir,
            &format!(
                "{tag}-10-object-{k:02}-{}",
                kind.label().to_lowercase().replace(' ', "-")
            ),
        );
    }
    let sphere = named(h.state(), "Sphere");
    for (k, (tool, mode)) in [
        (grid4d_ui::Tool::Bevel, grid4d_ui::EditMode::Edges),
        (grid4d_ui::Tool::Slide, grid4d_ui::EditMode::Edges),
        (grid4d_ui::Tool::Crease, grid4d_ui::EditMode::Edges),
        (grid4d_ui::Tool::PlaneCut, grid4d_ui::EditMode::Polygons),
        (grid4d_ui::Tool::ExtrudeAlongSpline, grid4d_ui::EditMode::Polygons),
        (grid4d_ui::Tool::Mirror, grid4d_ui::EditMode::Polygons),
        (grid4d_ui::Tool::Array, grid4d_ui::EditMode::Polygons),
        (grid4d_ui::Tool::Move, grid4d_ui::EditMode::Points),
    ]
    .into_iter()
    .enumerate()
    {
        let shell = h.state_mut();
        shell.editor.selection.set_single(sphere);
        (shell.editor.tool, shell.editor.mode) = (tool, mode);
        shell.editor.modeling_settings.bevel.shape = grid4d_geom::ops::BevelShape::Custom;
        shell.editor.panes.show = Some(Pane::Attributes);
        h.run_steps(3);
        save(&mut h, dir, &format!("{tag}-11-tool-{k}"));
    }
    let shell = h.state_mut();
    (shell.editor.tool, shell.editor.mode) = (grid4d_ui::Tool::Move, grid4d_ui::EditMode::Model);
    h.run_steps(2);
}

#[test]
#[ignore = "renders the interface for review; needs a graphics adapter"]
fn render_the_interface_for_review() {
    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    for language in [Language::English, Language::Greek] {
        for theme in [ColorTheme::Dark, ColorTheme::Light] {
            pass(&dir, language, theme);
        }
    }
    println!("pictures in {}", dir.display());
}

/// The manual's picture of a Sky: a still life under an afternoon sky in the
/// viewport, the Sky selected (its settings in the Attribute Manager):
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored sky_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn sky_picture() {
    use glam::Vec3;
    use grid4d_scene::{Material, MaterialTag, Node, ObjectKind, Sky, SunPlacement, Tag};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::new("Afternoon");
    let add = |doc: &mut Document, name: &str, color: [f32; 3], roughness: f32, metallic: f32| {
        let mut m = Material::new(name);
        (m.color, m.roughness, m.metallic) = (color, roughness, metallic);
        doc.scene.materials_mut().insert(m)
    };
    let grey = add(&mut doc, "Grey", [0.55, 0.55, 0.55], 0.8, 0.0);
    let red = add(&mut doc, "Red", [0.75, 0.08, 0.06], 0.3, 0.0);
    let chrome = add(&mut doc, "Chrome", [0.95, 0.95, 0.95], 0.08, 1.0);
    let gold = add(&mut doc, "Gold", [0.9, 0.7, 0.35], 0.3, 1.0);
    let mut put = |name: &str, kind: ObjectKind, position: Vec3, material| {
        let mut node = Node::new(name, kind).with_position(position);
        node.data.tags = vec![Tag::Material(MaterialTag::new(Some(material)))];
        doc.scene.insert(node);
    };
    put(
        "Floor",
        ObjectKind::Plane {
            width: 1200.0,
            depth: 1200.0,
            width_segments: 1,
            depth_segments: 1,
        },
        Vec3::ZERO,
        grey,
    );
    put(
        "Cube",
        ObjectKind::Cube {
            size: Vec3::splat(100.0),
            segments: [1, 1, 1],
        },
        Vec3::new(-110.0, 50.0, 0.0),
        red,
    );
    put(
        "Sphere",
        ObjectKind::Sphere {
            radius: 55.0,
            segments: 32,
        },
        Vec3::new(20.0, 55.0, 60.0),
        chrome,
    );
    put(
        "Torus",
        ObjectKind::Torus {
            ring_radius: 45.0,
            pipe_radius: 15.0,
            ring_segments: 32,
            pipe_segments: 12,
        },
        Vec3::new(130.0, 15.0, -30.0),
        gold,
    );
    let sky = doc.scene.insert(Node::new(
        "Sky",
        ObjectKind::Sky(Sky {
            placement: SunPlacement::Angles,
            elevation: 30f32.to_radians(),
            azimuth: 310f32.to_radians(),
            ..Sky::default()
        }),
    ));
    // Seen from low down, through a camera, so the sky shows above the floor.
    let eye = Vec3::new(-430.0, 120.0, -620.0);
    let look = glam::camera::rh::view::look_at_mat4(eye, Vec3::new(20.0, 70.0, 0.0), Vec3::Y).inverse();
    let camera = doc.scene.insert(
        Node::new(
            "Camera",
            ObjectKind::Camera {
                fov_y_deg: 40.0,
                lens: grid4d_scene::Lens::default(),
            },
        )
        .with_transform(grid4d_scene::Transform::from_matrix(&look)),
    );
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    h.state_mut().editor.view_camera = Some(camera);
    h.state_mut().editor.selection.set_single(sky);
    h.run_steps(4);
    // The Attribute Manager's Object tab (below the Object Manager's menu).
    let tab = h
        .get_all_by_label("Object")
        .map(|node| node.rect())
        .filter(|rect| rect.top() > SIZE[1] * 0.5)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    click(&mut h, tab.center());
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    save(&mut h, &dir, "sky-viewport");
}

/// The starter scenes as File ▸ New from Example opens them, in the viewport,
/// and the Render Settings with their Presets button:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored examples_picture`
#[test]
#[ignore = "renders pictures to look at; needs a graphics adapter"]
fn examples_picture() {
    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    for example in grid4d_ui::examples::Example::ALL {
        let mut h = harness_with(Document::new("empty"), Language::English, ColorTheme::Dark);
        h.state_mut()
            .editor
            .commands
            .push(grid4d_ui::EditorCommand::NewFromExample(example));
        // Few: a software renderer falls behind when frames queue up.
        h.run_steps(3);
        h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
        let name = example.label().to_lowercase().replace(' ', "-");
        save(&mut h, &dir, &format!("example-{name}"));
        if example == grid4d_ui::examples::Example::LoopingGrid {
            h.state_mut().editor.show_render_settings = true;
            h.run_steps(4);
            save(&mut h, &dir, "example-render-settings");
        }
    }
}

/// The manual's picture of light linking: a light that leaves out one of
/// two balls (no light on it, no shadow from it), selected:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored light_linking_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn light_linking_picture() {
    use glam::Vec3;
    use grid4d_scene::{LightShadow, LinkMode, Node, ObjectKind};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::new("Linking");
    doc.scene.insert(Node::new(
        "Floor",
        ObjectKind::Plane {
            width: 800.0,
            depth: 800.0,
            width_segments: 1,
            depth_segments: 1,
        },
    ));
    let ball = |name: &str, x: f32, colour: [f32; 3]| {
        Node::new(
            name,
            ObjectKind::Sphere {
                radius: 60.0,
                segments: 32,
            },
        )
        .with_position(Vec3::new(x, 60.0, 0.0))
        .with_color(colour)
    };
    doc.scene.insert(ball("Lit Ball", -110.0, [0.8, 0.25, 0.2]));
    let skipped = doc.scene.insert(ball("Skipped Ball", 110.0, [0.2, 0.4, 0.8]));
    let mut light = ObjectKind::light([1.0, 0.97, 0.9], 1.2);
    if let ObjectKind::Light { linking, shadow, .. } = &mut light {
        linking.mode = LinkMode::Exclude;
        linking.objects.push(skipped);
        *shadow = LightShadow::ShadowMaps;
    }
    let light = doc
        .scene
        .insert(Node::new("Key Light", light).with_position(Vec3::new(-150.0, 320.0, -120.0)));
    let eye = Vec3::new(0.0, 260.0, -560.0);
    let look = glam::camera::rh::view::look_at_mat4(eye, Vec3::new(0.0, 40.0, 0.0), Vec3::Y).inverse();
    let camera = doc.scene.insert(
        Node::new(
            "Camera",
            ObjectKind::Camera {
                fov_y_deg: 40.0,
                lens: grid4d_scene::Lens::default(),
            },
        )
        .with_transform(grid4d_scene::Transform::from_matrix(&look)),
    );
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    h.state_mut().editor.view_camera = Some(camera);
    h.state_mut().editor.selection.set_single(light);
    h.run_steps(4);
    // Shadows on in the view (Options ▸ Shadows).
    let options = h.get_by_label("Options").rect().center();
    click(&mut h, options);
    let shadows = h.get_by_label("Shadows").rect().center();
    click(&mut h, shadows);
    close_popups(&mut h);
    let tab = h
        .get_all_by_label("Object")
        .map(|node| node.rect())
        .filter(|rect| rect.top() > SIZE[1] * 0.5)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    click(&mut h, tab.center());
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    save(&mut h, &dir, "light-linking");
}

/// The manual's picture of the Boolean: a block with two holes drilled by
/// two cylinders (grouped as the second input), the Boolean selected:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored boolean_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn boolean_picture() {
    use grid4d_scene::{Node, ObjectKind, ObjectKindTag};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::new("Boolean");
    let boolean = doc
        .scene
        .insert(Node::new("Boolean", ObjectKindTag::Boolean.default_kind()));
    let block = ObjectKind::Cube {
        size: glam::Vec3::new(320.0, 120.0, 200.0),
        segments: [1, 1, 1],
    };
    doc.scene.insert_child(boolean, Node::new("Block", block)).unwrap();
    let cutters = doc
        .scene
        .insert_child(boolean, Node::new("Cutters", ObjectKind::Null))
        .unwrap();
    for (name, x) in [("Cylinder", -80.0), ("Cylinder.1", 80.0)] {
        let mut cylinder = Node::new(
            name,
            ObjectKind::Cylinder {
                radius: 40.0,
                height: 300.0,
                rotation_segments: 36,
                height_segments: 1,
            },
        );
        cylinder.data.transform.position = glam::Vec3::new(x, 0.0, 0.0);
        doc.scene.insert_child(cutters, cylinder).unwrap();
    }
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    h.state_mut()
        .editor
        .commands
        .push(grid4d_ui::EditorCommand::FrameSelected);
    h.run_steps(4);
    // The Attribute Manager's Object tab: the Boolean's own settings.
    let tab = h
        .get_all_by_label("Object")
        .map(|node| node.rect())
        .filter(|rect| rect.top() > SIZE[1] * 0.5)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    click(&mut h, tab.center());
    h.run_steps(2);
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    save(&mut h, &dir, "boolean");
}

/// The manual's picture of the Symmetry: a turned cone as one half, the
/// other made by the Symmetry, the Symmetry selected:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored symmetry_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn symmetry_picture() {
    use grid4d_scene::{Node, ObjectKindTag};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::new("Symmetry");
    let symmetry = doc
        .scene
        .insert(Node::new("Symmetry", ObjectKindTag::Symmetry.default_kind()));
    let mut wing = Node::new("Wing", ObjectKindTag::Cone.default_kind());
    wing.data.transform.position = glam::Vec3::new(110.0, 40.0, 0.0);
    wing.data.transform.rotation = glam::Vec3::new(0.0, 0.0, -0.7);
    doc.scene.insert_child(symmetry, wing).unwrap();
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    h.state_mut()
        .editor
        .commands
        .push(grid4d_ui::EditorCommand::FrameSelected);
    h.run_steps(4);
    let tab = h
        .get_all_by_label("Object")
        .map(|node| node.rect())
        .filter(|rect| rect.top() > SIZE[1] * 0.5)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    click(&mut h, tab.center());
    h.run_steps(2);
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    save(&mut h, &dir, "symmetry");
}

/// The manual's picture of the Spline Boolean: a plate extruded from a
/// rectangle minus two circles, the Spline Boolean selected:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored spline_boolean_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn spline_boolean_picture() {
    use grid4d_scene::{Node, ObjectKind, ObjectKindTag, ObjectParam};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::new("Spline Boolean");
    let extrude = doc
        .scene
        .insert(Node::new("Extrude", ObjectKindTag::Extrude.default_kind()));
    let mut kind = ObjectKindTag::SplineBoolean.default_kind();
    if let ObjectKind::SplineBoolean(settings) = &mut kind {
        settings.mode = grid4d_geom::spline_boolean::SplineBooleanMode::Subtract;
    }
    let boolean = doc
        .scene
        .insert_child(extrude, Node::new("Spline Boolean", kind))
        .unwrap();
    let mut plate = Node::new("Rectangle", ObjectKindTag::Rectangle.default_kind());
    plate.data.kind.set_param(ObjectParam::Width, 400.0);
    plate.data.kind.set_param(ObjectParam::Height, 200.0);
    doc.scene.insert_child(boolean, plate).unwrap();
    for x in [-100.0, 100.0] {
        let mut hole = Node::new("Circle", ObjectKindTag::Circle.default_kind());
        hole.data.kind.set_param(ObjectParam::Radius, 60.0);
        hole.data.transform.position.x = x;
        doc.scene.insert_child(boolean, hole).unwrap();
    }
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    h.state_mut()
        .editor
        .commands
        .push(grid4d_ui::EditorCommand::FrameSelected);
    h.run_steps(4);
    h.state_mut().editor.selection.set_single(boolean);
    h.run_steps(2);
    let tab = h
        .get_all_by_label("Object")
        .map(|node| node.rect())
        .filter(|rect| rect.top() > SIZE[1] * 0.5)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    click(&mut h, tab.center());
    h.run_steps(2);
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    save(&mut h, &dir, "spline_boolean");
}

/// The manual's picture of the Reduce: a sphere kept at 8 % beside the
/// whole one, the Reduce selected:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored reduce_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn reduce_picture() {
    use grid4d_scene::{Node, ObjectKind, ObjectKindTag, ObjectParam};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::new("Reduce");
    let mut kind = ObjectKindTag::Reduce.default_kind();
    kind.set_param(ObjectParam::Keep, 0.08);
    let mut reduce = Node::new("Reduce", kind);
    reduce.data.transform.position.x = -120.0;
    let reduce = doc.scene.insert(reduce);
    let ball = || {
        Node::new(
            "Sphere",
            ObjectKind::Sphere {
                radius: 100.0,
                segments: 48,
            },
        )
    };
    doc.scene.insert_child(reduce, ball()).unwrap();
    let mut whole = ball();
    whole.data.transform.position.x = 120.0;
    doc.scene.insert(whole);
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    h.state_mut().editor.commands.push(grid4d_ui::EditorCommand::FrameScene);
    h.run_steps(4);
    h.state_mut().editor.selection.set_single(reduce);
    h.run_steps(2);
    let tab = h
        .get_all_by_label("Object")
        .map(|node| node.rect())
        .filter(|rect| rect.top() > SIZE[1] * 0.5)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    click(&mut h, tab.center());
    h.run_steps(2);
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    save(&mut h, &dir, "reduce");
}

/// The manual's picture of soft selection: a plane in Points mode, its
/// centre point selected, the points around it tinted by their weight; the
/// Move tool's options with Soft Selection:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored soft_selection_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn soft_selection_picture() {
    use grid4d_scene::{MeshHandle, Node, ObjectKind};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::new("Soft Selection");
    let mut plane = grid4d_geom::primitives::plane(400.0, 400.0, 24, 24);
    // A gentle bump already pulled up, as a drag would leave it.
    let centre = plane.points().iter().position(|p| p.length() < 1e-3).unwrap();
    for p in plane.points_mut() {
        let t = (p.length() / 120.0).min(1.0);
        p.y += 60.0 * (1.0 - t * t * (3.0 - 2.0 * t));
    }
    let id = doc
        .scene
        .insert(Node::new("Plane", ObjectKind::polygon(MeshHandle::new(plane))));
    if let ObjectKind::Polygon { components, .. } = &mut doc.scene.get_mut(id).unwrap().data.kind {
        components.make_mut().selected.points.insert(centre);
    }
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    {
        let editor = &mut h.state_mut().editor;
        editor.mode = grid4d_ui::EditMode::Points;
        editor.tool = grid4d_ui::Tool::Move;
        editor.transform_settings.soft = grid4d_geom::soft::SoftSelection {
            enabled: true,
            radius: 120.0,
            ..grid4d_geom::soft::SoftSelection::default()
        };
        editor.commands.push(grid4d_ui::EditorCommand::FrameScene);
    }
    h.run_steps(4);
    let mode = h
        .get_all_by_label("Mode")
        .map(|node| node.rect())
        .filter(|rect| rect.top() > SIZE[1] * 0.5)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    click(&mut h, mode.center());
    h.run_steps(2);
    let tool = h.get_by_label("Tool").rect();
    click(&mut h, tool.center());
    h.run_steps(2);
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    save(&mut h, &dir, "soft_selection");
}

/// The manual's picture of Bevel's Custom profile: a box whose top edges are
/// bevelled with the Cove preset, the Bevel tool's page with the profile's
/// points:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored bevel_profile_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn bevel_profile_picture() {
    use grid4d_geom::ops::{BevelProfile, BevelShape, ProfilePreset};
    use grid4d_scene::{MeshHandle, Node, ObjectKind};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::new("Bevel");
    let cube = grid4d_geom::primitives::cube(glam::Vec3::new(300.0, 150.0, 200.0), [1, 1, 1]);
    // The top face's edges, by corner.
    let top = (0..cube.face_count()).find(|&f| cube.face_normal(f).y > 0.9).unwrap();
    let corners: grid4d_geom::BitSet = cube.corner_range(top).collect();
    let id = doc
        .scene
        .insert(Node::new("Box", ObjectKind::polygon(MeshHandle::new(cube))));
    if let ObjectKind::Polygon { components, .. } = &mut doc.scene.get_mut(id).unwrap().data.kind {
        components.make_mut().selected.edges = corners;
    }
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    h.run_steps(2);
    {
        let editor = &mut h.state_mut().editor;
        editor.mode = grid4d_ui::EditMode::Edges;
        editor.tool = grid4d_ui::Tool::Bevel;
        let bevel = &mut editor.modeling_settings.bevel;
        bevel.offset = 40.0;
        bevel.shape = BevelShape::Custom;
        bevel.profile = BevelProfile::preset(ProfilePreset::Cove);
        editor.commands.push(grid4d_ui::EditorCommand::ApplyMeshTool);
        editor.commands.push(grid4d_ui::EditorCommand::FrameScene);
    }
    h.run_steps(4);
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    save(&mut h, &dir, "bevel_profile");
}

/// The manual's picture of edge creases: a box under a Subdivision Surface,
/// its top edges creased to 100 % (sharp) and its middle ring left round,
/// in Edges mode with the Crease tool's page:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored crease_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn crease_picture() {
    use grid4d_scene::{ComponentState, Components, MeshHandle, Node, ObjectKind, ObjectKindTag};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::new("Creases");
    let sds = doc.scene.insert(Node::new(
        "Subdivision Surface",
        ObjectKindTag::SubdivisionSurface.default_kind(),
    ));
    let cube = grid4d_geom::primitives::cube(glam::Vec3::new(300.0, 200.0, 200.0), [1, 1, 1]);
    let top = (0..cube.face_count()).find(|&f| cube.face_normal(f).y > 0.9).unwrap();
    let topology = grid4d_geom::Topology::build(&cube);
    let mut state = ComponentState::default();
    for c in cube.corner_range(top) {
        let e = topology.corner_edge(c).unwrap() as usize;
        for &corner in topology.edge_corners(e) {
            state.creases.insert(corner, 100);
        }
    }
    let cage = doc
        .scene
        .insert_child(
            sds,
            Node::new(
                "Box",
                ObjectKind::Polygon {
                    mesh: MeshHandle::new(cube),
                    components: Components::new(state),
                },
            ),
        )
        .unwrap();
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    h.state_mut().editor.selection.set_single(cage);
    h.run_steps(2);
    {
        let editor = &mut h.state_mut().editor;
        editor.mode = grid4d_ui::EditMode::Edges;
        editor.tool = grid4d_ui::Tool::Crease;
        editor.commands.push(grid4d_ui::EditorCommand::FrameScene);
    }
    h.run_steps(4);
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    save(&mut h, &dir, "crease");
}

/// The manual's picture of the six deformers of step 17.9: a plane wrapped
/// round a cylinder, a bar laid along a circle, a displaced plane, a cube
/// pulled towards a sphere and an exploding sphere, the Displace selected:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored deformers_2_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn deformers_2_picture() {
    use glam::Vec3;
    use grid4d_geom::deformers as d;
    use grid4d_scene::{Node, ObjectKind, ObjectKindTag};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::new("Deformers");
    let at = |mut node: Node, x: f32| {
        node.data.transform.position = Vec3::new(x, 0.0, 0.0);
        node
    };
    // Wrap: a plane rolled into a tube (the deformer turned so its X and Y
    // lie in the plane).
    let sheet = doc.scene.insert(at(
        Node::new(
            "Sheet",
            ObjectKind::Plane {
                width: 300.0,
                depth: 150.0,
                width_segments: 40,
                depth_segments: 6,
            },
        ),
        -520.0,
    ));
    let mut wrap = Node::new(
        "Wrap",
        ObjectKind::Wrap(d::Wrap {
            width: 300.0,
            height: 150.0,
            radius: 300.0 / std::f32::consts::TAU,
            start: -2.6,
            end: 2.6,
            ..d::Wrap::default()
        }),
    );
    wrap.data.transform.rotation.y = std::f32::consts::FRAC_PI_2;
    doc.scene.insert_child(sheet, wrap).unwrap();
    // Follow Spline: a bar bent round a circle.
    let mut circle = Node::new("Track", ObjectKindTag::Circle.default_kind());
    if let ObjectKind::SplinePrimitive(primitive) = &mut circle.data.kind
        && let grid4d_geom::spline::SplineShape::Circle { radius, .. } = &mut primitive.shape
    {
        *radius = 110.0;
    }
    let circle = doc.scene.insert(at(circle, -260.0));
    let bar = doc.scene.insert(at(
        Node::new(
            "Bar",
            ObjectKind::Cube {
                size: Vec3::new(40.0, 400.0, 40.0),
                segments: [1, 40, 1],
            },
        ),
        -260.0,
    ));
    doc.scene
        .insert_child(
            bar,
            Node::new(
                "Follow Spline",
                ObjectKind::FollowSpline {
                    follow: d::FollowSpline::default(),
                    spline: Some(circle),
                },
            ),
        )
        .unwrap();
    // Displace: noise on a fine plane.
    let ground = doc.scene.insert(at(
        Node::new(
            "Ground",
            ObjectKind::Plane {
                width: 250.0,
                depth: 250.0,
                width_segments: 60,
                depth_segments: 60,
            },
        ),
        0.0,
    ));
    let displace = doc
        .scene
        .insert_child(
            ground,
            Node::new(
                "Displace",
                ObjectKind::Displace {
                    displace: d::Displace {
                        noise_scale: 40.0,
                        height: 60.0,
                        ..d::Displace::default()
                    },
                    texture: None,
                },
            ),
        )
        .unwrap();
    // Project to Surface: a cube pulled most of the way onto a ball.
    let mut ball = at(
        Node::new(
            "Ball",
            ObjectKind::Sphere {
                radius: 90.0,
                segments: 32,
            },
        ),
        260.0,
    );
    ball.data.visible_in_editor = false;
    let ball = doc.scene.insert(ball);
    let block = doc.scene.insert(at(
        Node::new(
            "Block",
            ObjectKind::Cube {
                size: Vec3::splat(160.0),
                segments: [8, 8, 8],
            },
        ),
        260.0,
    ));
    doc.scene
        .insert_child(
            block,
            Node::new(
                "Project to Surface",
                ObjectKind::ProjectToSurface {
                    project: d::ProjectToSurface {
                        strength: 0.75,
                        ..d::ProjectToSurface::default()
                    },
                    target: Some(ball),
                },
            ),
        )
        .unwrap();
    // Explode: a sphere a third of the way gone.
    let globe = doc.scene.insert(at(
        Node::new(
            "Globe",
            ObjectKind::Sphere {
                radius: 90.0,
                segments: 16,
            },
        ),
        520.0,
    ));
    doc.scene
        .insert_child(
            globe,
            Node::new(
                "Explode",
                ObjectKind::Explode(d::Explode {
                    strength: 0.3,
                    distance: 220.0,
                    ..d::Explode::default()
                }),
            ),
        )
        .unwrap();
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    h.state_mut().editor.selection.set_single(displace);
    h.run_steps(2);
    h.state_mut().editor.commands.push(grid4d_ui::EditorCommand::FrameScene);
    h.run_steps(4);
    // The Attribute Manager's Object tab: the Displace's own settings.
    let tab = h
        .get_all_by_label("Object")
        .map(|node| node.rect())
        .filter(|rect| rect.top() > SIZE[1] * 0.5)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    click(&mut h, tab.center());
    h.run_steps(2);
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    save(&mut h, &dir, "deformers-2");
}

/// The manual's picture of the Cloner 2 (step 18.4): cubes along a helix,
/// a honeycomb of spheres in a circle whose Clone Selection (selected, its
/// clones ringed) a Plain effector lifts, and cones scattered over a plane
/// by area:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored cloner_2_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn cloner_2_picture() {
    use glam::Vec3;
    use grid4d_geom::{
        cloner::{AlongSpline, Cloner, Distribution, Form, Honeycomb, Layout, Spread, Surface},
        effector::Effector,
        field::{Blend, FieldLayer, LayerSource},
    };
    use grid4d_scene::{CloneSelection, FieldList, Node, ObjectKind, ObjectKindTag, Tag};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::new("Cloner 2");
    let at = |mut node: Node, x: f32| {
        node.data.transform.position = Vec3::new(x, 0.0, 0.0);
        node
    };
    let cloner = |layout, object, effectors| ObjectKind::Cloner {
        cloner: Cloner {
            layout,
            ..Cloner::default()
        },
        object,
        effectors,
    };
    // Reset Coordinates ignores a child's own scale: small shapes instead.
    let small = |kind: ObjectKindTag, size: f32| {
        let shape = match kind {
            ObjectKindTag::Cube => ObjectKind::Cube {
                size: Vec3::splat(size),
                segments: [1, 1, 1],
            },
            ObjectKindTag::Sphere => ObjectKind::Sphere {
                radius: size * 0.5,
                segments: 16,
            },
            _ => ObjectKind::Cone {
                bottom_radius: size * 0.3,
                top_radius: 0.0,
                height: size,
                rotation_segments: 12,
                height_segments: 1,
            },
        };
        Node::new(kind.label(), shape)
    };
    // Along Spline: cubes evenly along a helix, turned with it.
    let helix = doc
        .scene
        .insert(at(Node::new("Helix", ObjectKindTag::Helix.default_kind()), -420.0));
    let along = doc.scene.insert(Node::new(
        "Along Spline",
        cloner(
            Layout::AlongSpline(AlongSpline {
                spread: Spread::Even,
                count: 40,
                ..AlongSpline::default()
            }),
            Some(helix),
            Vec::new(),
        ),
    ));
    doc.scene.insert_child(along, small(ObjectKindTag::Cube, 30.0)).unwrap();
    // Honeycomb: spheres in a circle, a Clone Selection lifted by a Plain
    // effector limited to it.
    let lift = doc.scene.insert(Node::new(
        "Plain",
        ObjectKind::PlainEffector {
            effector: Effector {
                position: Vec3::new(0.0, 60.0, 0.0),
                use_color: true,
                color: [0.15, 0.45, 1.0],
                ..Effector::plain()
            },
            fields: FieldList {
                layers: vec![FieldLayer::new(
                    LayerSource::Map(CloneSelection::DEFAULT_NAME.to_owned()),
                    Blend::Normal,
                )],
            },
        },
    ));
    let mut honeycomb = at(
        Node::new(
            "Honeycomb",
            cloner(
                Layout::Honeycomb(Honeycomb {
                    form: Form::Circle,
                    columns: 9,
                    rows: 9,
                    width: 420.0,
                    height: 420.0,
                    ..Honeycomb::default()
                }),
                None,
                vec![lift],
            ),
        ),
        0.0,
    );
    honeycomb.data.tags.push(Tag::CloneSelection(CloneSelection {
        name: CloneSelection::DEFAULT_NAME.to_owned(),
        clones: std::sync::Arc::new([20, 21, 22, 23, 29, 30, 31, 32, 38, 39, 40, 41].into_iter().collect()),
    }));
    let honeycomb = doc.scene.insert(honeycomb);
    doc.scene
        .insert_child(honeycomb, small(ObjectKindTag::Sphere, 42.0))
        .unwrap();
    // Object ▸ Surface: cones scattered over a plane by area.
    let mut ground = at(
        Node::new(
            "Ground",
            ObjectKind::Plane {
                width: 360.0,
                depth: 300.0,
                width_segments: 4,
                depth_segments: 4,
            },
        ),
        440.0,
    );
    ground.data.transform.rotation.x = 0.3;
    let ground = doc.scene.insert(ground);
    let scatter = doc.scene.insert(Node::new(
        "Scatter",
        cloner(
            Layout::Object(Surface {
                distribution: Distribution::Surface,
                count: 150,
                ..Surface::default()
            }),
            Some(ground),
            Vec::new(),
        ),
    ));
    doc.scene
        .insert_child(scatter, small(ObjectKindTag::Cone, 50.0))
        .unwrap();
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    {
        let shell = h.state_mut();
        shell.editor.selection.set_single(honeycomb);
        let tags = &shell.doc.scene.get(honeycomb).unwrap().data.tags;
        shell.editor.tag_selection = grid4d_ui::TagRef::at(honeycomb, tags, 0);
    }
    h.run_steps(2);
    h.state_mut().editor.commands.push(grid4d_ui::EditorCommand::FrameScene);
    h.run_steps(4);
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    save(&mut h, &dir, "cloner-2");
}

/// The manual's picture of Phase 18's motion graphics (§15.7 – §15.10): Text
/// Clones lifted letter by letter by a Step effector, a cube fractured into
/// cells a Sphere field pushes apart, and a Matrix grid filled with small
/// cubes that Trails join into one curve:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored motion_graphics_2_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn motion_graphics_2_picture() {
    use glam::Vec3;
    use grid4d_geom::{
        cloner::{Cloner, Distribution, GridArray, Layout, Surface},
        effector::{Effector, StepEffector},
        field::{Blend, Field, FieldLayer, Interpolation, LayerSource, Shape},
    };
    use grid4d_scene::{EffectorType, FieldList, Fracture, FractureMode, Node, ObjectKind, ObjectKindTag, TextClones};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::new("Motion graphics");
    // Text Clones stepped up letter by letter.
    let mut step = ObjectKind::new_effector(EffectorType::Step(StepEffector {
        curve: Interpolation::Linear,
        reverse: false,
    }));
    if let ObjectKind::Effector { effector, .. } = &mut step {
        effector.position = Vec3::new(0.0, 120.0, 0.0);
        effector.use_rotation = true;
        effector.rotation = Vec3::new(0.0, 0.0, 0.5);
    }
    let step = doc.scene.insert(Node::new("Step", step));
    let mut title = TextClones::default();
    title.text.text = "GRID".into();
    title.text.height = 120.0;
    title.text.align = grid4d_geom::spline::TextAlign::Center;
    let mut text = Node::new(
        "Text Clones",
        ObjectKind::TextClones {
            clones: title,
            effectors: vec![step],
        },
    );
    text.data.transform.position = Vec3::new(-420.0, 0.0, 0.0);
    doc.scene.insert(text);
    // A cube shattered, its middle pushed out.
    let mut core = Field::shape(Shape::Sphere);
    if let grid4d_geom::field::FieldKind::Shape(shape) = &mut core.kind {
        shape.size = Vec3::splat(200.0);
    }
    let mut push = Node::new(
        "Push",
        ObjectKind::PlainEffector {
            effector: Effector {
                position: Vec3::new(0.0, 140.0, 0.0),
                use_scale: true,
                uniform_scale: true,
                scale: Vec3::splat(-0.3),
                ..Effector::plain()
            },
            fields: FieldList {
                layers: vec![FieldLayer::new(LayerSource::Inline(core), Blend::Normal)],
            },
        },
    );
    // At the block's top corner: the pieces there fly up and shrink.
    push.data.transform.position = Vec3::new(120.0, 140.0, -80.0);
    let push = doc.scene.insert(push);
    let mut fracture = Node::new(
        "Fracture",
        ObjectKind::Fracture {
            fracture: Fracture {
                mode: FractureMode::Cells,
                count: 40,
                gap: 2.0,
                ..Fracture::default()
            },
            source: None,
            inner: None,
            effectors: vec![push],
        },
    );
    fracture.data.transform.position = Vec3::new(40.0, 60.0, 0.0);
    let fracture = doc.scene.insert(fracture);
    let mut block = Node::new("Block", ObjectKindTag::Cube.default_kind());
    if let ObjectKind::Cube { size, .. } = &mut block.data.kind {
        *size = Vec3::splat(160.0);
    }
    doc.scene.insert_child(fracture, block).unwrap();
    // A Matrix grid filled with small cubes, joined by Trails.
    let mut matrix = Node::new(
        "Matrix",
        ObjectKind::Matrix {
            cloner: Cloner {
                layout: Layout::Grid(GridArray {
                    count: [4, 1, 4],
                    size: Vec3::splat(60.0),
                    ..GridArray::default()
                }),
                ..Cloner::default()
            },
            object: None,
            effectors: Vec::new(),
            show: grid4d_scene::MatrixShow::Axes,
            size: 20.0,
        },
    );
    matrix.data.transform.position = Vec3::new(420.0, 0.0, 0.0);
    let matrix = doc.scene.insert(matrix);
    let filler = doc.scene.insert(Node::new(
        "Cloner",
        ObjectKind::Cloner {
            cloner: Cloner {
                layout: Layout::Object(Surface {
                    distribution: Distribution::Vertex,
                    ..Surface::default()
                }),
                ..Cloner::default()
            },
            object: Some(matrix),
            effectors: Vec::new(),
        },
    ));
    let mut small = Node::new("Cube", ObjectKindTag::Cube.default_kind());
    if let ObjectKind::Cube { size, .. } = &mut small.data.kind {
        *size = Vec3::splat(24.0);
    }
    doc.scene.insert_child(filler, small).unwrap();
    doc.scene.insert(Node::new(
        "Trails",
        ObjectKind::Trails(grid4d_scene::Trails {
            objects: vec![filler],
            mode: grid4d_scene::TrailMode::Connect,
            smooth: true,
            ..grid4d_scene::Trails::default()
        }),
    ));
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    h.state_mut().editor.selection.set_single(fracture);
    h.run_steps(2);
    h.state_mut().editor.commands.push(grid4d_ui::EditorCommand::FrameScene);
    h.run_steps(4);
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    save(&mut h, &dir, "motion-graphics-2");
}

/// The manual's picture of the render region: the demo scene with a region
/// over part of the view, rendered there by the Render View:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored render_region_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn render_region_picture() {
    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::with_demo_scene();
    doc.render.region = grid4d_scene::RenderRegion::new(2600, 3000, 6400, 7400);
    doc.render.samples = 32;
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    h.run_steps(4);
    h.state_mut().editor.commands.push(grid4d_ui::EditorCommand::RenderView);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        h.run_steps(1);
        let done = h
            .state()
            .editor
            .renders
            .view_render()
            .is_some_and(|view| view.progress().is_none() && view.picture.has_pixels());
        if done || std::time::Instant::now() > deadline {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    save(&mut h, &dir, "render-region");
}

/// The *Animated Title*'s movie on its way in the Picture Viewer, rendered by
/// the graphics card, for the manual's steps:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored title_on_the_card`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics card"]
fn title_on_the_card() {
    use grid4d_scene::FrameRange;
    use grid4d_ui::EditorCommand;

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness_with(Document::new("empty"), Language::English, ColorTheme::Dark);
    h.state_mut().editor.commands.push(EditorCommand::NewFromExample(
        grid4d_ui::examples::Example::AnimatedTitle,
    ));
    h.run_steps(3);
    let shell = h.state_mut();
    shell.editor.renders.use_graphics_cards();
    shell.doc.render.frames = FrameRange::Manual { from: 70, to: 119 };
    shell.doc.render.output = dir.join("movie/title").to_string_lossy().into_owned();
    shell.editor.commands.push(EditorCommand::RenderToPictureViewer);
    // Some frames are done, the next one is nearly clean: tried until the
    // picture taken shows that.
    let started = std::time::Instant::now();
    let nearly_clean = |h: &Harness<'_, Shell>| {
        let picture = h.state().editor.renders.shown_picture();
        picture.is_some_and(|p| p.frames_done >= 5 && p.samples >= 24)
    };
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    loop {
        assert!(started.elapsed().as_secs() < 120, "no such moment came");
        // Not more often: the tests draw in software, and frames would pile up.
        h.run_steps(1);
        if h.state()
            .editor
            .renders
            .shown_picture()
            .is_some_and(|p| p.frames_done >= 5)
        {
            save(&mut h, &dir, "title-on-the-card");
            if nearly_clean(&h) {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    println!("{:?}", h.state().editor.renders.shown_picture().map(|p| &p.by));
}

/// Preferences ▸ Render ▸ Render With and a render of the graphics card in
/// the Picture Viewer, which names it.
#[test]
#[ignore = "renders a picture for the manual; needs a graphics card"]
fn render_with_picture() {
    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    for (language, name) in [(Language::English, "render-with"), (Language::Greek, "render-with-el")] {
        let mut harness = harness(language, ColorTheme::Dark);
        grid4d_ui::i18n::set_language(language);
        let shell = harness.state_mut();
        shell.editor.renders.use_graphics_cards();
        (shell.doc.render.width, shell.doc.render.height) = (960, 540);
        shell.doc.render.samples = 128;
        shell.editor.show_preferences = true;
        shell
            .editor
            .commands
            .push(grid4d_ui::EditorCommand::RenderToPictureViewer);
        harness.run_steps(2);
        save(&mut harness, &dir, &format!("{name}-preparing"));
        while harness.state().editor.renders.is_rendering() {
            harness.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        harness.run_steps(3);
        // The two windows side by side, each moved by its title bar.
        for (title, to) in [("Picture Viewer", [730.0, 110.0]), ("Preferences", [1127.0, 110.0])] {
            let title = grid4d_ui::i18n::tr(title);
            let windows = harness.query_all_by_label(title).map(|node| node.rect());
            let window = windows.max_by(|a, b| a.area().total_cmp(&b.area())).unwrap();
            let from = window.right_top() + egui::vec2(-80.0, 17.0);
            harness.drag_at(from);
            harness.run_steps(2);
            harness.hover_at(to.into());
            harness.run_steps(2);
            harness.drop_at(to.into());
            harness.run_steps(2);
        }
        save(&mut harness, &dir, name);
        let editor = &harness.state().editor;
        println!("{:?}", editor.renders.shown_picture().map(|p| (&p.by, p.elapsed)));
    }
}

/// The manual's picture of the Render Queue: three jobs (two takes of one
/// shot finished and rendering, a file that could not be read):
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored render_queue_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn render_queue_picture() {
    use grid4d_ui::render_queue::{JobFrames, JobStatus, JobTake, QueueJob};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness(Language::English, ColorTheme::Dark);
    {
        let editor = &mut h.state_mut().editor;
        let shot = PathBuf::from("C:/Projects/Bottle/bottle.g4d");
        let mut wide = QueueJob::new(shot.clone(), JobTake::Named("Wide".to_owned()));
        (wide.status, wide.done, wide.total) = (JobStatus::Finished, 48, 48);
        wide.message = "48 of 48 frames saved".to_owned();
        let mut close = QueueJob::new(shot, JobTake::Named("Close".to_owned()));
        close.frames = JobFrames::Manual {
            from: 0,
            to: 23,
            step: 1,
        };
        close.output = Some("renders/close".to_owned());
        let mut old = QueueJob::new(PathBuf::from("C:/Projects/Old/turntable.g4d"), JobTake::RenderTake);
        (old.status, old.message) = (
            JobStatus::Error,
            "The system cannot find the file specified.".to_owned(),
        );
        editor.render_queue.jobs = vec![wide, close, old];
        editor.show_render_queue = true;
    }
    h.run_steps(4);
    h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
    save(&mut h, &dir, "render-queue");
}

/// The manual's picture of the Save page set up for a movie, and that movie
/// rendered in both formats (`movie/turntable.mp4`, `.mov`) to look at in a
/// player:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored movie_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn movie_picture() {
    use grid4d_scene::{Axis, Curve, Denoise, FrameRange, ImageFormat, Interpolation, Key, Param, Track};
    use grid4d_ui::EditorCommand;

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::with_demo_scene();
    let line = |frame, value| Key {
        interpolation: Interpolation::Linear,
        ..Key::new(frame, value)
    };
    let cube = doc.scene.roots()[0];
    doc.scene.get_mut(cube).unwrap().data.tracks.push(Track {
        param: Param::Rotation(Axis::X),
        curve: Curve::from_keys([line(0.0, 0.0), line(90.0, std::f32::consts::TAU)]),
    });
    let sphere = doc.scene.roots()[1];
    doc.scene.get_mut(sphere).unwrap().data.tracks.push(Track {
        param: Param::Position(Axis::Y),
        curve: Curve::from_keys([Key::new(0.0, 80.0), Key::new(45.0, 320.0), Key::new(90.0, 80.0)]),
    });
    doc.render.width = 640;
    doc.render.height = 360;
    doc.render.samples = 8;
    doc.render.denoise = Denoise::Final;
    doc.render.frames = FrameRange::All;
    doc.render.format = ImageFormat::Mp4;
    doc.render.output = "C:/Projects/Shot/renders/shot".into();
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    let folder = dir.join("movie");
    let output = |name: &str| folder.join(name).to_string_lossy().into_owned();
    h.state_mut().editor.show_render_settings = true;
    h.run_steps(4);
    let page = h
        .get_all_by_label("Save")
        .map(|node| node.rect().center())
        .next()
        .unwrap();
    click(&mut h, page);
    save(&mut h, &dir, "render-settings-movie");
    h.state_mut().editor.show_render_settings = false;

    for (format, step) in [(ImageFormat::Mp4, 1), (ImageFormat::Mov, 2)] {
        let shell = h.state_mut();
        shell.doc.render.output = output("turntable");
        shell.doc.render.format = format;
        shell.doc.render.frame_step = step;
        shell.editor.commands.push(EditorCommand::RenderToPictureViewer);
        let started = std::time::Instant::now();
        h.run_steps(2);
        while h.state().editor.renders.is_busy() {
            assert!(started.elapsed().as_secs() < 600, "the render did not end");
            std::thread::sleep(std::time::Duration::from_millis(20));
            h.run_steps(1);
        }
        let picture = h.state().editor.renders.shown_picture().unwrap();
        println!("{} in {:.1?}", picture.note, started.elapsed());
        assert!(!picture.failed);
        assert!(folder.join(format!("turntable.{}", format.extension())).exists());
        save(&mut h, &dir, &format!("picture-viewer-{}", format.extension()));
    }
}

/// The manual's picture of the Dope Sheet: four objects that come in one after
/// the other, the keys of two of them selected across their tracks (and the
/// same in Greek, Light, to check that the texts fit):
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored dope_sheet`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn dope_sheet_picture() {
    use grid4d_scene::{Axis, Interpolation, Key, Param};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    for (tag, language, theme) in [
        ("en-dark", Language::English, ColorTheme::Dark),
        ("el-light", Language::Greek, ColorTheme::Light),
    ] {
        let mut doc = Document::with_demo_scene();
        let roots: Vec<NodeId> = doc.scene.roots().to_vec();
        for (i, &id) in roots.iter().take(4).enumerate() {
            let start = 10.0 * i as f64;
            let data = &mut doc.scene.get_mut(id).unwrap().data;
            let y = data.transform.position.y;
            for (frame, value) in [(0.0, y + 300.0), (15.0, y), (35.0, y), (50.0, y + 60.0)] {
                data.insert_key(Param::Position(Axis::Y), Key::new(start + frame, value));
            }
            for (frame, value) in [(0.0, 0.0), (15.0, 1.5), (50.0, 3.0)] {
                data.insert_key(Param::Rotation(Axis::X), Key::new(start + frame, value));
            }
            if i == 1 {
                for frame in [15.0, 20.0, 30.0] {
                    let key = Key {
                        interpolation: Interpolation::Step,
                        ..Key::new(start + frame, 1.0)
                    };
                    data.insert_key(Param::Scale(Axis::Y), key);
                }
            }
        }
        doc.time.set_frame(25);
        let mut h = harness_with(doc, language, theme);
        h.state_mut().editor.panes.layout = Some(grid4d_ui::workspace::Layout::Animate);
        h.run_steps(2);
        h.state_mut().editor.panes.show = Some(Pane::DopeSheet);
        h.run_steps(2);
        let shell = h.state_mut();
        for &id in &roots[1..3] {
            for track in &shell.doc.scene.get(id).unwrap().data.tracks {
                for key in track.curve.keys().iter().filter(|k| k.frame >= 25.0 && k.frame <= 60.0) {
                    shell.editor.dope.keys.insert(grid4d_ui::CurveKey {
                        node: id,
                        param: track.param,
                        frame: key.frame,
                    });
                }
            }
        }
        h.run_steps(4);
        save(&mut h, &dir, &format!("dope-sheet-{tag}"));
    }
}

/// A bent leg with a foot (cm), closed.
fn leg_mesh() -> grid4d_geom::PolyMesh {
    use glam::Vec3;
    // Middle, the way the leg goes there, half its width and depth.
    let rings = [
        (Vec3::new(0.0, 100.0, 0.0), Vec3::NEG_Y, 10.5, 10.5),
        (Vec3::new(0.0, 92.0, 0.5), Vec3::NEG_Y, 10.5, 10.5),
        (Vec3::new(0.0, 74.0, 3.0), Vec3::new(0.0, -1.0, 0.14), 9.0, 9.5),
        (Vec3::new(0.0, 58.0, 5.4), Vec3::new(0.0, -1.0, 0.1), 7.0, 7.5),
        (Vec3::new(0.0, 51.0, 6.0), Vec3::NEG_Y, 6.4, 7.0),
        (Vec3::new(0.0, 44.0, 5.0), Vec3::new(0.0, -1.0, -0.12), 6.0, 6.4),
        (Vec3::new(0.0, 34.0, 2.6), Vec3::new(0.0, -1.0, -0.18), 6.2, 7.0),
        (Vec3::new(0.0, 18.0, 0.6), Vec3::new(0.0, -1.0, -0.06), 4.4, 4.8),
        (Vec3::new(0.0, 10.0, 0.6), Vec3::new(0.0, -1.0, 0.4), 4.2, 5.6),
        (Vec3::new(0.0, 6.0, 5.0), Vec3::new(0.0, -0.35, 1.0), 4.6, 5.4),
        (Vec3::new(0.0, 4.6, 13.0), Vec3::new(0.0, -0.12, 1.0), 5.2, 4.0),
        (Vec3::new(0.0, 3.2, 20.0), Vec3::Z, 4.6, 2.6),
        (Vec3::new(0.0, 2.6, 23.0), Vec3::Z, 2.6, 1.4),
    ];
    let count = 24u16;
    let mut points = Vec::new();
    for (middle, way, wide, deep) in rings {
        let front = way.normalize().cross(Vec3::X);
        for k in 0..count {
            let (sin, cos) = (std::f32::consts::TAU * f32::from(k) / f32::from(count)).sin_cos();
            points.push(middle + Vec3::X * (cos * wide) + front * (sin * deep));
        }
    }
    let count = u32::from(count);
    let last = u32::try_from(rings.len()).unwrap() - 1;
    let mut faces: Vec<Vec<u32>> = Vec::new();
    for ring in 0..last {
        for k in 0..count {
            let next = (k + 1) % count;
            let at = |ring: u32, k: u32| ring * count + k;
            faces.push(vec![at(ring, k), at(ring, next), at(ring + 1, next), at(ring + 1, k)]);
        }
    }
    faces.push((0..count).rev().collect());
    faces.push((0..count).map(|k| last * count + k).collect());
    grid4d_geom::PolyMesh::from_faces(points, faces).unwrap()
}

/// The manual's picture of joints: a leg drawn with the Joint tool, by
/// clicks, seen from the side; the knee selected.
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored joints`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn joints_picture() {
    use glam::Vec3;
    use grid4d_scene::{Lens, MeshHandle, Node, ObjectKind};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    for (tag, language, theme) in [
        ("en-dark", Language::English, ColorTheme::Dark),
        ("el-light", Language::Greek, ColorTheme::Light),
    ] {
        let mut doc = Document::new("Leg");
        let mesh = leg_mesh();
        assert!(grid4d_geom::Topology::build(&mesh).is_closed());
        doc.scene
            .insert(Node::new("Leg", ObjectKind::polygon(MeshHandle::new(mesh))));
        let eye = Vec3::new(150.0, 75.0, 105.0);
        let look = glam::camera::rh::view::look_at_mat4(eye, Vec3::new(0.0, 48.0, 4.0), Vec3::Y).inverse();
        let camera = doc.scene.insert(
            Node::new(
                "Camera",
                ObjectKind::Camera {
                    fov_y_deg: 36.0,
                    lens: Lens::default(),
                },
            )
            .with_transform(grid4d_scene::Transform::from_matrix(&look)),
        );
        let mut h = harness_with(doc, language, theme);
        h.state_mut().editor.view_camera = Some(camera);
        h.state_mut().editor.selection = grid4d_ui::Selection::default();
        h.state_mut().editor.tool = grid4d_ui::Tool::Joint;
        h.run_steps(3);
        for (place, name) in [
            (Vec3::new(0.0, 93.0, 0.5), "Left Hip"),
            (Vec3::new(0.0, 51.0, 6.0), "Left Knee"),
            (Vec3::new(0.0, 9.0, 1.0), "Left Ankle"),
            (Vec3::new(0.0, 4.0, 18.0), "Left Toes"),
        ] {
            let at = h.state().panels.viewport.screen_position(place).unwrap();
            let held = egui::Modifiers::COMMAND;
            for pressed in [None, Some(true), Some(false)] {
                let event = pressed.map_or(egui::Event::PointerMoved(at), |pressed| egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: held,
                });
                h.event_modifiers(event, held);
                h.run_steps(1);
            }
            h.run_steps(20); // never a double click
            let shell = h.state_mut();
            let id = shell.editor.selection.active().unwrap();
            let placed = shell.doc.scene.world_matrix(id).w_axis.truncate();
            println!("{name}: {placed}, asked for {place}");
            assert!(placed.x.abs() < 2.5, "in the middle of the leg: {placed}");
            shell.doc.scene.get_mut(id).unwrap().data.name = name.into();
        }
        let shell = h.state_mut();
        let knee = named(shell, "Left Knee");
        shell.editor.selection.set_single(knee);
        h.hover_at(egui::pos2(5.0, 895.0));
        h.run_steps(4);
        save(&mut h, &dir, &format!("joints-{tag}"));
    }
}

/// The manual's picture of a skin: the same leg bound to its joints, the knee
/// bent, its Weights tag's page open.
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored skin`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn skin_picture() {
    use glam::Vec3;
    use grid4d_scene::{Joint, Lens, MeshHandle, Node, ObjectKind, TagKind, Tags};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    for (tag, language, theme) in [
        ("en-dark", Language::English, ColorTheme::Dark),
        ("el-light", Language::Greek, ColorTheme::Light),
    ] {
        let mut doc = Document::new("Leg");
        let leg = doc
            .scene
            .insert(Node::new("Leg", ObjectKind::polygon(MeshHandle::new(leg_mesh()))));
        let mut above: Option<(NodeId, Vec3)> = None;
        let mut joints = Vec::new();
        for (place, name) in [
            (Vec3::new(0.0, 93.0, 0.5), "Left Hip"),
            (Vec3::new(0.0, 51.0, 6.0), "Left Knee"),
            (Vec3::new(0.0, 9.0, 1.0), "Left Ankle"),
            (Vec3::new(0.0, 4.0, 18.0), "Left Toes"),
        ] {
            let mut joint = Node::new(name, ObjectKind::Joint(Joint::default()));
            joint.data.transform.position = place - above.map_or(Vec3::ZERO, |(_, at)| at);
            let id = match above {
                Some((above, _)) => doc.scene.insert_child(above, joint).unwrap(),
                None => doc.scene.insert(joint),
            };
            above = Some((id, place));
            joints.push(id);
        }
        let eye = Vec3::new(150.0, 75.0, 75.0);
        let look = glam::camera::rh::view::look_at_mat4(eye, Vec3::new(0.0, 52.0, -8.0), Vec3::Y).inverse();
        let camera = doc.scene.insert(
            Node::new(
                "Camera",
                ObjectKind::Camera {
                    fov_y_deg: 36.0,
                    lens: Lens::default(),
                },
            )
            .with_transform(grid4d_scene::Transform::from_matrix(&look)),
        );
        let mut h = harness_with(doc, language, theme);
        h.state_mut().editor.view_camera = Some(camera);
        h.state_mut().editor.selection.set_all([leg, joints[0]]);
        h.run_steps(3);
        h.state_mut()
            .editor
            .commands
            .push(grid4d_ui::EditorCommand::BindToJoints);
        h.run_steps(3);
        let shell = h.state_mut();
        // The hip forwards, the knee back, the foot level.
        for (joint, by) in [(joints[0], -0.75), (joints[1], 1.5), (joints[2], -0.75)] {
            shell.doc.scene.get_mut(joint).unwrap().data.transform.rotation.y = by;
        }
        shell.editor.selection.set_single(leg);
        let tags = &shell.doc.scene.get(leg).unwrap().data.tags;
        let index = tags.tag_index(TagKind::Weights).unwrap();
        shell.editor.tag_selection = grid4d_ui::TagRef::at(leg, tags, index);
        h.hover_at(egui::pos2(5.0, 895.0));
        h.run_steps(4);
        save(&mut h, &dir, &format!("skin-{tag}"));

        // The brush over the bent knee, whose weights are shown.
        let shell = h.state_mut();
        shell.editor.commands.push(grid4d_ui::EditorCommand::PaintWeights(leg));
        shell
            .editor
            .commands
            .push(grid4d_ui::EditorCommand::ChooseJoint(joints[1]));
        shell.editor.sculpt.radius = 40.0;
        h.run_steps(3);
        let mut eval = grid4d_eval::EvaluatedScene::new();
        eval.update(&h.state().doc.scene);
        let knee = eval.joints()[1].place;
        let at = h.state().panels.viewport.screen_position(knee).unwrap();
        h.hover_at(at);
        h.run_steps(4);
        save(&mut h, &dir, &format!("joint-weights-{tag}"));
        h.state_mut().editor.joint_paint.show_all = true;
        h.run_steps(4);
        save(&mut h, &dir, &format!("all-joints-{tag}"));
        for (dialog, name) in [
            (grid4d_ui::joint_weights::Dialog::Mirror, "mirror-weights"),
            (grid4d_ui::joint_weights::Dialog::ClearSmall, "clear-weights"),
        ] {
            h.state_mut().editor.joint_paint.dialog = Some(dialog);
            h.run_steps(4);
            save(&mut h, &dir, &format!("{name}-{tag}"));
        }
    }
}

/// A cup without a handle, open at the top.
fn cup_mesh() -> grid4d_geom::PolyMesh {
    use glam::Vec3;
    let sides = 48_u32;
    let rings = [(6.5, -9.0), (8.0, 9.0), (7.2, 9.0), (5.8, -8.0)];
    let (mut points, mut faces) = (Vec::new(), Vec::new());
    for (radius, y) in rings {
        for k in 0..sides {
            let turn = k as f32 / sides as f32 * std::f32::consts::TAU;
            points.push(Vec3::new(turn.sin() * radius, y, turn.cos() * radius));
        }
    }
    for ring in 0..u32::try_from(rings.len()).unwrap() - 1 {
        for k in 0..sides {
            let at = |ring: u32, k: u32| ring * sides + k % sides;
            faces.push(vec![at(ring, k), at(ring, k + 1), at(ring + 1, k + 1), at(ring + 1, k)]);
        }
    }
    faces.push((0..sides).rev().collect());
    faces.push((sides * 3..sides * 4).collect());
    grid4d_geom::PolyMesh::from_faces(points, faces).unwrap()
}

/// The manual's pictures of IK and of a Constraint: the bound leg with its hips
/// lowered, the goal and the pole in the view, the IK tag's page open; and a
/// cup between two hands.
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored poses`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn poses_pictures() {
    use glam::Vec3;
    use grid4d_scene::{Constraint, ConstraintMode, ConstraintTarget, Joint, Lens, MeshHandle, Node, ObjectKind, Tag};
    use grid4d_ui::EditorCommand;

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let camera = |doc: &mut Document, eye: Vec3, at: Vec3| {
        let look = glam::camera::rh::view::look_at_mat4(eye, at, Vec3::Y).inverse();
        let kind = ObjectKind::Camera {
            fov_y_deg: 36.0,
            lens: Lens::default(),
        };
        let camera = Node::new("Camera", kind).with_transform(grid4d_scene::Transform::from_matrix(&look));
        doc.scene.insert(camera)
    };
    let chain = |doc: &mut Document, places: &[(Vec3, &str)]| {
        let mut joints: Vec<NodeId> = Vec::new();
        for (i, &(place, name)) in places.iter().enumerate() {
            let mut joint = Node::new(name, ObjectKind::Joint(Joint::default()));
            joint.data.transform.position = place - if i > 0 { places[i - 1].0 } else { Vec3::ZERO };
            joints.push(match joints.last() {
                Some(&above) => doc.scene.insert_child(above, joint).unwrap(),
                None => doc.scene.insert(joint),
            });
        }
        joints
    };
    let open_tag = |h: &mut Harness<'_, Shell>, id: NodeId| {
        let shell = h.state_mut();
        shell.editor.selection.set_single(id);
        let tags = &shell.doc.scene.get(id).unwrap().data.tags;
        shell.editor.tag_selection = grid4d_ui::TagRef::at(id, tags, 0);
        h.hover_at(egui::pos2(5.0, 895.0));
        h.run_steps(4);
    };
    for (tag, language, theme) in [
        ("en-dark", Language::English, ColorTheme::Dark),
        ("el-light", Language::Greek, ColorTheme::Light),
    ] {
        let mut doc = Document::new("Leg");
        let leg = doc
            .scene
            .insert(Node::new("Leg", ObjectKind::polygon(MeshHandle::new(leg_mesh()))));
        let joints = chain(
            &mut doc,
            &[
                (Vec3::new(0.0, 93.0, 0.5), "Left Hip"),
                (Vec3::new(0.0, 51.0, 6.0), "Left Knee"),
                (Vec3::new(0.0, 9.0, 1.0), "Left Ankle"),
                (Vec3::new(0.0, 4.0, 18.0), "Left Toes"),
            ],
        );
        let eye = camera(&mut doc, Vec3::new(190.0, 65.0, 60.0), Vec3::new(0.0, 42.0, 26.0));
        let mut h = harness_with(doc, language, theme);
        h.state_mut().editor.view_camera = Some(eye);
        h.state_mut().editor.selection.set_all([leg, joints[0]]);
        h.run_steps(3);
        h.state_mut().editor.commands.push(EditorCommand::BindToJoints);
        h.run_steps(3);
        h.state_mut().editor.selection.set_all([joints[0], joints[2]]);
        h.state_mut().editor.commands.push(EditorCommand::AddIk);
        h.run_steps(3);
        let shell = h.state_mut();
        shell.doc.scene.get_mut(joints[0]).unwrap().data.transform.position -= Vec3::new(0.0, 24.0, 6.0);
        open_tag(&mut h, joints[0]);
        save(&mut h, &dir, &format!("ik-{tag}"));

        // A cup half-way from one hand to the other.
        let mut doc = Document::new("Hands");
        let hands = [("Left", -1.0), ("Right", 1.0)].map(|(side, x)| {
            let name = |what: &str| format!("{side} {what}");
            let (shoulder, elbow, hand) = (name("Shoulder"), name("Elbow"), name("Hand"));
            let arm = chain(
                &mut doc,
                &[
                    (Vec3::new(x * 42.0, 60.0, -20.0), shoulder.as_str()),
                    (Vec3::new(x * 48.0, 28.0, -8.0), elbow.as_str()),
                    (Vec3::new(x * 9.0, 25.0, 17.0), hand.as_str()),
                ],
            );
            arm[2]
        });
        let cup = Vec3::new(0.0, 24.0, 18.0);
        let mut cup = Node::new("Cup", ObjectKind::polygon(MeshHandle::new(cup_mesh()))).with_position(cup);
        cup.data.display_color = [0.75, 0.3, 0.12];
        cup.data.tags = vec![Tag::Constraint(Constraint {
            targets: Vec::new(),
            ..Constraint::default()
        })];
        let cup = doc.scene.insert(cup);
        let world = doc.scene.world_matrix(cup);
        let targets = hands.iter().zip(0..).map(|(&hand, id)| {
            let mut target = ConstraintTarget::new(id, Some(hand));
            target.keep(ConstraintMode::Parent, world, doc.scene.world_matrix(hand));
            target
        });
        let targets: Vec<_> = targets.collect();
        let data = &mut doc.scene.get_mut(cup).unwrap().data;
        if let Some(Tag::Constraint(constraint)) = data.tags.first_mut() {
            constraint.targets = targets;
        }
        let eye = camera(&mut doc, Vec3::new(35.0, 78.0, 150.0), Vec3::new(0.0, 36.0, 0.0));
        let mut h = harness_with(doc, language, theme);
        h.state_mut().editor.view_camera = Some(eye);
        h.run_steps(3);
        open_tag(&mut h, cup);
        save(&mut h, &dir, &format!("constraint-{tag}"));
    }
}

/// The manual's picture of the Along Path tag: a camera on a circle round the
/// demo scene, looking at the cube, its tag's page open (and the same in
/// Greek, Light, to check that the texts fit):
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored along_path`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn along_path_picture() {
    use grid4d_scene::{AlongPath, Key, Node, ObjectKindTag, Param, Tag};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    for (tag, language, theme) in [
        ("en-dark", Language::English, ColorTheme::Dark),
        ("el-light", Language::Greek, ColorTheme::Light),
    ] {
        let mut doc = Document::with_demo_scene();
        let find = |doc: &Document, name: &str| doc.scene.iter().find(|(_, n)| n.data.name == name).unwrap().0;
        let (camera, cube) = (find(&doc, "Camera"), find(&doc, "Cube"));
        let mut rail = Node::new("Rail", ObjectKindTag::Circle.default_kind());
        rail.data.transform.position.y = 220.0;
        rail.data.transform.rotation.y = std::f32::consts::FRAC_PI_2;
        rail.data.transform.scale = glam::Vec3::splat(3.0);
        let rail = doc.scene.insert(rail);
        let data = &mut doc.scene.get_mut(camera).unwrap().data;
        data.tags = vec![
            Tag::AlongPath(AlongPath {
                spline: Some(rail),
                ..AlongPath::for_kind(&data.kind)
            }),
            Tag::Target(grid4d_scene::Target {
                target: Some(cube),
                ..grid4d_scene::Target::default()
            }),
        ];
        data.insert_key(Param::PathPosition, Key::new(0.0, 0.0));
        data.insert_key(Param::PathPosition, Key::new(90.0, 1.0));
        doc.time.set_frame(0);
        let mut h = harness_with(doc, language, theme);
        let shell = h.state_mut();
        shell.editor.selection.set_single(camera);
        shell.editor.tag_selection =
            Some(camera).and_then(|id| grid4d_ui::TagRef::at(id, &shell.doc.scene.get(id).unwrap().data.tags, 0));
        shell.editor.commands.push(grid4d_ui::EditorCommand::FrameScene);
        h.run_steps(4);
        save(&mut h, &dir, &format!("along-path-{tag}"));

        // Its Target tag's page, and the menu they come from.
        let shell = h.state_mut();
        let tags = &shell.doc.scene.get(camera).unwrap().data.tags;
        shell.editor.tag_selection = grid4d_ui::TagRef::at(camera, tags, 1);
        h.run_steps(4);
        save(&mut h, &dir, &format!("target-{tag}"));
        let menu = grid4d_ui::i18n::tr("Tags");
        h.get_by_role_and_label(Role::Button, menu).click();
        h.run_steps(4);
        save(&mut h, &dir, &format!("tags-menu-{tag}"));
    }
}

/// A WAV file of drum-like beats, half a second apart, louder every fourth.
fn beats(seconds: u32) -> Vec<u8> {
    let count = seconds * 8_000;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + count * 2).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend([1, 0, 1, 0]);
    file.extend(8_000u32.to_le_bytes());
    file.extend(16_000u32.to_le_bytes());
    file.extend([2, 0, 16, 0]);
    file.extend(b"data");
    file.extend((count * 2).to_le_bytes());
    for i in 0..count {
        let (beat, t) = (i / 4_000, (i % 4_000) as f32 / 8_000.0);
        let loud = if beat % 4 == 0 { 0.9 } else { 0.5 };
        let tone = (t * 110.0 * std::f32::consts::TAU).sin() + 0.4 * (t * 1_370.0 * std::f32::consts::TAU).sin();
        let value = loud * (-t * 9.0).exp() * tone / 1.4;
        file.extend(((value * 32_000.0) as i16).to_le_bytes());
    }
    file
}

/// The manual's pictures of the sound: the strip in the Timeline with the
/// project page beside it, and the strip in the Dope Sheet:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored sound`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn sound_picture() {
    use grid4d_scene::{Axis, Key, Param, Sound, TextureSource};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    for (tag, language, theme) in [
        ("en-dark", Language::English, ColorTheme::Dark),
        ("el-light", Language::Greek, ColorTheme::Light),
    ] {
        let mut doc = Document::with_demo_scene();
        let first = doc.scene.roots()[0];
        let data = &mut doc.scene.get_mut(first).unwrap().data;
        for beat in 0..6u32 {
            let y = if beat % 2 == 0 { 100.0 } else { 220.0 };
            data.insert_key(Param::Position(Axis::Y), Key::new(f64::from(10 + beat * 15), y));
        }
        doc.sound = Some(Sound {
            start: 10,
            ..Sound::new(TextureSource::Embedded {
                file_name: "beat.wav".into(),
                bytes: beats(3).into(),
            })
        });
        doc.time.set_frame(40);
        let mut h = harness_with(doc, language, theme);
        h.state_mut().editor.selection.clear();
        while !matches!(h.state().editor.sound.status(), grid4d_ui::sound::Status::Ready(_)) {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        h.run_steps(3);
        save(&mut h, &dir, &format!("sound-{tag}"));
        h.state_mut().editor.panes.layout = Some(grid4d_ui::workspace::Layout::Animate);
        h.run_steps(2);
        h.state_mut().editor.panes.show = Some(Pane::DopeSheet);
        h.run_steps(4);
        save(&mut h, &dir, &format!("sound-dope-{tag}"));
    }
}

/// The manual's picture of the ten-second title (§10.8): the letters of the
/// *Animated Title* as objects, their keys in the Dope Sheet on the beats of a
/// sound, those of the second word selected (and the same in Greek, Light):
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored title_picture`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn title_picture() {
    use grid4d_scene::{Axis, Key, ObjectKind, Param, Sound, TextureSource};
    use grid4d_ui::EditorCommand;

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    for (tag, language, theme) in [
        ("en-dark", Language::English, ColorTheme::Dark),
        ("el-light", Language::Greek, ColorTheme::Light),
    ] {
        let mut h = harness_with(Document::new("empty"), language, theme);
        h.state_mut().editor.commands.push(EditorCommand::NewFromExample(
            grid4d_ui::examples::Example::AnimatedTitle,
        ));
        h.run_steps(3);
        let shell = h.state_mut();
        let title = shell.editor.selection.active().unwrap();
        if let ObjectKind::TextClones { clones, .. } = &mut shell.doc.scene.get_mut(title).unwrap().data.kind {
            clones.text.text = "MOTION STUDIO".into();
            clones.text.height = 120.0;
        }
        // The letters stand still by then.
        shell.doc.time.set_frame(119);
        h.run_steps(3);
        let shell = h.state_mut();
        shell.editor.commands.push(EditorCommand::MakeEditable);
        h.run_steps(3);
        let shell = h.state_mut();
        let title = shell.editor.selection.active().unwrap();
        let letters = shell.doc.scene.get(title).unwrap().children().to_vec();
        for (i, &id) in letters.iter().enumerate() {
            let data = &mut shell.doc.scene.get_mut(id).unwrap().data;
            let y = data.transform.position.y;
            let (land, second) = if i < 6 { (60.0, false) } else { (120.0, true) };
            for (frame, y) in [(land - 10.0, y + 700.0), (land, y)] {
                data.insert_key(Param::Position(Axis::Y), Key::new(frame, y));
                if second {
                    shell.editor.dope.keys.insert(grid4d_ui::CurveKey {
                        node: id,
                        param: Param::Position(Axis::Y),
                        frame,
                    });
                }
            }
        }
        shell.doc.sound = Some(Sound::new(TextureSource::Embedded {
            file_name: "beat.wav".into(),
            bytes: beats(10).into(),
        }));
        shell.doc.time.set_range(0, 299);
        shell.doc.time.set_frame(115);
        shell.editor.selection.clear();
        for &id in &letters {
            shell.editor.selection.add(id);
        }
        shell.editor.dope.only_selected = true;
        shell.editor.panes.layout = Some(grid4d_ui::workspace::Layout::Animate);
        h.run_steps(2);
        h.state_mut().editor.panes.show = Some(Pane::DopeSheet);
        while !matches!(h.state().editor.sound.status(), grid4d_ui::sound::Status::Ready(_)) {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        h.run_steps(3);
        // Every letter on a row of its own.
        let pos = egui::pos2(700.0, 750.0);
        h.hover_at(pos);
        h.run_steps(1);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.run_steps(3);
        h.get_by_label(grid4d_ui::i18n::tr("Collapse All")).click();
        h.run_steps(3);
        h.hover_at(egui::pos2(SIZE[0] * 0.5, SIZE[1] - 4.0));
        h.run_steps(3);
        save(&mut h, &dir, &format!("title-{tag}"));
    }
}

/// Real movies with a sound, to check in players: a cube that jumps on every
/// beat (MP4 and MOV), from frame 0 with the sound at frame 10:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored movies_with_a_sound`
#[test]
#[ignore = "renders movies to look at and listen to"]
fn movies_with_a_sound() {
    use grid4d_scene::{Axis, FrameRange, ImageFormat, Key, Param, Sound, TextureSource};
    use grid4d_ui::render_queue::{JobStatus, JobTake, QueueJob};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness_with(Document::new("other"), Language::English, ColorTheme::Dark);
    for (name, format) in [("beat-mp4", ImageFormat::Mp4), ("beat-mov", ImageFormat::Mov)] {
        let mut doc = Document::with_demo_scene();
        let first = doc.scene.roots()[0];
        let data = &mut doc.scene.get_mut(first).unwrap().data;
        for beat in 0..6 {
            let frame = f64::from(10 + beat * 15);
            data.insert_key(Param::Position(Axis::Y), Key::new(frame, 250.0));
            data.insert_key(Param::Position(Axis::Y), Key::new(frame + 8.0, 100.0));
            data.insert_key(Param::Position(Axis::Y), Key::new(frame + 14.0, 100.0));
        }
        doc.sound = Some(Sound {
            start: 10,
            ..Sound::new(TextureSource::Embedded {
                file_name: "beat.wav".into(),
                bytes: beats(3).into(),
            })
        });
        doc.render.format = format;
        (doc.render.width, doc.render.height, doc.render.samples) = (320, 180, 8);
        doc.render.frames = FrameRange::All;
        doc.render.output = name.to_owned();
        let path = dir.join(format!("{name}.g4d"));
        grid4d_io::save(&doc, &path).unwrap();
        let queue = &mut h.state_mut().editor.render_queue;
        queue.jobs.push(QueueJob::new(path, JobTake::RenderTake));
    }
    h.state_mut().editor.render_queue.start();
    let started = std::time::Instant::now();
    let ended = |status| matches!(status, JobStatus::Finished | JobStatus::Error);
    while !h.state().editor.render_queue.jobs.iter().all(|job| ended(job.status)) {
        assert!(started.elapsed().as_secs() < 300);
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for job in &h.state().editor.render_queue.jobs {
        assert_eq!(job.status, JobStatus::Finished, "{}", job.message);
    }
}

/// The manual's picture of the Texture Manager: a few pictures (one embedded,
/// one missing), in the Animate layout where the bottom pane is tall:
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test -p grid4d-ui --test walkthrough -- --ignored texture_manager`
#[test]
#[ignore = "renders a picture for the manual; needs a graphics adapter"]
fn texture_manager_picture() {
    use grid4d_scene::{ColorSpace, Texture, TextureSource};

    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    let maps = dir.join("maps");
    std::fs::create_dir_all(&maps).unwrap();
    // Small pictures drawn here: planks, a checker, a sky gradient.
    let picture = |name: &str, colour: &dyn Fn(u32, u32) -> [u8; 3]| {
        let (w, h) = (256u32, 256u32);
        let mut pixels = Vec::with_capacity(256 * 256 * 3);
        for y in 0..h {
            for x in 0..w {
                pixels.extend(colour(x, y));
            }
        }
        let path = maps.join(name);
        grid4d_io::save_png(&path, w, h, grid4d_io::Channels::Rgb, &pixels).unwrap();
        path
    };
    let byte = |v: u32| u8::try_from(v.min(255)).unwrap();
    let planks = picture("oak planks.png", &|x, y| {
        let grain = (x * 7 + (y / 64) * 37) % 23;
        [byte(150 + grain * 2), byte(100 + grain), byte(60)]
    });
    let checker = picture("checker.png", &|x, y| {
        if (x / 32 + y / 32) % 2 == 0 {
            [230, 230, 230]
        } else {
            [40, 40, 40]
        }
    });
    let sky = picture("sky.png", &|_, y| [byte(90 + y / 4), byte(140 + y / 3), 235]);

    let mut doc = Document::with_demo_scene();
    doc.name = "Lighthouse".to_owned();
    let textures = doc.scene.textures_mut();
    textures.insert(Texture::linked(planks));
    let roughness = textures.insert(Texture {
        color_space: ColorSpace::Linear,
        ..Texture::linked(checker)
    });
    textures.get_mut(roughness).unwrap().name = "Roughness checker".to_owned();
    textures.insert(Texture {
        name: "Sky".to_owned(),
        source: TextureSource::Embedded {
            file_name: "sky.png".to_owned(),
            bytes: std::fs::read(sky).unwrap().into(),
        },
        color_space: ColorSpace::Srgb,
    });
    textures.insert(Texture::linked(maps.join("brick wall.jpg")));
    // Saved and opened again, so the manager shows paths from its folder.
    let file = dir.join("Lighthouse.g4d");
    grid4d_io::save(&doc, &file).unwrap();
    let mut h = harness_with(Document::new("Untitled"), Language::English, ColorTheme::Dark);
    h.state_mut()
        .editor
        .commands
        .push(grid4d_ui::EditorCommand::OpenFile(file));
    h.run_steps(2);
    {
        let shell = h.state_mut();
        let selected = shell
            .doc
            .scene
            .textures()
            .iter()
            .find(|(_, t)| t.name == "Roughness checker")
            .map(|(id, _)| id);
        shell.editor.panes.layout = Some(grid4d_ui::workspace::Layout::Animate);
        shell.editor.texture_selection = selected;
    }
    let _ = roughness;
    h.run_steps(2);
    h.state_mut().editor.panes.show = Some(Pane::Textures);
    // The pictures load in the background.
    for _ in 0..500 {
        h.run_steps(1);
        let shell = h.state();
        let loading = shell.doc.scene.textures().iter().any(|(id, t)| {
            matches!(
                shell.editor.textures.status(id, t),
                grid4d_ui::textures::Status::Loading
            )
        });
        if !loading {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    save(&mut h, &dir, "texture-manager");

    // A material using two of them, in the Attribute Manager.
    {
        let shell = h.state_mut();
        let named_texture = |name: &str| {
            shell
                .doc
                .scene
                .textures()
                .iter()
                .find(|(_, t)| t.name == name)
                .map(|(id, _)| id)
                .unwrap()
        };
        let (planks, checker) = (named_texture("oak planks"), named_texture("Roughness checker"));
        let mut oak = grid4d_scene::Material::new("Oak Floor");
        oak.roughness = 0.6;
        *oak.map_mut(grid4d_scene::Channel::BaseColor) = Some(grid4d_scene::TextureSlot {
            tiling: [2.0, 2.0],
            ..grid4d_scene::TextureSlot::new(planks)
        });
        *oak.map_mut(grid4d_scene::Channel::Roughness) = Some(grid4d_scene::TextureSlot {
            range: [0.3, 0.8],
            ..grid4d_scene::TextureSlot::new(checker)
        });
        let id = shell.doc.scene.materials_mut().insert(oak);
        shell.editor.materials.selected = Some(id);
        shell.editor.materials.shown = true;
        shell.editor.panes.layout = Some(grid4d_ui::workspace::Layout::Standard);
    }
    h.run_steps(3);
    wait_for_previews(&mut h);
    save(&mut h, &dir, "material-channels");

    // A label projected as a box over the floor material, on an editable cube.
    {
        let shell = h.state_mut();
        let cube = shell.doc.scene.iter().find(|(_, n)| n.data.name == "Cube").unwrap().0;
        shell.editor.selection.set_single(cube);
        shell.editor.materials.shown = false;
        shell.editor.commands.push(grid4d_ui::EditorCommand::MakeEditable);
    }
    h.run_steps(2);
    {
        let shell = h.state_mut();
        let cube = shell.doc.scene.iter().find(|(_, n)| n.data.name == "Cube").unwrap().0;
        let oak = shell.doc.scene.materials().ids()[0];
        let mut label = grid4d_scene::Material::new("Label");
        label.color = [0.8, 0.12, 0.08];
        let label = shell.doc.scene.materials_mut().insert(label);
        shell.doc.scene.get_mut(cube).unwrap().data.tags.extend([
            grid4d_scene::Tag::Material(grid4d_scene::MaterialTag::new(Some(oak))),
            grid4d_scene::Tag::Material(grid4d_scene::MaterialTag {
                projection: grid4d_scene::Projection::Box,
                tiling: [2.0, 1.0],
                rotation: 15f32.to_radians(),
                placement: Some(grid4d_scene::Placement {
                    position: glam::Vec3::new(0.0, 20.0, 0.0),
                    rotation: glam::Vec3::ZERO,
                    size: glam::Vec3::new(200.0, 120.0, 200.0),
                }),
                ..grid4d_scene::MaterialTag::new(Some(label))
            }),
        ]);
        let tags = &shell.doc.scene.get(cube).unwrap().data.tags;
        let last = tags.len() - 1;
        shell.editor.tag_selection = grid4d_ui::TagRef::at(cube, tags, last);
    }
    h.run_steps(3);
    wait_for_previews(&mut h);
    save(&mut h, &dir, "material-tag");

    // Preview balls in the Material Manager and the Attribute Manager.
    {
        let shell = h.state_mut();
        let mut make = |name: &str, change: &dyn Fn(&mut grid4d_scene::Material)| {
            let mut material = grid4d_scene::Material::new(name);
            change(&mut material);
            shell.doc.scene.materials_mut().insert(material)
        };
        make("Red Plastic", &|m| (m.color, m.roughness) = ([0.7, 0.04, 0.03], 0.3));
        let gold = make("Gold", &|m| {
            (m.color, m.metallic, m.roughness) = ([1.0, 0.71, 0.29], 1.0, 0.3);
        });
        make("Rubber", &|m| (m.color, m.roughness) = ([0.03, 0.03, 0.035], 1.0));
        make("Glow", &|m| {
            (m.color, m.emission, m.emission_strength) = ([0.0; 3], [0.2, 0.8, 1.0], 1.5);
        });
        shell.editor.materials.selected = Some(gold);
        shell.editor.materials.shown = true;
        shell.editor.panes.show = Some(Pane::Materials);
    }
    wait_for_previews(&mut h);
    save(&mut h, &dir, "material-previews");

    // Textures in the viewport: planks tiled on a floor, a Box projection on
    // the cube, a Spherical one on the sphere, a missing picture on the
    // cylinder.
    {
        use grid4d_scene::{Channel, Material, MaterialTag, Node, ObjectKindTag, Projection, Tag, TextureSlot};
        let shell = h.state_mut();
        let scene = &mut shell.doc.scene;
        let texture = |scene: &grid4d_scene::Scene, name: &str| {
            scene
                .textures()
                .iter()
                .find(|(_, t)| t.name == name)
                .map(|(id, _)| id)
                .unwrap()
        };
        let (planks, checker, bricks) = (
            texture(scene, "oak planks"),
            texture(scene, "Roughness checker"),
            texture(scene, "brick wall"),
        );
        let mut textured = |name: &str, picture, tiling: [f32; 2]| {
            let mut material = Material::new(name);
            *material.map_mut(Channel::BaseColor) = Some(TextureSlot {
                tiling,
                ..TextureSlot::new(picture)
            });
            scene.materials_mut().insert(material)
        };
        let (floor, crate_, ball, wall) = (
            textured("Floor", planks, [4.0, 4.0]),
            textured("Crate", planks, [1.0, 1.0]),
            textured("Checker", checker, [4.0, 2.0]),
            textured("Bricks", bricks, [1.0, 1.0]),
        );
        let tag = |material, projection| {
            vec![Tag::Material(MaterialTag {
                projection,
                ..MaterialTag::new(Some(material))
            })]
        };
        let named = |scene: &grid4d_scene::Scene, name: &str| {
            scene
                .iter()
                .find(|(_, n)| n.data.name == name)
                .map(|(id, _)| id)
                .unwrap()
        };
        for (name, material, projection) in [
            ("Cube", crate_, Projection::Box),
            ("Sphere", ball, Projection::Spherical),
            ("Cylinder", wall, Projection::Uv),
        ] {
            let id = named(scene, name);
            scene.get_mut(id).unwrap().data.tags = tag(material, projection);
        }
        let mut plane = Node::new("Floor", ObjectKindTag::Plane.default_kind());
        plane.data.tags = tag(floor, Projection::Uv);
        scene.insert(plane);

        // A label over the crate: a red disc on each side, cut out by an
        // Opacity picture.
        let maps = dir.join("maps");
        let mut picture = |name: &str, texel: &dyn Fn(f32, f32) -> [u8; 3]| {
            let side = 128u32;
            let mut pixels = Vec::new();
            for y in 0..side {
                for x in 0..side {
                    let at = |v: u32| f32::from(u16::try_from(v).unwrap()) / 128.0;
                    pixels.extend(texel(at(x), at(y)));
                }
            }
            let path = maps.join(name);
            grid4d_io::save_png(&path, side, side, grid4d_io::Channels::Rgb, &pixels).unwrap();
            scene.textures_mut().insert(Texture {
                color_space: ColorSpace::Linear,
                ..Texture::linked(path)
            })
        };
        let disc = picture("label mask.png", &|x, y| {
            let inside = (x - 0.5).hypot(y - 0.5) < 0.42;
            if inside { [255; 3] } else { [0; 3] }
        });
        // Round studs, as a normal picture (+Y up the picture).
        let studs = picture("studs normal.png", &|x, y| {
            let (cx, cy) = ((x * 4.0).fract() * 2.0 - 1.0, (y * 4.0).fract() * 2.0 - 1.0);
            let r = cx.hypot(cy);
            let n = if r < 0.75 {
                let (nx, ny) = (cx / 0.75, -cy / 0.75);
                let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
                glam::Vec3::new(nx, ny, nz).normalize()
            } else {
                glam::Vec3::Z
            };
            let byte = |c: f32| u8::try_from(((c * 0.5 + 0.5) * 255.0).round() as u32).unwrap();
            [byte(n.x), byte(n.y), byte(n.z)]
        });
        let mut label = Material::new("Label Disc");
        label.color = [0.75, 0.05, 0.03];
        *label.map_mut(Channel::Opacity) = Some(TextureSlot::new(disc));
        let label = scene.materials_mut().insert(label);
        let mut studded = Material::new("Studs");
        (studded.color, studded.roughness) = ([0.1, 0.25, 0.8], 0.35);
        *studded.map_mut(Channel::Normal) = Some(TextureSlot::new(studs));
        let studded = scene.materials_mut().insert(studded);
        let cube = named(scene, "Cube");
        scene
            .get_mut(cube)
            .unwrap()
            .data
            .tags
            .push(Tag::Material(MaterialTag::new(Some(label))));
        let boxed = named(scene, "Box");
        scene.get_mut(boxed).unwrap().data.tags = tag(studded, Projection::Box);
        shell.editor.materials.shown = false;
        shell.editor.tag_selection = None;
        let sphere = named(scene, "Sphere");
        shell.editor.selection.set_single(cube);
        shell.editor.selection.toggle(sphere);
        shell.editor.selection.toggle(boxed);
        shell.editor.commands.push(grid4d_ui::EditorCommand::FrameSelected);
    }
    h.run_steps(3);
    h.state_mut().editor.selection.clear();
    wait_for_textures(&mut h);
    wait_for_previews(&mut h);
    save(&mut h, &dir, "viewport-textures");

    // The same view in the Render View: the pictures, the label's cut-out
    // and the studs path-traced, with a glass ball beside them.
    {
        use grid4d_scene::{Material, MaterialTag, Node, ObjectKind, Tag};
        let shell = h.state_mut();
        let scene = &mut shell.doc.scene;
        let mut glass = Material::new("Glass");
        (glass.color, glass.roughness, glass.transmission) = ([0.85, 0.95, 1.0], 0.05, 1.0);
        let glass = scene.materials_mut().insert(glass);
        let mut ball = Node::new(
            "Glass Ball",
            ObjectKind::Sphere {
                radius: 60.0,
                segments: 32,
            },
        )
        .with_position(glam::Vec3::new(0.0, 60.0, 260.0));
        ball.data.tags = vec![Tag::Material(MaterialTag::new(Some(glass)))];
        scene.insert(ball);
        shell.doc.render.samples = 48;
        shell.doc.render.bounces = 4;
        shell.editor.commands.push(grid4d_ui::EditorCommand::RenderView);
    }
    for _ in 0..4000 {
        h.run_steps(1);
        let done = h
            .state()
            .editor
            .renders
            .view_render()
            .is_some_and(|view| !view.is_rendering());
        if done {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    save(&mut h, &dir, "render-textures");

    // The UV Editor beside the viewport (Modeling): the sphere unwrapped
    // (cut by the way its polygons face), its stretch shown, one island
    // selected, over the checker picture of its material.
    {
        let shell = h.state_mut();
        shell.editor.renders.clear_view();
        let sphere = named(shell, "Sphere");
        shell.editor.selection.set_single(sphere);
        shell.editor.commands.push(grid4d_ui::EditorCommand::MakeEditable);
        shell
            .editor
            .commands
            .push(grid4d_ui::EditorCommand::UvCommand(grid4d_ui::uv_tools::UvOp::Unwrap));
        shell.editor.mode = grid4d_ui::EditMode::Polygons;
        shell.panels.uv_editor.stretch = true;
        shell.editor.panes.layout = Some(grid4d_ui::workspace::Layout::Modeling);
        shell.editor.panes.show = Some(Pane::UvEditor);
    }
    h.run_steps(4);
    {
        let shell = h.state_mut();
        let sphere = named(shell, "Sphere");
        let grid4d_scene::ObjectKind::Polygon { mesh, .. } = &shell.doc.scene.get(sphere).unwrap().data.kind else {
            panic!("editable");
        };
        let layout = grid4d_geom::uv::layout(mesh.mesh(), mesh.topology());
        let hits = (0..mesh.mesh().face_count())
            .filter(|&f| layout.island_of[f] == layout.island_of[0])
            .map(|f| u32::try_from(f).unwrap())
            .collect();
        shell.editor.tool = grid4d_ui::Tool::Move;
        shell.editor.commands.push(grid4d_ui::EditorCommand::SelectComponents {
            node: sphere,
            component: grid4d_geom::Component::Polygon,
            hits,
            mode: grid4d_ui::SelectMode::Replace,
        });
    }
    h.run_steps(3);
    wait_for_textures(&mut h);
    save(&mut h, &dir, "uv-editor");
    println!("pictures in {}", dir.display());
}

/// A scene that shows what Grid4D does at a glance: clones moved by an
/// effector, extruded text, a smoothed cage, a bent column, a light with
/// shadows on a floor.
fn showcase() -> Document {
    use glam::Vec3;
    use grid4d_geom::cloner::{Cloner, GridArray, Layout};
    use grid4d_scene::{LightShadow, Node, NodeData, ObjectKind, ObjectKindTag};

    let mut doc = Document::new("Showcase");
    let place = |kind: ObjectKind, name: &str, at: Vec3, color: [f32; 3]| {
        let mut data = NodeData::new(name, kind);
        data.transform.position = at;
        data.display_color = color;
        Node::from_data(data)
    };
    let floor = ObjectKind::Plane {
        width: 40000.0,
        depth: 40000.0,
        width_segments: 1,
        depth_segments: 1,
    };
    doc.scene.insert(place(floor, "Floor", Vec3::ZERO, [0.42, 0.42, 0.45]));

    // Clones, lifted and scaled at random.
    let random = doc.scene.insert(place(
        ObjectKindTag::RandomEffector.default_kind(),
        "Random",
        Vec3::new(-60.0, 0.0, 260.0),
        [0.6, 0.6, 0.6],
    ));
    let cloner = ObjectKind::Cloner {
        cloner: Cloner {
            layout: Layout::Grid(GridArray {
                count: [5, 1, 5],
                size: Vec3::new(95.0, 0.0, 95.0),
                ..GridArray::default()
            }),
            ..Cloner::default()
        },
        object: None,
        effectors: vec![random],
    };
    let cloner = doc
        .scene
        .insert(place(cloner, "Cloner", Vec3::new(-60.0, 45.0, 260.0), [0.2, 0.45, 0.9]));
    let sphere = ObjectKind::Sphere {
        radius: 38.0,
        segments: 24,
    };
    doc.scene
        .insert_child(cloner, place(sphere, "Sphere", Vec3::ZERO, [0.2, 0.45, 0.9]))
        .unwrap();

    // Extruded text.
    let mut extrude = ObjectKindTag::Extrude.default_kind();
    if let ObjectKind::Extrude { extrusion, .. } = &mut extrude {
        extrusion.offset = 60.0;
    }
    let extrude = doc.scene.insert(place(
        extrude,
        "Extrude",
        Vec3::new(-380.0, 0.0, -320.0),
        [0.95, 0.55, 0.15],
    ));
    let text = ObjectKind::Text(grid4d_geom::spline::Text {
        height: 200.0,
        ..grid4d_geom::spline::Text::new("Grid4D")
    });
    doc.scene
        .insert_child(extrude, place(text, "Text", Vec3::ZERO, [0.95, 0.55, 0.15]))
        .unwrap();

    // A smoothed cage.
    let sds = doc.scene.insert(place(
        ObjectKindTag::SubdivisionSurface.default_kind(),
        "Subdivision Surface",
        Vec3::new(420.0, 95.0, 120.0),
        [0.3, 0.75, 0.45],
    ));
    let cage = ObjectKind::Cube {
        size: Vec3::splat(190.0),
        segments: [1, 1, 1],
    };
    doc.scene
        .insert_child(sds, place(cage, "Cube", Vec3::ZERO, [0.3, 0.75, 0.45]))
        .unwrap();

    // A bent column.
    let column = ObjectKind::Cylinder {
        radius: 35.0,
        height: 360.0,
        rotation_segments: 32,
        height_segments: 24,
    };
    let column = doc.scene.insert(place(
        column,
        "Column",
        Vec3::new(-560.0, 180.0, 40.0),
        [0.85, 0.3, 0.35],
    ));
    let mut bend = ObjectKindTag::Bend.default_kind();
    if let ObjectKind::Bend(deformer) = &mut bend {
        deformer.size = Vec3::new(70.0, 360.0, 70.0);
        deformer.strength = 1.1;
    }
    doc.scene
        .insert_child(column, place(bend, "Bend", Vec3::ZERO, [0.6, 0.6, 0.6]))
        .unwrap();

    // A light with soft shadows.
    let mut light = ObjectKindTag::Light.default_kind();
    if let ObjectKind::Light { shadow, intensity, .. } = &mut light {
        *shadow = LightShadow::ShadowMaps;
        *intensity = 1.1;
    }
    doc.scene
        .insert(place(light, "Light", Vec3::new(-700.0, 1100.0, 900.0), [1.0, 1.0, 1.0]));
    doc
}

/// The pictures of the README: the workspace with the showcase scene (shadows
/// and ambient occlusion on), and the same scene path-traced.
///
/// `GRID4D_WALKTHROUGH=<folder> cargo test --release -p grid4d-ui --test walkthrough -- --ignored readme`
#[test]
#[ignore = "renders the README's pictures; needs a graphics adapter"]
fn readme_pictures() {
    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness_with(showcase(), Language::English, ColorTheme::Dark);
    {
        let shell = h.state_mut();
        // Framed on the objects, so the floor fills the background.
        let objects: Vec<NodeId> = ["Cloner", "Extrude", "Subdivision Surface", "Column"]
            .into_iter()
            .map(|name| named(shell, name))
            .collect();
        shell.editor.selection.set_all(objects);
        shell
            .panels
            .viewport
            .frame_selection(&shell.doc.scene, &shell.editor.selection);
        let extrude = named(shell, "Extrude");
        shell.editor.selection.set_single(extrude);
    }
    // Options ▸ Shadows and SSAO.
    for effect in ["Shadows", "SSAO"] {
        let options = buttons_in_row(&h, 66.0, 90.0, 40.0, SIZE[0] * 0.65)[3];
        click(&mut h, options);
        let at = h.get_by_label(effect).rect().center();
        click(&mut h, at);
        close_popups(&mut h);
    }
    h.run_steps(6);
    save(&mut h, &dir, "readme-workspace");

    // The same view, path-traced.
    let shell = h.state();
    let mut evaluated = grid4d_eval::EvaluatedScene::for_render();
    evaluated.update(&shell.doc.scene);
    let scene = grid4d_raytrace::RenderScene::new(&evaluated);
    let view = shell.panels.viewport.camera();
    let camera = grid4d_raytrace::RenderCamera {
        world: view.view().inverse(),
        projection: grid4d_raytrace::CameraProjection::Perspective { fov_y: view.fov_y },
        lens: None,
        end: None,
    };
    let options = grid4d_raytrace::RenderOptions {
        width: 1280,
        height: 720,
        samples: 96,
        ..grid4d_raytrace::RenderOptions::from(&shell.doc.render)
    };
    let image = grid4d_raytrace::render(&scene, &camera, &options);
    grid4d_io::save_png(
        &dir.join("readme-render.png"),
        image.width,
        image.height,
        grid4d_io::Channels::Rgba,
        &image.to_rgba8(),
    )
    .unwrap();
}

#[path = "support/bust.rs"]
mod bust;

/// Capture the Sculpt layout, skin colours and the jaw weights in the same view.
#[test]
#[ignore = "renders the sculpt and paint walkthrough on a graphics adapter"]
fn sculpt_and_paint_pictures() {
    use glam::Vec3;
    use grid4d_geom::sculpt::Brush;
    use grid4d_scene::{MapSource, MeshHandle, Node, ObjectKind, Sculpt, Tag, Tags, VertexColour, VertexMap};
    use grid4d_ui::{Tool, workspace::Layout};
    let dir = std::env::var_os("GRID4D_WALKTHROUGH")
        .map_or_else(|| std::env::temp_dir().join("grid4d-walkthrough"), PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::new("Guardian");
    let mesh = MeshHandle::new(bust::head());
    let mut skin = VertexColour::white(mesh.mesh().point_count());
    skin.name = "Lagoon".into();
    let mut weights = Vec::new();
    for (i, p) in mesh.mesh().points().iter().enumerate() {
        let x = p.x.abs();
        let mask = |a: f32, b: f32, w: f32, h: f32| (-((x - a) / w).powi(2) - ((p.y - b) / h).powi(2)).exp();
        let front = (p.z / 32.).clamp(0., 1.);
        weights.push(front * mask(21., -49., 51., 35.));
        let ocean = Vec3::new(0.012, 0.12, 0.18);
        let turquoise = Vec3::new(0.03, 0.63, 0.56);
        let gold = Vec3::new(1., 0.43, 0.067);
        let colour = ocean
            .lerp(turquoise, (p.y / 180. + 0.5).clamp(0., 1.))
            .lerp(Vec3::new(0.72, 0.89, 0.72), front * mask(0., -33., 48., 40.))
            .lerp(ocean, front * mask(36., 26., 29., 17.))
            .lerp(
                gold,
                front * (mask(0., 69., 13., 30.) + mask(56., -3., 25., 10.)).min(1.),
            );
        *skin.values.get_mut(i).unwrap() = [colour.x, colour.y, colour.z, 1.];
    }
    let mut tag = Sculpt::zero(mesh.mesh().point_count());
    for depth in 1..=2 {
        tag = tag.subdivided(grid4d_geom::multires::count_at(mesh.mesh(), mesh.topology(), depth).unwrap());
    }
    let head = Node::new("Guardian", ObjectKind::polygon(mesh));
    let id = doc.scene.insert(head);
    grid4d_io::save(&doc, &dir.join("guardian.g4d")).unwrap();
    doc.scene.get_mut(id).unwrap().data.tags = vec![
        Tag::Sculpt(tag.into()),
        Tag::VertexColour(skin),
        Tag::VertexMap(VertexMap {
            name: "Jaw".into(),
            source: MapSource::Stored(Some(weights.into())),
        }),
    ];
    let mut h = harness_with(doc, Language::English, ColorTheme::Dark);
    let shell = h.state_mut();
    shell.workspace.use_layout(Layout::Sculpt);
    shell.panels.viewport.show_views(Some(3));
    shell.panels.viewport.frame_scene(&shell.doc.scene);
    let editor = &mut shell.editor;
    editor.tool = Tool::Sculpt;
    editor.brushes.show_options = true;
    editor.brushes.mirror = [true, false, false];
    editor.sculpt.brush = Brush::Mask;
    editor.sculpt.radius = 33.;
    editor.sculpt.strength = 1.;
    h.run_steps(4);
    let at = |h: &Harness<'_, Shell>, x, y| h.state().panels.viewport.screen_position(Vec3::new(x, y, 0.)).unwrap();
    let eye = at(&h, 37., 27.);
    click(&mut h, eye);
    assert!(
        h.state().doc.scene.get(id).unwrap().data.tags.sculpt().unwrap().masks[2]
            .iter()
            .any(|&v| v > 0.)
    );
    let editor = &mut h.state_mut().editor;
    editor.sculpt.brush = Brush::Inflate;
    editor.sculpt.strength = 0.35;
    editor.sculpt.radius = 51.;
    let cheek = at(&h, 45., 2.);
    click(&mut h, cheek);
    h.hover_at(cheek);
    save(&mut h, &dir, "sculpt");
    for (weights, name, y) in [(false, "paint-colours", 58.), (true, "paint-weights", -42.)] {
        let editor = &mut h.state_mut().editor;
        editor.tool = Tool::Paint;
        editor.paint_kind = if weights {
            grid4d_ui::PaintKind::Map
        } else {
            grid4d_ui::PaintKind::Colour
        };
        editor.paint.rgba = [0.03, 0.63, 0.56, 1.];
        editor.sculpt.strength = 0.75;
        editor.brushes.show_options = true;
        h.hover_at(at(&h, 20., y));
        h.run_steps(4);
        save(&mut h, &dir, name);
    }
}
