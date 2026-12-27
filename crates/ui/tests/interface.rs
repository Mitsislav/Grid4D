//! The interface driven headless with `egui_kittest`: clicks, drags, typing
//! and modifier keys go through egui exactly as a user's would, on the whole
//! interface (`Shell`) with the demo scene — what posted window messages
//! cannot reach on screen (spec `docs/reference/app-release.md`, 14.5).

#![allow(clippy::unwrap_used, reason = "test code")]

use egui::{Key, Modifiers, PointerButton, Pos2, accesskit::Role};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use glam::Vec3;
use grid4d_scene::{Document, NodeId, ObjectKind, ObjectKindTag};
use grid4d_ui::{
    EditorCommand, EditorState, ViewportPanel, render_card::RenderWith, shell::Shell, workspace::Workspace,
};

/// The interface with the demo scene, the first object active, as Grid4D
/// starts (without a GPU: the viewport takes input but draws no picture).
fn harness() -> Harness<'static, Shell> {
    let doc = Document::with_demo_scene();
    let mut editor = EditorState::default();
    if let Some(&first) = doc.scene.roots().first() {
        editor.selection.set_single(first);
    }
    let shell = Shell::new(doc, editor, ViewportPanel::new(None), Workspace::default());
    let mut harness = Harness::builder()
        .with_size([1600.0, 900.0])
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(|ctx| grid4d_ui::theme::apply(ctx, grid4d_ui::theme::ColorTheme::Dark))
        .build_ui_state(|ui, shell: &mut Shell| shell.ui(ui), shell);
    harness.run_steps(3);
    harness
}

fn id_of(shell: &Shell, name: &str) -> NodeId {
    shell
        .doc
        .scene
        .iter()
        .find(|(_, n)| n.data.name == name)
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no object named {name}"))
}

/// The Object Manager's row of the object `name`.
fn row(harness: &Harness<'_, Shell>, name: &str) -> egui::Rect {
    harness.get_by_role_and_label(ROW, name).rect()
}

/// The role of an Object Manager row.
const ROW: Role = Role::TreeItem;

/// `count` clicks at `pos` with `modifiers` held, a frame apart (two make a
/// double click).
fn click_at(harness: &mut Harness<'_, Shell>, pos: Pos2, modifiers: Modifiers, count: usize) {
    harness.hover_at(pos);
    harness.run_steps(1);
    for _ in 0..count {
        for pressed in [true, false] {
            harness.event_modifiers(
                egui::Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers,
                },
                modifiers,
            );
        }
        harness.run_steps(1);
    }
    harness.run_steps(2);
}

fn selected(harness: &Harness<'_, Shell>) -> Vec<String> {
    let shell = harness.state();
    shell
        .editor
        .selection
        .as_slice()
        .iter()
        .map(|&id| shell.doc.scene.get(id).unwrap().data.name.clone())
        .collect()
}

fn undo(harness: &mut Harness<'_, Shell>) {
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run_steps(2);
}

/// Presses at `from`, moves to `to` in steps, releases there.
fn drag(harness: &mut Harness<'_, Shell>, from: Pos2, to: Pos2, modifiers: Modifiers) {
    let press = |harness: &mut Harness<'_, Shell>, pos: Pos2, pressed: bool| {
        harness.event(egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        });
    };
    harness.hover_at(from);
    harness.run_steps(1);
    press(harness, from, true);
    harness.run_steps(1);
    for k in 1..=8u8 {
        harness.hover_at(from + (to - from) * (f32::from(k) / 8.0));
        harness.run_steps(1);
    }
    press(harness, to, false);
    harness.run_steps(3);
}

#[test]
fn shift_adds_and_ctrl_toggles_in_the_object_manager() {
    let mut harness = harness();
    let cube = row(&harness, "Cube").center();
    click_at(&mut harness, cube, Modifiers::NONE, 1);
    assert_eq!(selected(&harness), ["Cube"]);

    let sphere = row(&harness, "Sphere").center();
    click_at(&mut harness, sphere, Modifiers::SHIFT, 1);
    assert_eq!(selected(&harness), ["Cube", "Sphere"]);

    click_at(&mut harness, cube, Modifiers::COMMAND, 1);
    assert_eq!(selected(&harness), ["Sphere"], "Ctrl toggles the cube off");
}

#[test]
fn dragging_a_row_onto_another_reparents_it_as_one_undo_step() {
    let mut harness = harness();
    let (sphere, group) = (id_of(harness.state(), "Sphere"), id_of(harness.state(), "Group"));
    let world = harness.state().doc.scene.world_matrix(sphere);
    let from = row(&harness, "Sphere").center();
    let onto = row(&harness, "Group").center();
    drag(&mut harness, from, onto, Modifiers::NONE);
    let scene = &harness.state().doc.scene;
    assert_eq!(scene.get(sphere).unwrap().parent(), Some(group));
    assert!(
        scene.world_matrix(sphere).abs_diff_eq(world, 1e-3),
        "it stays where it was"
    );
    undo(&mut harness);
    assert_eq!(harness.state().doc.scene.get(sphere).unwrap().parent(), None);
}

#[test]
fn renaming_in_the_object_manager_and_undo() {
    let mut harness = harness();
    let cube = id_of(harness.state(), "Cube");
    let at = row(&harness, "Cube").center();
    click_at(&mut harness, at, Modifiers::NONE, 2);
    // The name field takes the focus (the search field is a text input too).
    let field = harness
        .get_all_by_role(Role::TextInput)
        .find(egui_kittest::Node::is_focused)
        .unwrap();
    field.type_text(" A");
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert_eq!(harness.state().doc.scene.get(cube).unwrap().data.name, "Cube A");
    assert_eq!(harness.state().editor.history.undo_label(), Some("Rename"));
    undo(&mut harness);
    assert_eq!(harness.state().doc.scene.get(cube).unwrap().data.name, "Cube");
}

#[test]
fn a_typed_value_is_one_undo_step() {
    let mut harness = harness();
    let cube = id_of(harness.state(), "Cube");
    let before = harness.state().doc.scene.get(cube).unwrap().data.transform;
    let field = harness.get_by_role_and_label(Role::SpinButton, "P . X");
    field.click();
    harness.run_steps(2);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.get_by_role(Role::TextInput).type_text("250");
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    let after = harness.state().doc.scene.get(cube).unwrap().data.transform;
    assert!((after.position.x - 250.0).abs() < 1e-3, "{after:?}");
    undo(&mut harness);
    assert_eq!(harness.state().doc.scene.get(cube).unwrap().data.transform, before);
}

#[test]
fn dragging_the_gizmo_moves_the_object_in_one_undo_step() {
    let mut harness = harness();
    let cube = id_of(harness.state(), "Cube");
    let shell = harness.state();
    let centre = shell.doc.scene.world_matrix(cube).w_axis.truncate();
    let viewport = &shell.panels.viewport;
    let (Some(origin), Some(along)) = (
        viewport.screen_position(centre),
        viewport.screen_position(centre + Vec3::X * 10.0),
    ) else {
        panic!("the cube is in view");
    };
    // The X handle reaches about 90 points from the object; grab it there.
    let direction = (along - origin).normalized();
    let grab = origin + direction * 70.0;
    let before = shell.doc.scene.get(cube).unwrap().data.transform.position;
    drag(&mut harness, grab, grab + direction * 120.0, Modifiers::NONE);
    let after = harness.state().doc.scene.get(cube).unwrap().data.transform.position;
    assert!(after.x > before.x + 10.0, "moved along X: {before} → {after}");
    assert!((after.y - before.y).abs() < 1e-3 && (after.z - before.z).abs() < 1e-3);
    undo(&mut harness);
    assert_eq!(
        harness.state().doc.scene.get(cube).unwrap().data.transform.position,
        before
    );
}

#[test]
fn dragging_a_bend_handle_bends_in_one_undo_step() {
    let mut harness = harness();
    let cube = id_of(harness.state(), "Cube");
    harness.state_mut().editor.selection.set_single(cube);
    harness
        .state_mut()
        .editor
        .commands
        .push(EditorCommand::CreateChild(ObjectKindTag::Bend));
    harness.run_steps(3);
    let shell = harness.state();
    let bend = shell.editor.selection.active().unwrap();
    let ObjectKind::Bend(deformer) = &shell.doc.scene.get(bend).unwrap().data.kind else {
        panic!("a Bend was made");
    };
    let handle = shell.doc.scene.world_matrix(bend).transform_point3(deformer.handle());
    let Some(grab) = shell.panels.viewport.screen_position(handle) else {
        panic!("the handle is in view");
    };
    let strength = |harness: &Harness<'_, Shell>| match &harness.state().doc.scene.get(bend).unwrap().data.kind {
        ObjectKind::Bend(bend) => bend.strength,
        _ => unreachable!(),
    };
    let before = strength(&harness);
    drag(&mut harness, grab, grab + egui::vec2(80.0, 0.0), Modifiers::NONE);
    assert!(
        (strength(&harness) - before).abs() > 0.01,
        "bent: {}",
        strength(&harness)
    );
    undo(&mut harness);
    assert_eq!(strength(&harness), before);
}

#[test]
fn a_menu_command_creates_an_object() {
    let mut harness = harness();
    let count = harness.state().doc.scene.len();
    let create = harness.get_by_role_and_label(Role::Button, "Create").rect();
    harness.get_by_role_and_label(Role::Button, "Create").click();
    harness.run_steps(2);
    // Create ▸ Object (the Object Manager has an "Object" menu too).
    let object = harness
        .get_all_by_label("Object")
        .map(|node| node.rect())
        .filter(|rect| rect.top() >= create.bottom() && (rect.left() - create.left()).abs() < 40.0)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    harness.hover_at(object.center());
    harness.run_steps(2);
    harness.get_by_label("Torus").click();
    harness.run_steps(3);
    let shell = harness.state();
    assert_eq!(shell.doc.scene.len(), count + 1);
    let active = shell.editor.selection.active().unwrap();
    assert_eq!(
        shell.doc.scene.get(active).unwrap().data.kind.tag(),
        ObjectKindTag::Torus
    );
    assert_eq!(shell.editor.history.undo_label(), Some("Create Object"));
}

#[test]
fn an_example_opens_from_the_file_menu_and_takes_a_render_preset() {
    let mut harness = harness();
    // The menu bar's File (another manager has a menu of that name too).
    let file = harness
        .get_all_by_role_and_label(Role::Button, "File")
        .map(|node| node.rect())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    click_at(&mut harness, file.center(), Modifiers::NONE, 1);
    harness.run_steps(2);
    let menu = harness.get_by_label_contains("New from Example").rect();
    harness.hover_at(menu.center());
    harness.run_steps(2);
    harness.get_by_label("Looping Grid").click();
    harness.run_steps(3);
    let shell = harness.state();
    assert_eq!(shell.doc.name, "Looping Grid");
    assert!(shell.editor.view_camera.is_some(), "seen through its camera");
    assert!(!shell.editor.history.can_undo(), "a new document");
    let size = |shell: &Shell| [shell.doc.render.width, shell.doc.render.height];
    assert_eq!(size(shell), [720, 720]);

    // Render Settings ▸ Presets.
    harness.state_mut().editor.show_render_settings = true;
    harness.run_steps(3);
    harness.get_by_label_contains("Presets").click();
    harness.run_steps(2);
    let preset = grid4d_scene::RenderPreset::Vertical;
    harness.get_by_label(preset.label()).click();
    harness.run_steps(3);
    assert_eq!(size(harness.state()), [1080, 1920]);
    undo(&mut harness);
    assert_eq!(size(harness.state()), [720, 720], "one step");
}

/// The middle of polygon `face`'s UVs on the active object `id`, on screen.
fn uv_polygon_middle(shell: &Shell, id: NodeId, face: usize) -> Pos2 {
    let ObjectKind::Polygon { mesh, .. } = &shell.doc.scene.get(id).unwrap().data.kind else {
        panic!("a polygon object");
    };
    let uvs = mesh.mesh().uvs().unwrap();
    let range = mesh.mesh().corner_range(face);
    let n = range.len() as f32;
    let middle = range.map(|c| uvs[c]).fold(glam::Vec2::ZERO, |a, b| a + b) / n;
    shell.panels.uv_editor.screen_position(middle).expect("drawn")
}

fn selected_polygons(shell: &Shell, id: NodeId) -> Vec<usize> {
    let ObjectKind::Polygon { components, .. } = &shell.doc.scene.get(id).unwrap().data.kind else {
        panic!("a polygon object");
    };
    components.selected().polygons.iter().collect()
}

#[test]
fn the_uv_editor_selects_with_the_viewport_and_moves_uvs_in_one_undo_step() {
    let mut harness = harness();
    let sphere = id_of(harness.state(), "Sphere");
    {
        let shell = harness.state_mut();
        shell.editor.selection.set_single(sphere);
        shell.editor.commands.push(EditorCommand::MakeEditable);
        shell.editor.mode = grid4d_ui::EditMode::Polygons;
        shell.editor.panes.show = Some(grid4d_ui::workspace::Pane::UvEditor);
    }
    harness.run_steps(4);

    // A click on a polygon selects it: the object's own selection.
    let face = 40;
    let at = uv_polygon_middle(harness.state(), sphere, face);
    click_at(&mut harness, at, Modifiers::NONE, 1);
    assert_eq!(selected_polygons(harness.state(), sphere), [face]);

    // A double-click selects its whole island (after a pause: the click
    // above must not count as the first of it).
    harness.run_steps(40);
    click_at(&mut harness, at, Modifiers::NONE, 2);
    let island = selected_polygons(harness.state(), sphere);
    assert!(island.len() > 100, "the sphere's one island: {}", island.len());

    // Back to one polygon, then the Move tool's U handle moves its UVs right.
    harness.run_steps(40);
    click_at(&mut harness, at, Modifiers::NONE, 1);
    harness.state_mut().editor.tool = grid4d_ui::Tool::Move;
    harness.run_steps(2);
    let uvs = |harness: &Harness<'_, Shell>| {
        let ObjectKind::Polygon { mesh, .. } = &harness.state().doc.scene.get(sphere).unwrap().data.kind else {
            panic!();
        };
        mesh.mesh().uvs().unwrap().to_vec()
    };
    let before = uvs(&harness);
    let pivot = uv_polygon_middle(harness.state(), sphere, face);
    let grab = pivot + egui::vec2(35.0, 0.0);
    drag(&mut harness, grab, grab + egui::vec2(60.0, 0.0), Modifiers::NONE);
    let after = uvs(&harness);
    let range = {
        let ObjectKind::Polygon { mesh, .. } = &harness.state().doc.scene.get(sphere).unwrap().data.kind else {
            panic!();
        };
        mesh.mesh().corner_range(face)
    };
    for c in range {
        assert!(
            after[c].x > before[c].x + 0.01,
            "moved along U: {} → {}",
            before[c],
            after[c]
        );
        assert!((after[c].y - before[c].y).abs() < 1e-5, "not along V");
    }
    assert_eq!(harness.state().editor.history.undo_label(), Some("Move UVs"));
    undo(&mut harness);
    assert_eq!(uvs(&harness), before);
}

#[test]
fn sculpt_tag_opens_the_bake_dialog_and_cancel_keeps_the_scene() {
    use grid4d_scene::{MeshHandle, Node, Sculpt, Tag};
    let mut h = harness();
    let mut node = Node::new(
        "Patch",
        ObjectKind::polygon(MeshHandle::new(grid4d_geom::primitives::plane(4., 4., 1, 1))),
    );
    node.data.tags.push(Tag::Sculpt(Sculpt::zero(4).subdivided(9).into()));
    let tag = {
        let shell = h.state_mut();
        let id = shell.doc.scene.insert(node);
        shell.editor.selection.set_single(id);
        grid4d_ui::TagRef::at(id, &shell.doc.scene.get(id).unwrap().data.tags, 0)
    };
    h.run_steps(3);
    h.state_mut().editor.tool = grid4d_ui::Tool::Sculpt;
    h.run_steps(3);
    h.state_mut().editor.tag_selection = tag;
    h.run_steps(3);
    let before = grid4d_io::to_bytes(&h.state().doc).unwrap();
    h.get_by_role_and_label(Role::Button, "Bake Sculpt Maps…").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Both").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "PNG 16-bit").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(3);
    assert!(h.query_by_label("Target Level").is_none());
    assert_eq!(grid4d_io::to_bytes(&h.state().doc).unwrap(), before);
}

#[test]
fn paint_tool_opens_from_brushes_without_creating_a_tag() {
    use grid4d_scene::{MeshHandle, Node};
    let mut h = harness();
    let node = Node::new(
        "Patch",
        ObjectKind::polygon(MeshHandle::new(grid4d_geom::primitives::plane(4., 4., 1, 1))),
    );
    let id = h.state_mut().doc.scene.insert(node);
    h.state_mut().editor.selection.set_single(id);
    h.state_mut().editor.panes.layout = Some(grid4d_ui::workspace::Layout::Sculpt);
    h.run_steps(5);
    h.get_by_role_and_label(Role::Button, "Paint").click();
    h.run_steps(4);
    assert_eq!(h.state().editor.tool, grid4d_ui::Tool::Paint);
    assert!(h.query_by_label("Alpha").is_some());
    assert!(h.state().doc.scene.get(id).unwrap().data.tags.is_empty());
}

#[test]
fn sculpt_layout_changes_brush_and_recalls_a_preset_without_editing_the_document() {
    use grid4d_geom::sculpt::Brush;
    use grid4d_ui::workspace::{Layout, Pane};
    let mut h = harness();
    let before = grid4d_io::to_bytes(&h.state().doc).unwrap();
    h.state_mut().editor.panes.layout = Some(Layout::Sculpt);
    h.run_steps(5);
    assert!(h.state().editor.panes.is_shown(Pane::Brushes));
    assert_eq!(h.state().editor.tool, grid4d_ui::Tool::Sculpt);
    h.get_by_role_and_label(Role::Button, "Mask").click();
    h.run_steps(3);
    assert_eq!(h.state().editor.sculpt.brush, Brush::Mask);
    h.get_by_role_and_label(Role::Button, "Clay").click();
    h.run_steps(3);
    assert_eq!(h.state().editor.sculpt.brush, Brush::Clay);
    h.state_mut().editor.brushes.name = "My Clay".into();
    h.state_mut().editor.sculpt.strength = 0.37;
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Save Preset").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Pinch").click();
    h.run_steps(2);
    assert_eq!(h.state().editor.sculpt.brush, Brush::Pinch);
    h.get_by_role_and_label(Role::Button, "My Clay").click();
    h.run_steps(3);
    assert_eq!(h.state().editor.sculpt.brush, Brush::Clay);
    assert_eq!(h.state().editor.sculpt.strength, 0.37);
    assert_eq!(h.state().editor.preferences.brush_presets.len(), 1);
    assert_eq!(grid4d_io::to_bytes(&h.state().doc).unwrap(), before);
}

#[test]
fn an_along_path_tag_is_set_in_the_attribute_manager() {
    use grid4d_scene::{Key as Keyframe, Param, Tag, TagKind};
    let mut h = harness();
    let cube = id_of(h.state(), "Cube");
    let path = h
        .state_mut()
        .doc
        .scene
        .insert(grid4d_scene::Node::new("Path", ObjectKindTag::Circle.default_kind()));
    h.state_mut()
        .editor
        .commands
        .push(EditorCommand::AddTag(TagKind::AlongPath.default_tag()));
    h.run_steps(3);
    let tag = |h: &Harness<'_, Shell>, frame| {
        let shell = h.state();
        shell.doc.scene.get(cube).unwrap().data.along_path_at(frame).unwrap()
    };
    assert_eq!(tag(&h, 0.0).spline, None);

    // Position, typed in percent: one step.
    let steps = h.state().editor.history.undo_len();
    let field = h.get_by_role_and_label(Role::SpinButton, "Position");
    field.click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_role(Role::TextInput).type_text("25");
    h.run_steps(1);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!((tag(&h, 0.0).position - 0.25).abs() < 1e-6);
    assert_eq!(h.state().editor.history.undo_len(), steps + 1);
    undo(&mut h);
    assert_eq!(tag(&h, 0.0).position, 0.0);

    // With keys the page shows the current frame's place.
    let shell = h.state_mut();
    let data = &mut shell.doc.scene.get_mut(cube).unwrap().data;
    for t in &mut data.tags {
        if let Tag::AlongPath(along) = t {
            along.spline = Some(path);
        }
    }
    data.insert_key(Param::PathPosition, Keyframe::new(0.0, 0.0));
    data.insert_key(Param::PathPosition, Keyframe::new(20.0, 1.0));
    shell.doc.time.set_frame(20);
    h.run_steps(3);
    let shown = h.get_by_role_and_label(Role::SpinButton, "Position").value();
    assert!(shown.as_deref().is_some_and(|v| v.contains("100")), "{shown:?}");
}

/// Chooses `object` in the drop-down list named `list`.
fn choose_object(h: &mut Harness<'_, Shell>, list: &str, object: &str) {
    let combo = h.get_by_role_and_label(Role::ComboBox, list).rect();
    click_at(h, combo.center(), Modifiers::NONE, 1);
    let choice = h.get_by_role_and_label(Role::Button, object).rect();
    click_at(h, choice.center(), Modifiers::NONE, 1);
    h.run_steps(3);
}

#[test]
fn a_constraint_is_set_up_in_the_attribute_manager_without_anything_moving() {
    use grid4d_scene::{Constraint, Node, Tag, TagKind};
    let mut h = harness();
    let cube = id_of(h.state(), "Cube");
    let mut hand = Node::new("Hand", ObjectKindTag::Null.default_kind()).with_position(Vec3::new(120.0, 40.0, -30.0));
    hand.data.transform.rotation.x = 0.7;
    let hand = h.state_mut().doc.scene.insert(hand);
    h.state_mut()
        .editor
        .commands
        .push(EditorCommand::AddTag(TagKind::Constraint.default_tag()));
    h.run_steps(3);
    let shown = |h: &Harness<'_, Shell>| {
        let shell = h.state();
        let frame = f64::from(shell.doc.time.frame());
        grid4d_eval::Poses::at(&shell.doc.scene, frame).world(&shell.doc.scene, cube)
    };
    let tag = |h: &Harness<'_, Shell>| -> Constraint {
        let tags = &h.state().doc.scene.get(cube).unwrap().data.tags;
        let constraint = tags.iter().find_map(|t| match t {
            Tag::Constraint(c) => Some(c.clone()),
            _ => None,
        });
        constraint.unwrap()
    };
    let before = shown(&h);
    let steps = h.state().editor.history.undo_len();
    choose_object(&mut h, "Target 1", "Hand");
    assert_eq!(tag(&h).targets[0].object, Some(hand));
    assert!(shown(&h).abs_diff_eq(before, 1e-3), "choosing a target moves nothing");
    assert_eq!(h.state().editor.history.undo_len(), steps + 1);

    // The hand moves and takes it along like a child.
    let carry = |h: &mut Harness<'_, Shell>, by: Vec3| {
        h.state_mut().doc.scene.get_mut(hand).unwrap().data.transform.position += by;
        h.run_steps(2);
    };
    carry(&mut h, Vec3::Y * 30.0);
    let place = |h: &Harness<'_, Shell>| shown(h).w_axis.truncate();
    let lifted = before.w_axis.truncate() + Vec3::Y * 30.0;
    assert!(place(&h).abs_diff_eq(lifted, 1e-3));

    // Right onto it, away again, and kept there.
    h.get_by_role_and_label(Role::Button, "Snap to Target").click();
    h.run_steps(3);
    let on = h.state().doc.scene.get(hand).unwrap().data.transform.position;
    assert!(place(&h).abs_diff_eq(on, 1e-3));
    undo(&mut h);
    assert!(place(&h).abs_diff_eq(lifted, 1e-3));

    // A second target: the object stays, and leaves its keys with its row.
    h.get_by_role_and_label(Role::Button, "Add Target").click();
    h.run_steps(3);
    choose_object(&mut h, "Target 2", "Sphere");
    assert_eq!(tag(&h).targets.len(), 2);
    assert!(place(&h).abs_diff_eq(lifted, 1e-2), "{}", place(&h));
    h.state_mut().doc.scene.get_mut(cube).unwrap().data.insert_key(
        grid4d_scene::Param::ConstraintWeight(0, 1),
        grid4d_scene::Key::new(0.0, 0.5),
    );
    h.run_steps(2);
    let scene = &h.state().doc.scene;
    let param = grid4d_scene::Param::ConstraintWeight(0, 1);
    let named = grid4d_ui::keys::track_name(scene, &scene.get(cube).unwrap().data, param);
    assert_eq!(named, "Weight of Sphere");
    let removes: Vec<_> = h
        .query_all_by_role_and_label(Role::Button, "Remove Target")
        .map(|n| n.rect())
        .collect();
    assert_eq!(removes.len(), 2);
    click_at(&mut h, removes[1].center(), Modifiers::NONE, 1);
    h.run_steps(3);
    assert_eq!(tag(&h).targets.len(), 1);
    assert!(h.state().doc.scene.get(cube).unwrap().data.tracks.is_empty());

    // Its own place is still there.
    assert!(h.state().doc.scene.world_matrix(cube).abs_diff_eq(before, 1e-4));
}

#[test]
fn an_ik_goal_is_clicked_and_dragged_in_the_view_and_the_tag_says_what_is_missing() {
    use grid4d_scene::{Node, Tag, TagKind};
    let mut h = harness();
    // A leg on its own, away from the demo's objects.
    let ids: Vec<_> = h.state().doc.scene.roots().to_vec();
    for id in ids {
        h.state_mut().doc.scene.remove(id);
    }
    h.state_mut().editor.selection.clear();
    let mut above = None;
    let mut joints = Vec::new();
    for at in [Vec3::Y * 90.0, Vec3::new(0.0, -42.0, 6.0), Vec3::new(0.0, -40.0, -6.0)] {
        let node = Node::new("Joint", ObjectKindTag::Joint.default_kind()).with_position(at);
        let scene = &mut h.state_mut().doc.scene;
        above = Some(match above {
            Some(above) => scene.insert_child(above, node).unwrap(),
            None => scene.insert(node),
        });
        joints.extend(above);
    }
    h.state_mut().editor.selection.set_single(joints[0]);
    h.state_mut()
        .editor
        .commands
        .push(EditorCommand::AddTag(TagKind::Ik.default_tag()));
    h.run_steps(3);
    h.get_by_label_contains("Choose the last joint of the chain as End");
    undo(&mut h);
    h.state_mut().editor.commands.push(EditorCommand::AddIk);
    h.run_steps(3);
    let goal = h.state().editor.selection.active().unwrap();
    let place = |h: &Harness<'_, Shell>, id| {
        let scene = &h.state().doc.scene;
        grid4d_eval::Poses::at(scene, 0.0).world(scene, id).w_axis.truncate()
    };
    assert!(place(&h, goal).abs_diff_eq(Vec3::Y * 8.0, 1e-3));

    // A click on the handle selects the goal, not the joint it lies on.
    h.state_mut().editor.selection.set_single(joints[0]);
    h.run_steps(2);
    let at = h.state().panels.viewport.screen_position(place(&h, goal)).unwrap();
    click_at(&mut h, at, Modifiers::NONE, 1);
    h.run_steps(2);
    assert_eq!(h.state().editor.selection.active(), Some(goal));

    // The goal moves, the foot with it; the joints' own rotations stay.
    let own = h.state().doc.scene.get(joints[1]).unwrap().data.transform;
    h.state_mut().doc.scene.get_mut(goal).unwrap().data.transform.position = Vec3::new(10.0, 25.0, 12.0);
    h.run_steps(2);
    assert!(place(&h, joints[2]).abs_diff_eq(Vec3::new(10.0, 25.0, 12.0), 1e-2));
    assert_eq!(h.state().doc.scene.get(joints[1]).unwrap().data.transform, own);
    let tags = &h.state().doc.scene.get(joints[0]).unwrap().data.tags;
    assert!(matches!(tags[..], [Tag::Ik(_)]));
}

#[test]
fn the_sound_is_set_on_the_project_page_and_turned_off_beside_the_loop_button() {
    use grid4d_scene::{Sound, TextureSource};
    let mut h = harness();
    h.state_mut().editor.selection.clear();
    h.run_steps(2);
    assert!(h.state().doc.sound.is_none());
    h.get_by_role_and_label(Role::Button, "Add Sound…");

    // A file that is not there is said, and everything stays editable.
    let missing = std::path::PathBuf::from("no such folder/beat.wav");
    h.state_mut()
        .editor
        .commands
        .push(EditorCommand::SetSoundFile(missing.clone()));
    h.run_steps(2);
    let sound = Sound::new(TextureSource::Linked(missing));
    assert_eq!(h.state().doc.sound.as_ref(), Some(&sound));
    let started = std::time::Instant::now();
    while h.query_by_label("The file is missing").is_none() {
        assert!(started.elapsed().as_secs() < 20);
        std::thread::sleep(std::time::Duration::from_millis(2));
        h.run_steps(1);
    }

    // Typing the volume is one step.
    let steps = h.state().editor.history.undo_len();
    // The page is longer than the pane here.
    h.get_by_role_and_label(Role::SpinButton, "Sound Volume").scroll_to_me();
    h.run_steps(20);
    h.get_by_role_and_label(Role::SpinButton, "Sound Volume").click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_role_and_label(Role::SpinButton, "Sound Volume")
        .type_text("40");
    h.run_steps(1);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().doc.sound.as_ref().unwrap().volume, 40);
    assert_eq!(h.state().editor.history.undo_len(), steps + 1);
    undo(&mut h);
    assert_eq!(h.state().doc.sound.as_ref(), Some(&sound));

    // The speaker is the session's: the document stays as it is.
    let revision = h.state().editor.history.state_id();
    h.get_by_label("Play Sound: the document's sound with the animation")
        .click();
    h.run_steps(3);
    assert!(!h.state().editor.sound.on);
    assert_eq!(h.state().editor.history.state_id(), revision);

    h.get_by_role_and_label(Role::Button, "Remove").scroll_to_me();
    h.run_steps(20);
    h.get_by_role_and_label(Role::Button, "Remove").click();
    h.run_steps(3);
    assert!(h.state().doc.sound.is_none());
}

#[test]
fn render_with_is_chosen_in_the_preferences_and_the_viewer_names_what_rendered() {
    let mut harness = harness();
    harness.state_mut().editor.show_preferences = true;
    harness.run_steps(3);
    // Nothing rendered yet: no card was looked for.
    harness.get_by_label("The graphics card is tried by the first render.");
    let choose = |harness: &mut Harness<'_, Shell>, from: RenderWith, to: RenderWith| {
        let combo = harness.get_by_role_and_label(Role::ComboBox, "Render With").rect();
        assert_eq!(harness.state().editor.preferences.render_with, from);
        click_at(harness, combo.center(), Modifiers::NONE, 1);
        let choice = harness.get_by_role_and_label(Role::Button, to.label()).rect();
        click_at(harness, choice.center(), Modifiers::NONE, 1);
        assert_eq!(harness.state().editor.preferences.render_with, to);
    };
    choose(&mut harness, RenderWith::Automatic, RenderWith::Processor);
    assert!(
        harness
            .query_by_label("The graphics card is tried by the first render.")
            .is_none()
    );
    choose(&mut harness, RenderWith::Processor, RenderWith::GraphicsCard);

    // The tests have no cards: the processor renders, and the viewer says why.
    let render = &mut harness.state_mut().doc.render;
    (render.width, render.height, render.samples) = (24, 14, 2);
    harness
        .state_mut()
        .editor
        .commands
        .push(EditorCommand::RenderToPictureViewer);
    harness.run_steps(2);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while harness.state().editor.renders.is_rendering() {
        assert!(std::time::Instant::now() < until, "the render did not end");
        harness.run_steps(1);
    }
    harness.run_steps(2);
    harness.get_by_label_contains("Processor (no graphics card can be used)");
}

#[test]
fn a_leg_is_drawn_and_mirrored_from_the_character_menu() {
    let mut harness = harness();
    harness.state_mut().editor.selection = grid4d_ui::Selection::default();
    harness.run_steps(2);
    harness.get_by_label("Character").click();
    harness.run_steps(2);
    assert!(
        harness.get_by_label("Mirror Joints…").accesskit_node().is_disabled(),
        "nothing to mirror"
    );
    harness.get_by_label("Joint Tool").click();
    harness.run_steps(3);
    assert_eq!(harness.state().editor.tool, grid4d_ui::Tool::Joint);
    // Its options show in the Attribute Manager.
    harness.get_by_label("Place in the Middle");

    // Two joints on the floor, away from the demo's objects.
    let steps = harness.state().editor.history.undo_len();
    for x in [250.0, 340.0] {
        let at = harness
            .state()
            .panels
            .viewport
            .screen_position(Vec3::new(x, 0.0, 150.0));
        click_at(&mut harness, at.unwrap(), Modifiers::COMMAND, 1);
    }
    let shell = harness.state();
    assert_eq!(shell.editor.history.undo_len(), steps + 2);
    let (first, second) = (id_of(shell, "Joint"), id_of(shell, "Joint.1"));
    assert_eq!(shell.doc.scene.get(second).unwrap().parent(), Some(first));
    let place = shell.doc.scene.world_matrix(first).w_axis.truncate();
    assert!(place.abs_diff_eq(Vec3::new(250.0, 0.0, 150.0), 1.0), "{place}");

    // The other side, across the world's X.
    let joint = row(&harness, "Joint").center();
    click_at(&mut harness, joint, Modifiers::NONE, 1);
    harness.get_by_label("Character").click();
    harness.run_steps(2);
    harness.get_by_label("Mirror Joints…").click();
    harness.run_steps(2);
    harness.get_by_role_and_label(Role::Button, "World").click();
    harness.run_steps(2);
    harness.get_by_role_and_label(Role::Button, "OK").click();
    harness.run_steps(3);
    let shell = harness.state();
    assert!(!shell.editor.show_mirror_joints);
    assert_eq!(shell.editor.history.undo_label(), Some("Mirror Joints"));
    assert_eq!(selected(&harness), ["Joint.2"]);
    let copy = shell.doc.scene.world_matrix(id_of(shell, "Joint.2")).w_axis.truncate();
    assert!(copy.abs_diff_eq(Vec3::new(-place.x, place.y, place.z), 1e-2), "{copy}");
    undo(&mut harness);
    assert_eq!(selected(&harness), ["Joint"]);
}

#[test]
fn a_mesh_is_bound_from_the_character_menu_and_posed_on_its_tags_page() {
    use grid4d_scene::{Joint, Node, TagKind, Tags};
    let mut harness = harness();
    let shell = harness.state_mut();
    let limb = shell.doc.scene.insert(Node::new(
        "Limb",
        ObjectKind::Cylinder {
            radius: 10.0,
            height: 200.0,
            rotation_segments: 12,
            height_segments: 10,
        },
    ));
    let joint = |y: f32| {
        let mut joint = Node::new("Bone", ObjectKind::Joint(Joint::default()));
        joint.data.transform.position.y = y;
        joint
    };
    let hip = shell.doc.scene.insert(joint(-100.0));
    let knee = shell.doc.scene.insert_child(hip, joint(100.0)).unwrap();
    shell.doc.scene.insert_child(knee, joint(100.0)).unwrap();
    let bind = |harness: &mut Harness<'static, Shell>, objects: &[NodeId]| {
        harness.state_mut().editor.selection.set_all(objects.iter().copied());
        harness.run_steps(2);
        harness.get_by_label("Character").click();
        harness.run_steps(2);
    };
    bind(&mut harness, &[limb]);
    assert!(
        harness.get_by_label("Bind to Joints…").accesskit_node().is_disabled(),
        "no joint is selected"
    );
    harness.key_press(Key::Escape);
    harness.run_steps(2);

    bind(&mut harness, &[limb, hip]);
    harness.get_by_label("Bind to Joints…").click();
    harness.run_steps(2);
    let steps = harness.state().editor.history.undo_len();
    let field = harness.get_by_role_and_label(Role::SpinButton, "Joints per Point");
    assert!(!field.accesskit_node().is_disabled());
    harness.get_by_role_and_label(Role::Button, "Nearest Bone").click();
    harness.run_steps(2);
    let field = harness.get_by_role_and_label(Role::SpinButton, "Joints per Point");
    assert!(field.accesskit_node().is_disabled(), "one joint a point");
    harness.get_by_role_and_label(Role::Button, "OK").click();
    harness.run_steps(3);
    let shell = harness.state();
    assert_eq!(shell.editor.history.undo_len(), steps + 1);
    let data = |shell: &Shell, id| shell.doc.scene.get(id).unwrap().data.clone();
    let before = data(shell, limb);
    let weights = before.tags.weights().unwrap();
    assert_eq!((weights.influences().len(), weights.points_of(2)), (3, 0));
    let skin = shell.doc.scene.children(limb)[0];
    assert!(matches!(data(shell, skin).kind, ObjectKind::Skin(_)));

    // The tag's page: its joints, new weights, the pose it was bound in.
    let shell = harness.state_mut();
    shell.editor.selection.set_single(limb);
    let index = before.tags.tag_index(TagKind::Weights).unwrap();
    shell.editor.tag_selection = grid4d_ui::TagRef::at(limb, &before.tags, index);
    shell.doc.scene.get_mut(knee).unwrap().data.transform.rotation.y = 1.0;
    harness.run_steps(3);
    harness.get_by_label("3 joints");
    harness.get_by_label("0 points");
    harness.get_by_label("Go to Bind Pose").click();
    harness.run_steps(3);
    assert_eq!(data(harness.state(), knee).transform.rotation, Vec3::ZERO);
    harness.get_by_label("Calculate…").click();
    harness.run_steps(2);
    harness.get_by_role_and_label(Role::Button, "Automatic").click();
    harness.run_steps(2);
    harness.get_by_role_and_label(Role::Button, "OK").click();
    harness.run_steps(3);
    let shell = harness.state();
    assert_eq!(shell.editor.history.undo_label(), Some("Calculate Weights"));
    assert_ne!(data(shell, limb).tags, before.tags, "mixed at the knee now");
    undo(&mut harness);
    assert_eq!(data(harness.state(), limb).tags, before.tags);
}

#[test]
fn the_weights_of_joints_are_chosen_locked_filled_and_mirrored() {
    use grid4d_scene::{Joint, MeshHandle, Node, Tags};
    let mut harness = harness();
    let shell = harness.state_mut();
    let mesh = grid4d_geom::primitives::cube(Vec3::new(200.0, 20.0, 20.0), [8, 1, 1]);
    let arms = shell
        .doc
        .scene
        .insert(Node::new("Arms", ObjectKind::polygon(MeshHandle::new(mesh))));
    let joint = |name: &str, x: f32| {
        let mut joint = Node::new(name, ObjectKind::Joint(Joint::default()));
        joint.data.transform.position.x = x;
        joint
    };
    let chest = shell.doc.scene.insert(joint("Chest", 0.0));
    for (name, x) in [("Front Hand", 80.0), ("Back Hand", -80.0)] {
        shell.doc.scene.insert_child(chest, joint(name, x)).unwrap();
    }
    let menu = |harness: &mut Harness<'static, Shell>, item: &str| {
        harness.get_by_label("Character").click();
        harness.run_steps(2);
        let item = harness.get_by_role_and_label(Role::Button, item);
        let enabled = !item.accesskit_node().is_disabled();
        item.click();
        harness.run_steps(3);
        enabled
    };
    harness.state_mut().editor.selection.set_single(arms);
    harness.run_steps(2);
    assert!(!menu(&mut harness, "Paint Weights"), "not bound yet");
    harness.key_press(Key::Escape);
    harness.run_steps(2);
    let shell = harness.state_mut();
    shell.editor.selection.set_all([arms, chest]);
    shell.editor.commands.push(EditorCommand::BindToJoints);
    harness.run_steps(3);
    harness.state_mut().editor.selection.set_single(arms);
    harness.run_steps(2);

    assert!(menu(&mut harness, "Paint Weights"));
    assert_eq!(harness.state().editor.tool, grid4d_ui::Tool::Paint);
    harness.get_by_label_contains("Paint the joint's weights");
    let weights = |harness: &Harness<'static, Shell>| {
        let data = &harness.state().doc.scene.get(arms).unwrap().data;
        data.tags.weights().unwrap().clone()
    };
    // The joints are listed in the tool's options: one is chosen, one locked.
    harness.get_by_role_and_label(Role::Button, "Front Hand").click();
    harness.run_steps(2);
    harness.get_by_role_and_label(Role::CheckBox, "Lock Back Hand").click();
    harness.run_steps(2);
    let locks: Vec<bool> = weights(&harness).influences().iter().map(|i| i.locked).collect();
    assert_eq!(locks, [false, false, true]);
    let before = weights(&harness);
    harness.get_by_role_and_label(Role::Button, "Fill").click();
    harness.run_steps(3);
    let filled = weights(&harness);
    assert!(filled.influences()[2] == before.influences()[2]);
    assert_eq!(filled.points_of(0), 0, "the chest gave all it had");
    undo(&mut harness);
    undo(&mut harness);
    assert!(weights(&harness).influences().iter().all(|i| !i.locked));

    // One side for the other: the dialog says which joints have a partner.
    harness.get_by_role_and_label(Role::Button, "Fill").click();
    harness.run_steps(3);
    assert!(menu(&mut harness, "Mirror Weights…"));
    harness.get_by_label("Joints with a partner on the other side: 2 · on the plane: 1 · without a partner: 0");
    harness.get_by_role_and_label(Role::Button, "OK").click();
    harness.run_steps(3);
    assert_eq!(harness.state().editor.history.undo_label(), Some("Mirror Weights"));
    let mirrored = weights(&harness);
    assert!(mirrored.points_of(2) > 0 && mirrored.points_of(1) == mirrored.points_of(2));

    assert!(menu(&mut harness, "Clear Small Weights…"));
    harness.get_by_role_and_label(Role::SpinButton, "Below");
    harness.get_by_role_and_label(Role::SpinButton, "Joints per Point");
    harness.get_by_role_and_label(Role::Button, "Cancel").click();
    harness.run_steps(2);
    assert!(harness.state().editor.joint_paint.dialog.is_none());
}
