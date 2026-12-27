//! The 3D viewport: header menus, navigation, picking (objects, or components
//! of the active polygon object in a component mode), gizmo and the GPU view.

mod clone_tools;
mod cut_tools;
mod deformer_tools;
mod frame_time;
mod gizmo;
mod gpu_view;
mod join_tools;
mod joint_tool;
mod mesh_tools;
mod overlay;
mod pen_tool;
mod polygon_pen;
mod render_region;
mod sculpt;
mod select_tools;
mod snapping;
mod spline_tools;

use std::collections::HashMap;
use std::time::Instant;

use egui::{Align, Align2, Layout, Margin, PointerButton, Pos2, Rect, Response, Sense, Ui, pos2};
use glam::{Mat4, Vec2 as GVec2, Vec3};
use grid4d_eval::EvaluatedScene;
use grid4d_geom::{Component, selection, soft::SoftSelection};
use grid4d_render::{
    ComponentHit, ComponentStyle, DisplayMode, DisplayStyle, FilterItem, FrameData, OrbitCamera, Projection,
    ScreenView, ShadingMode, SnapCache, SnapHit, ViewEffects, ViewFilter, pick, pick_clone, pick_component, pick_curve,
};
use grid4d_scene::{
    Aabb, Components, Document, NodeData, NodeId, ObjectKind, ObjectKindTag, Scene, Tags, Transform, WalkItem,
};

use self::{
    frame_time::Part, gizmo::GizmoGeometry, gizmo::GizmoState, gizmo::Placed, gpu_view::GpuView, select_tools::Gesture,
};
use crate::i18n::{key, tr, trf};
use crate::{
    EditorCommand, EditorState, PaintKind, SelectMode, Selection, Tool,
    icons::Icon,
    theme::{metrics, palette as p},
    widgets::{IconStyle, icon_button},
};

const ORBIT_SPEED: f32 = 0.0085;
const DOLLY_DRAG_SPEED: f32 = 0.005;
const DOLLY_WHEEL_SPEED: f32 = 0.0015;
const NAV_HINT: &str = key("Alt+Left: orbit · Alt+Middle / Middle: pan · Alt+Right / Wheel: zoom · H: frame scene");

/// What a view looks at: in perspective, or straight along a world axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKind {
    Perspective,
    Top,
    Bottom,
    Front,
    Back,
    Left,
    Right,
}

impl ViewKind {
    pub const ALL: [Self; 7] = [
        Self::Perspective,
        Self::Top,
        Self::Bottom,
        Self::Front,
        Self::Back,
        Self::Left,
        Self::Right,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Perspective => "Perspective",
            Self::Top => "Top",
            Self::Bottom => "Bottom",
            Self::Front => "Front",
            Self::Back => "Back",
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }

    /// `camera` turned to look this way (target and zoom kept). Front looks
    /// along −Z, Right along −X, Top down −Y (with −Z up on screen).
    #[must_use]
    pub fn aim(self, camera: OrbitCamera) -> OrbitCamera {
        use std::f32::consts::{FRAC_PI_2, PI};
        let (yaw, pitch) = match self {
            Self::Perspective => {
                let default = OrbitCamera::default();
                (default.yaw, default.pitch)
            }
            Self::Front => (0.0, 0.0),
            Self::Back => (PI, 0.0),
            Self::Right => (FRAC_PI_2, 0.0),
            Self::Left => (PI + FRAC_PI_2, 0.0),
            Self::Top => (0.0, FRAC_PI_2),
            Self::Bottom => (0.0, -FRAC_PI_2),
        };
        OrbitCamera {
            yaw,
            pitch,
            roll: 0.0,
            projection: match self {
                Self::Perspective => Projection::Perspective,
                Self::Top | Self::Bottom | Self::Front | Self::Back | Self::Left | Self::Right => Projection::Parallel,
            },
            ..camera
        }
    }
}

/// How the panel's views are arranged (the Panel menu).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arrangement {
    /// The active view alone.
    #[default]
    Single,
    /// Views 1 and 2, one above the other.
    TwoStacked,
    /// Views 1 and 2 next to each other.
    TwoSideBySide,
    /// Views 1–4 in a grid.
    Four,
}

impl Arrangement {
    pub const ALL: [Self; 4] = [Self::Single, Self::TwoStacked, Self::TwoSideBySide, Self::Four];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Single => "Single View",
            Self::TwoStacked => "2 Views Stacked",
            Self::TwoSideBySide => "2 Views Side-by-Side",
            Self::Four => "4 Views",
        }
    }
}

/// The Display menu's shading modes, with their shortcuts from Maxon's list.
const SHADING_MENU: [(ShadingMode, &str, &str); 8] = [
    (ShadingMode::Gouraud, key("Gouraud Shading"), "N~A"),
    (ShadingMode::GouraudLines, key("Gouraud Shading (Lines)"), "N~B"),
    (ShadingMode::Quick, key("Quick Shading"), "N~C"),
    (ShadingMode::QuickLines, key("Quick Shading (Lines)"), "N~D"),
    (ShadingMode::Constant, key("Constant Shading"), "N~E"),
    (ShadingMode::ConstantLines, key("Constant Shading (Lines)"), ""),
    (ShadingMode::HiddenLine, key("Hidden Line"), "N~F"),
    (ShadingMode::Lines, key("Lines"), "N~G"),
];

/// A shading mode's name in the Display menu.
pub(crate) fn shading_label(mode: ShadingMode) -> &'static str {
    SHADING_MENU
        .iter()
        .find(|(m, _, _)| *m == mode)
        .map_or("", |(_, label, _)| label)
}

/// The Display menu's styles: what is drawn of each object.
const STYLE_MENU: [(DisplayStyle, &str, &str); 2] = [
    (DisplayStyle::Wireframe, key("Wireframe"), "N~H"),
    (DisplayStyle::Box, "Box", "N~K"),
];

/// The Filter menu: object types, then elements of the view.
const FILTER_OBJECTS: [(FilterItem, &str); 11] = [
    (FilterItem::Polygon, key("Polygon")),
    (FilterItem::Generator, key("Generator")),
    (FilterItem::SubdivisionSurface, key("Subdivision Surface")),
    (FilterItem::Spline, key("Spline")),
    (FilterItem::Deformer, key("Deformer")),
    (FilterItem::Effector, key("Effector")),
    (FilterItem::Field, key("Field")),
    (FilterItem::Joint, key("Joint")),
    (FilterItem::Camera, key("Camera")),
    (FilterItem::Light, key("Light")),
    (FilterItem::Sky, key("Sky")),
];
const FILTER_ELEMENTS: [(FilterItem, &str); 3] = [
    (FilterItem::Grid, key("World Grid")),
    (FilterItem::WorldAxis, key("World Axis")),
    (FilterItem::Hud, key("HUD")),
];

/// One view's own settings (the active view's live in the panel's fields).
#[derive(Clone, Copy, Debug, PartialEq)]
struct ViewState {
    camera: OrbitCamera,
    kind: ViewKind,
    display: DisplayMode,
    /// What the view shows (Filter menu).
    filter: ViewFilter,
    /// Shadows and ambient occlusion (Options menu).
    effects: ViewEffects,
    rect: Rect,
}

/// The views a fresh panel has: View 1 Perspective, 2 Top, 3 Right, 4 Front.
const DEFAULT_VIEWS: [ViewKind; 4] = [ViewKind::Perspective, ViewKind::Top, ViewKind::Right, ViewKind::Front];
/// Space between views, in points.
const VIEW_GAP: f32 = 2.0;

/// Soft selection's weights over the component target's points, computed
/// again only when the mesh, its selection, its placement, the mode or the
/// settings change (hot path: idle frames compare and allocate nothing).
#[derive(Debug, Default)]
struct SoftView {
    key: Option<(NodeId, grid4d_scene::MeshId, Components, Mat4, SoftSelection, Component)>,
    world: Vec<Vec3>,
    weights: Vec<f32>,
    scratch: grid4d_geom::soft::SoftScratch,
    generation: u64,
}

impl SoftView {
    /// Brings the weights up to date; `false` when soft selection shows
    /// nothing (off, or no component target).
    fn refresh(
        &mut self,
        evaluated: &EvaluatedScene,
        target: Option<(NodeId, Component)>,
        soft: SoftSelection,
    ) -> bool {
        let Some((node, component)) = target.filter(|_| soft.enabled) else {
            return false;
        };
        let Some((shown, mesh, components)) = evaluated.polygon(node) else {
            return false;
        };
        let world = shown.world;
        let fresh = self.key.as_ref().is_some_and(|key| {
            key.0 == node
                && key.1 == mesh.id()
                && key.2.same(components)
                && key.3 == world
                && key.4 == soft
                && key.5 == component
        });
        if !fresh {
            self.world.clear();
            self.world
                .extend(mesh.mesh().points().iter().map(|&p| world.transform_point3(p)));
            let selected = selection::points_of(mesh.mesh(), components.selected().get(component), component);
            grid4d_geom::soft::soft_weights(
                &self.world,
                &selected,
                &components.hidden().points,
                Some(mesh.topology()),
                &soft,
                &mut self.scratch,
                &mut self.weights,
            );
            self.key = Some((node, mesh.id(), components.clone(), world, soft, component));
            self.generation += 1;
        }
        true
    }
}

#[derive(Debug)]
pub struct ViewportPanel {
    camera: OrbitCamera,
    /// The active view's projection.
    kind: ViewKind,
    /// The active view's display mode (Display menu).
    display: DisplayMode,
    /// Every view's settings; the active view's entry is stale (its live state is
    /// in the panel's own fields).
    views: [ViewState; 4],
    active: usize,
    arrangement: Arrangement,
    /// A view shown alone (F1–F4, a middle click), whatever the arrangement.
    solo: Option<usize>,
    /// Navigation moved the linked camera this frame.
    camera_moved: bool,
    /// What the document looks like this frame; re-evaluated only when it changed.
    sculpt: Option<sculpt::Session>,
    evaluated: EvaluatedScene,
    /// The simulated objects' places at the current frame.
    simulated: grid4d_eval::Overrides,
    /// Render snapshot, refilled every frame (no per-frame allocation).
    frame: FrameData,
    /// Renderer and offscreen target; `None` without a wgpu render state.
    gpu: Option<GpuView>,
    walk_stack: Vec<WalkItem>,
    gizmo: GizmoState,
    /// What a click would select in a component mode (pre-selection): the
    /// component under the cursor, or the loop/ring of the loop tools.
    hover: Vec<ComponentHit>,
    /// A Live Selection stroke or Rectangle Selection frame in progress.
    gesture: Gesture,
    /// What the view shows (Filter menu).
    filter: ViewFilter,
    /// Shadows and ambient occlusion (Options menu).
    effects: ViewEffects,
    /// The 3D area last frame (the header's pan handle needs its height).
    view_rect: Rect,
    /// Loop/Path Cut: the loop a click would cut.
    loop_preview: Option<cut_tools::LoopPreview>,
    /// Primitives' meshes for snapping.
    snap_cache: SnapCache,
    /// Soft selection's weights for the overlay's ramp.
    soft: SoftView,
    /// The target the current drag is snapped to, shown in the view.
    snap_hit: Option<SnapHit>,
    /// The object the view looked through last frame (`EditorState::view_camera`).
    linked: Option<NodeId>,
    /// The editor camera, kept while the view looks through an object.
    editor_camera: Option<OrbitCamera>,
    /// The view as last taken from (or written to) the linked object: a different
    /// camera at the start of a frame was moved outside `show` (framing).
    synced: Option<OrbitCamera>,
    /// Navigation moving the linked object: its data before, for one undo step.
    camera_edit: Option<(NodeId, NodeData)>,
    /// Screen pixels per point last frame (a view's size in pixels).
    pixels_per_point: f32,
    /// The Render View's picture on the GPU.
    render_view: Option<RenderViewTexture>,
    /// A spline's Bezier handle being dragged (Points mode).
    handle_dragging: Option<spline_tools::HandleDrag>,
    /// A Live Selection stroke over a spline's points.
    point_stroke: Option<spline_tools::PointStroke>,
    /// The Pen's press, pull and preview.
    pen: pen_tool::PenState,
    polygon_pen: polygon_pen::PolygonPenState,
    joint_tool: joint_tool::JointToolState,
    /// A deformer's strength handle being dragged.
    deformer_drag: Option<deformer_tools::DeformerDrag>,
    /// The render region being drawn or reshaped.
    region_drag: Option<render_region::RegionDrag>,
    /// View ▸ Frame Time: how long frames and their parts take.
    times: frame_time::FrameTimes,
    /// The effector whose field values colour its clones (from the editor).
    field_preview: Option<NodeId>,
}

/// The Render View's picture as a texture, with the version it was made from.
struct RenderViewTexture {
    version: u64,
    texture: egui::TextureHandle,
}

impl std::fmt::Debug for RenderViewTexture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderViewTexture")
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

impl ViewportPanel {
    /// Creates the panel. The viewport renders into its own offscreen target
    /// (own MSAA and depth), so nothing about the window's surface matters here.
    /// Without a render state (tests, a non-wgpu backend) it shows a notice.
    pub fn new(render_state: Option<&egui_wgpu::RenderState>) -> Self {
        if render_state.is_none() {
            log::error!("No wgpu render state: the 3D viewport is disabled. Run with the wgpu renderer.");
        }
        let view = |kind: ViewKind| ViewState {
            camera: kind.aim(OrbitCamera::default()),
            kind,
            display: DisplayMode::default(),
            filter: ViewFilter::ALL,
            effects: ViewEffects::default(),
            rect: Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0)),
        };
        Self {
            camera: OrbitCamera::default(),
            kind: ViewKind::Perspective,
            display: DisplayMode::default(),
            views: DEFAULT_VIEWS.map(view),
            active: 0,
            arrangement: Arrangement::Single,
            solo: None,
            camera_moved: false,
            sculpt: None,
            evaluated: EvaluatedScene::new(),
            simulated: grid4d_eval::Overrides::default(),
            frame: FrameData::new(),
            gpu: render_state.map(GpuView::new),
            walk_stack: Vec::with_capacity(64),
            gizmo: GizmoState::default(),
            hover: Vec::new(),
            gesture: Gesture::None,
            filter: ViewFilter::ALL,
            effects: ViewEffects::default(),
            view_rect: Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0)),
            loop_preview: None,
            snap_cache: SnapCache::default(),
            soft: SoftView::default(),
            snap_hit: None,
            linked: None,
            editor_camera: None,
            synced: None,
            camera_edit: None,
            pixels_per_point: 1.0,
            render_view: None,
            handle_dragging: None,
            point_stroke: None,
            pen: pen_tool::PenState::default(),
            polygon_pen: polygon_pen::PolygonPenState::default(),
            joint_tool: joint_tool::JointToolState::default(),
            deformer_drag: None,
            region_drag: None,
            times: frame_time::FrameTimes::default(),
            field_preview: None,
        }
    }

    /// The camera object the active view looks through, if any (only View 1 links).
    #[must_use]
    pub fn view_object(&self) -> Option<NodeId> {
        self.linked.filter(|_| self.active == 0)
    }

    /// What a Render View of the active view depends on, as it is now: the view,
    /// its camera and size, the scene's revision, the render settings, the frame.
    #[must_use]
    pub fn view_key(&self, doc: &Document) -> crate::rendering::ViewKey {
        crate::rendering::ViewKey {
            view: self.active,
            camera: self.camera,
            size: pixel_size(self.view_rect, self.pixels_per_point),
            revision: doc.scene.revision(),
            settings: doc.render.clone(),
            frame: doc.time.frame(),
            object: self.view_object(),
        }
    }

    /// The Render View against the view as it is now: unchanged, it stays;
    /// interactive (Render ▸ Interactive Render View) and still on the
    /// active view, it renders again — through the new camera alone when
    /// only the view's camera moved, else from a scene built anew — keeping
    /// its picture meanwhile; otherwise it goes away.
    fn follow_render_view(&mut self, doc: &Document, editor: &mut EditorState) {
        let Some(view) = editor.renders.view_render() else {
            return;
        };
        let key = self.view_key(doc);
        if view.key == key {
            return;
        }
        let follow = editor.interactive_render_view && view.is_live() && view.key.view == key.view;
        // Only the camera: nothing about the scene the worker built changed
        // (a Camera projection without a camera object looks through it).
        let camera_only = follow
            && key.object.is_none()
            && crate::rendering::ViewKey {
                camera: view.key.camera,
                ..key.clone()
            } == view.key
            && !looks_through_the_view(doc);
        let kept = if camera_only {
            editor.renders.view_camera(&self.camera, key)
        } else if follow {
            let replay = editor.simulation.replay(doc);
            let pictures = editor.textures.pictures(doc.scene.textures());
            editor.renders.view_scene(doc, pictures, &self.camera, key, replay)
        } else {
            false
        };
        if !kept {
            editor.renders.clear_view();
            self.render_view = None;
        }
    }

    #[must_use]
    pub fn camera(&self) -> &OrbitCamera {
        &self.camera
    }

    /// Where the world point `world` appears in the active view as last drawn
    /// (screen points); `None` behind the camera.
    #[must_use]
    pub fn screen_position(&self, world: Vec3) -> Option<Pos2> {
        let rect = self.view_rect;
        project(&self.camera.view_projection(rect.aspect_ratio()), rect, world)
    }

    pub fn reset_view(&mut self) {
        self.camera = OrbitCamera::default();
    }

    /// Forgets the object View 1 looked through: its document is gone.
    pub fn unlink_camera(&mut self) {
        self.linked = None;
        self.synced = None;
        self.editor_camera = None;
        self.camera_edit = None;
    }

    /// Gives every view the preferred shading and grid, axis and HUD
    /// (Preferences ▸ Views); the rest of each view's settings stay.
    pub fn apply_defaults(&mut self, defaults: &crate::preferences::ViewDefaults) {
        let apply = |display: &mut DisplayMode, filter: &mut ViewFilter| {
            display.shading = defaults.shading;
            filter.set(FilterItem::Grid, defaults.grid);
            filter.set(FilterItem::WorldAxis, defaults.world_axis);
            filter.set(FilterItem::Hud, defaults.hud);
        };
        for view in &mut self.views {
            apply(&mut view.display, &mut view.filter);
        }
        apply(&mut self.display, &mut self.filter);
    }

    /// What the active view shows (Filter menu).
    #[must_use]
    pub fn filter(&self) -> ViewFilter {
        self.filter
    }

    pub fn frame_scene(&mut self, scene: &Scene) {
        let shown = self.evaluated_bounds();
        let riding = self.riding(scene);
        let mut bounds = Aabb::EMPTY;
        scene.walk(&mut self.walk_stack, |id, node, world, _| {
            bounds = bounds.union(framing_bounds(&shown, id, node, riding.get(&id).unwrap_or(world)));
            true
        });
        self.frame_bounds(bounds);
    }

    /// Where the objects a path moves are shown.
    fn riding(&self, scene: &Scene) -> HashMap<NodeId, Mat4> {
        self.evaluated
            .nodes()
            .iter()
            .filter(|n| rides(scene, Some(n.id)))
            .map(|n| (n.id, n.world))
            .collect()
    }

    /// Each evaluated node's world bounds: what was built for it this frame (a
    /// text's curve, a generator's result), which the document alone does not
    /// know.
    fn evaluated_bounds(&self) -> HashMap<NodeId, Aabb> {
        self.evaluated
            .nodes()
            .iter()
            .filter_map(|n| Some((n.id, n.bounds?.transformed(&n.world))))
            .collect()
    }

    /// Frames the selected objects including their children.
    pub fn frame_selection(&mut self, scene: &Scene, selection: &Selection) {
        if selection.is_empty() {
            self.frame_scene(scene);
            return;
        }
        let shown = self.evaluated_bounds();
        let riding = self.riding(scene);
        let mut bounds = Aabb::EMPTY;
        let mut selected_depth: Option<u32> = None;
        scene.walk(&mut self.walk_stack, |id, node, world, depth| {
            if selected_depth.is_some_and(|d| depth <= d) {
                selected_depth = None;
            }
            if selected_depth.is_none() && selection.contains(id) {
                selected_depth = Some(depth);
            }
            if selected_depth.is_some() {
                bounds = bounds.union(framing_bounds(&shown, id, node, riding.get(&id).unwrap_or(world)));
            }
            true
        });
        self.frame_bounds(bounds);
    }

    fn frame_bounds(&mut self, bounds: Aabb) {
        if bounds.is_empty() {
            self.reset_view();
        } else {
            self.camera.frame_sphere(bounds.center(), bounds.radius());
        }
    }

    /// The active view's projection.
    #[must_use]
    pub fn view_kind(&self) -> ViewKind {
        self.kind
    }

    /// The view arrangement and the view shown alone, if any.
    #[must_use]
    pub fn layout(&self) -> (Arrangement, Option<usize>) {
        (self.arrangement, self.solo)
    }

    /// The active view's display mode.
    #[must_use]
    pub fn display(&self) -> DisplayMode {
        self.display
    }

    /// Sets the active view's shading mode (N~A … N~G).
    pub fn set_shading(&mut self, shading: ShadingMode) {
        self.display.shading = shading;
    }

    /// Sets the active view's display style (N~H, N~K).
    pub fn set_display_style(&mut self, style: DisplayStyle) {
        self.display.style = style;
    }

    /// Shows view `index` alone (F1–F4) and makes it active; `None`: all four views
    /// (F5).
    pub fn show_views(&mut self, index: Option<usize>) {
        match index {
            Some(i) if i < self.views.len() => {
                self.set_active(i);
                self.solo = Some(i);
            }
            Some(_) => {}
            None => {
                self.arrangement = Arrangement::Four;
                self.solo = None;
            }
        }
    }

    /// The active view's settings as a [`ViewState`].
    fn current(&self) -> ViewState {
        ViewState {
            camera: self.camera,
            kind: self.kind,
            display: self.display,
            filter: self.filter,
            effects: self.effects,
            rect: self.view_rect,
        }
    }

    fn load(&mut self, view: ViewState) {
        self.camera = view.camera;
        self.kind = view.kind;
        self.display = view.display;
        self.filter = view.filter;
        self.effects = view.effects;
        self.view_rect = view.rect;
    }

    /// Exchanges the panel's fields with view `index`'s (a no-op for the active
    /// view): call once to work on that view, and again to put it back.
    fn swap_view(&mut self, index: usize) {
        if index == self.active || index >= self.views.len() {
            return;
        }
        let other = self.views[index];
        self.views[index] = self.current();
        self.load(other);
    }

    /// Makes view `index` the active one (tools, picking and the gizmo work in it).
    fn set_active(&mut self, index: usize) {
        if index == self.active || index >= self.views.len() {
            return;
        }
        self.views[self.active] = self.current();
        let next = self.views[index];
        self.load(next);
        self.active = index;
    }

    /// The views on show and where: up to four (view, cell).
    fn cells(&self, area: Rect) -> [Option<(usize, Rect)>; 4] {
        let half = |a: f32, b: f32| (a + b) * 0.5;
        let (mid_x, mid_y) = (half(area.left(), area.right()), half(area.top(), area.bottom()));
        let g = VIEW_GAP * 0.5;
        let left = Rect::from_min_max(area.min, pos2(mid_x - g, area.bottom()));
        let right = Rect::from_min_max(pos2(mid_x + g, area.top()), area.max);
        let top = Rect::from_min_max(area.min, pos2(area.right(), mid_y - g));
        let bottom = Rect::from_min_max(pos2(area.left(), mid_y + g), area.max);
        if let Some(solo) = self.solo {
            return [Some((solo, area)), None, None, None];
        }
        match self.arrangement {
            Arrangement::Single => [Some((self.active, area)), None, None, None],
            Arrangement::TwoStacked => [Some((0, top)), Some((1, bottom)), None, None],
            Arrangement::TwoSideBySide => [Some((0, left)), Some((1, right)), None, None],
            Arrangement::Four => [
                Some((0, Rect::from_min_max(area.min, pos2(mid_x - g, mid_y - g)))),
                Some((
                    1,
                    Rect::from_min_max(pos2(mid_x + g, area.top()), pos2(area.right(), mid_y - g)),
                )),
                Some((
                    2,
                    Rect::from_min_max(pos2(area.left(), mid_y + g), pos2(mid_x - g, area.bottom())),
                )),
                Some((3, Rect::from_min_max(pos2(mid_x + g, mid_y + g), area.max))),
            ],
        }
    }

    pub fn show(&mut self, ui: &mut Ui, doc: &mut Document, editor: &mut EditorState) {
        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        if area.width() < 2.0 || area.height() < 2.0 {
            return;
        }
        self.times.begin(ui.input(|i| i.unstable_dt));
        let target = if matches!(editor.tool, Tool::Sculpt | Tool::Paint) {
            editor.selection.active()
        } else {
            None
        };
        if target.is_none() {
            self.end_sculpt(doc);
        }
        self.evaluated.set_sculpt_target(target);
        self.evaluated
            .set_paint_target(target.filter(|_| editor.tool == Tool::Paint));
        self.field_preview = editor.field_preview.filter(|&id| doc.scene.contains(id));
        // The simulation at this frame: a little more of it each refresh.
        let frame = doc.time.frame();
        if editor.simulation.advance(doc, frame) {
            ui.ctx().request_repaint();
        }
        editor.simulation.overrides(frame, &mut self.simulated);
        self.evaluated.set_overrides(&self.simulated);
        self.evaluated.set_pictures(editor.grey_pictures.pictures());
        // Time-dependent results (step 18.8): earlier frames, stepped a
        // little more each refresh.
        if editor.time_history.advance(doc, frame, editor.grey_pictures.pictures()) {
            ui.ctx().request_repaint();
        }
        self.evaluated.set_history(editor.time_history.history());
        // While anything is held (a gizmo, a field, a drag), slow generators
        // keep their result; it is rebuilt on release (risk R9).
        self.evaluated.set_deferring(ui.input(|i| i.pointer.any_down()));
        let mut cells = self.cells(area);
        // The active view must be on show.
        if !cells.iter().flatten().any(|&(i, _)| i == self.active)
            && let Some((first, _)) = cells.iter().flatten().next().copied()
        {
            self.set_active(first);
            cells = self.cells(area);
        }
        // A press or a scroll in another view makes it active, and acts there. The
        // press's own position: the pointer may have left by the end of the frame.
        let at = ui.input(|i| {
            let press = i.events.iter().find_map(|event| match event {
                egui::Event::PointerButton { pos, pressed: true, .. } => Some(*pos),
                _ => None,
            });
            let scrolled = i.smooth_scroll_delta != egui::Vec2::ZERO;
            press.or_else(|| i.pointer.latest_pos().filter(|_| scrolled))
        });
        if let Some(pos) = at
            && let Some((i, _)) = cells.iter().flatten().find(|(_, cell)| cell.contains(pos))
        {
            self.set_active(*i);
        }
        // View 1 may look through a scene camera.
        self.swap_view(0);
        self.follow_view_camera(doc, editor);
        self.swap_view(0);
        self.pixels_per_point = ui.ctx().pixels_per_point();
        // A Render View that no longer shows the view as it is follows it
        // (interactive), or goes away.
        self.follow_render_view(doc, editor);

        let several = cells.iter().flatten().count() > 1;
        self.camera_moved = false;
        for (index, cell) in cells.into_iter().flatten() {
            let interactive = index == self.active;
            self.swap_view(index);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cell).id_salt(("grid4d.view", index)));
            self.show_view(&mut child, doc, editor, index, interactive);
            self.swap_view(index);
            if several && interactive {
                ui.painter().rect_stroke(
                    cell.expand(0.5),
                    egui::CornerRadius::ZERO,
                    egui::Stroke::new(1.0, p().accent.gamma_multiply(0.8)),
                    egui::StrokeKind::Outside,
                );
            }
        }
        // A gesture that moved the linked object has ended: one undo step.
        if !self.camera_moved && !ui.input(|i| i.pointer.any_down()) {
            self.finish_camera_edit(editor);
        }
    }

    /// One view: its header, then the 3D area. Only the active view (`interactive`)
    /// takes input; the others are drawn.
    fn show_view(
        &mut self,
        ui: &mut Ui,
        doc: &mut Document,
        editor: &mut EditorState,
        index: usize,
        interactive: bool,
    ) {
        self.header(ui, doc, editor, index);

        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if rect.width() < 1.0 || rect.height() < 1.0 {
            return;
        }
        self.view_rect = rect;
        let painter = ui.painter_at(rect);
        if !interactive {
            self.paint_view(ui, &painter, rect, doc, editor, index, None);
            return;
        }

        // A middle click (no drag) shows the view alone, or the arrangement again.
        if response.clicked_by(PointerButton::Middle) {
            self.solo = match self.solo {
                Some(_) => None,
                None if self.arrangement != Arrangement::Single => Some(index),
                None => None,
            };
        }

        // With Live Selection in a component mode, a middle drag sizes the brush.
        let brush = (editor.tool == Tool::LiveSelection && editor.mode.component().is_some())
            .then_some(&mut editor.selection_settings.radius);
        let navigating = self.navigate(ui, &response, rect, brush);
        // Navigation (or the header's icons) moved a linked camera: move the object.
        let moved_view = index == 0 && self.synced.is_some_and(|s| s != self.camera);
        if moved_view && let Some(id) = self.linked {
            self.write_view_camera(doc, editor, id);
            self.camera_moved = true;
        }
        // Built once per frame (after navigation moved the camera) and shared by
        // interaction and painting; rebuilt only if a drag just moved the object.
        let keying = crate::keys::Keying::of(doc, editor);
        if rides(&doc.scene, editor.selection.active()) {
            self.evaluate(doc); // where the path has it at this frame
        }
        let mut gizmo_geo = GizmoGeometry::new(
            &doc.scene,
            self.offsets_shown(editor).as_ref(),
            self.placed(doc, editor),
            editor,
            &self.camera,
            rect,
            keying.frame,
        );
        self.snap_hit = None;
        // The render region's frame, then a deformer's handle come before
        // the gizmo: they may sit on an arrow.
        let handle_owns_pointer = !navigating
            && (self.render_region_drag(ui, &response, rect, doc, editor)
                || self.deformer_handle_drag(ui, &response, rect, doc, editor));
        let gizmo_owns_pointer = if navigating || handle_owns_pointer {
            handle_owns_pointer
        } else {
            let mut snapper = snapping::Snapper {
                settings: editor.snap,
                scene: &self.evaluated,
                view: self.screen_view(rect),
                rect,
                cache: &mut self.snap_cache,
                grid_spacing: self.camera.grid_spacing(),
                shown: self.filter,
                hit: None,
            };
            let interaction = self.gizmo.interact(
                ui,
                &response,
                gizmo_geo.as_ref(),
                &mut doc.scene,
                &mut editor.commands,
                &mut snapper,
                keying,
                editor.transform_settings.soft,
            );
            self.snap_hit = snapper.hit;
            if interaction.moved_object {
                gizmo_geo = GizmoGeometry::new(
                    &doc.scene,
                    self.offsets_shown(editor).as_ref(),
                    self.placed(doc, editor),
                    editor,
                    &self.camera,
                    rect,
                    keying.frame,
                );
            }
            interaction.owns_pointer
        };
        if !navigating && !gizmo_owns_pointer {
            self.evaluate(doc);
            if !self.sculpt_tool(ui, &response, rect, doc, editor)
                && !self.pen_tool(ui, &response, rect, doc, editor)
                && !self.polygon_pen(ui, &response, rect, doc, editor)
                && !self.joint_tool(ui, &response, rect, doc, editor)
                && !self.handle_drag(ui, &response, rect, doc, editor)
                && !self.mesh_tools(ui, &response, rect, doc, editor)
                && !self.cut_tools(ui, &response, rect, editor)
                && !self.join_tools(ui, &response, rect, editor)
                && !self.selection_tools(ui, &response, rect, doc, editor)
            {
                self.pick_on_click(ui, &response, rect, editor);
            }
        } else if matches!(editor.tool, Tool::Sculpt | Tool::Paint) {
            self.pause_sculpt(doc);
        }
        self.context_menu(&response, doc, editor);

        // A gizmo drag above may have moved an object; free if nothing changed.
        // Animation is shown at the current (whole) frame.
        self.evaluate(doc);
        self.drop_material(ui, rect, editor);
        // Component modes: the active polygon object, and what a click would select.
        let target = self.component_target(editor);
        self.update_hover(target, &response, rect, editor, navigating);
        self.paint_view(ui, &painter, rect, doc, editor, index, gizmo_geo.as_ref());
        self.sculpt_cursor(
            &painter,
            editor.brushes.effective(editor.sculpt, ui.input(|i| i.modifiers.shift)),
        );
        let view_proj = self.camera.view_projection(rect.aspect_ratio());
        match &self.gesture {
            Gesture::Frame { start, end } => overlay::marquee(&painter, Rect::from_two_pos(*start, *end)),
            Gesture::LineCut { start, end, .. } | Gesture::Bridge { start, end, .. } => {
                overlay::cut_line(&painter, *start, *end);
            }
            Gesture::None | Gesture::Stroke(_) | Gesture::Tweak { .. } | Gesture::MeshTool(_) | Gesture::Cancelled => {}
        }
        if let Some(preview) = &self.loop_preview {
            overlay::cut_preview(&painter, rect, &view_proj, &preview.segments);
        }
        if let Some(hit) = &self.snap_hit {
            overlay::snap_target(&painter, rect, &view_proj, hit);
        }
        if (target.is_some() || self.spline_target(editor).is_some())
            && editor.tool == Tool::LiveSelection
            && let Some(pos) = response.hover_pos()
        {
            overlay::brush(&painter, pos, editor.selection_settings.radius);
        }

        editor.generator_notes.clear();
        editor.generator_notes.extend(self.evaluated.generator_notes());
        editor.generators_waiting = self.evaluated.is_stale();
        if editor.generators_waiting {
            ui.ctx().request_repaint();
        }
        if response.hovered() {
            let alt = ui.input(|i| i.modifiers.alt);
            editor.status_hint = Some(match (alt, editor.mode.component()) {
                (true, _) => NAV_HINT,
                (false, _) if editor.tool == Tool::Paint && editor.paints(doc) == PaintKind::Joints => {
                    self.joint_paint_hint(doc, editor)
                }
                (false, _)
                    if editor.tool == Tool::Paint && editor.paints(doc) == PaintKind::Map && self.sculpt.is_none() =>
                {
                    key("Choose a stored Vertex Map on an unlocked polygon object without hidden faces")
                }
                (false, _) if editor.tool == Tool::Paint && self.sculpt.is_some() => editor.paints(doc).hint(),
                (false, _) if editor.tool == Tool::Paint => {
                    key("Select an unlocked polygon object without deformers or hidden faces and choose the colour tag")
                }
                (false, _) if editor.tool == Tool::Sculpt && self.sculpt.is_none() => sculpt::blocked_hint(doc, editor),
                (false, _)
                    if editor.tool.rebuilds_mesh() && crate::commands::sculpted_active(doc, editor).is_some() =>
                {
                    key(crate::commands::SCULPT_LOCKED)
                }
                (false, _) if editor.tool == Tool::Sculpt => Tool::Sculpt.hint(),
                (false, Some(component)) => component_hint(component, editor.tool, target.is_some()),
                (false, None) => editor.tool.hint(),
            });
        }
    }

    /// What the Paint tool can do with the weights of joints here.
    fn joint_paint_hint(&self, doc: &Document, editor: &EditorState) -> &'static str {
        let joints = crate::painting::Target::find(doc, editor).and_then(|t| t.joints());
        let locked = joints.and_then(|(weights, joint)| weights.influences().get(joint));
        if self.sculpt.is_none() || locked.is_none() {
            key(
                "Select an unlocked mesh that is bound to joints, without hidden faces (Q switches a Subdivision Surface over it off)",
            )
        } else if locked.is_some_and(|joint| joint.locked) {
            key("This joint is locked: choose another one or open its padlock")
        } else {
            PaintKind::Joints.hint()
        }
    }

    /// Draws a view: the rendered scene, then the overlays every view shows (title,
    /// frustums, brackets, the gizmo, triad, HUD). `gizmo`: the active view's,
    /// already built; other views build their own (drawn, not used).
    #[expect(clippy::too_many_arguments, reason = "the pieces of one view's frame")]
    fn paint_view(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        rect: Rect,
        doc: &Document,
        editor: &EditorState,
        index: usize,
        gizmo: Option<&GizmoGeometry>,
    ) {
        overlay::background(painter, rect);
        self.evaluate(doc);
        let target = self.component_target(editor);
        let interactive = index == self.active;
        if let Some(gpu) = &mut self.gpu {
            self.frame.paint = if editor.tool == Tool::Paint && self.sculpt.is_some() {
                self.sculpt
                    .as_ref()
                    .and_then(sculpt::Session::preview)
                    .or_else(|| crate::painting::Target::find(doc, editor).map(|s| s.preview()))
            } else {
                None
            };
            self.frame.set_camera(&self.camera, rect.aspect_ratio());
            self.frame.show_grid = self.filter.shows(FilterItem::Grid);
            self.frame.display = self.display;
            self.frame.filter = self.filter;
            self.frame.effects = self.effects;
            // An Environment's picture's light all round, once decoded.
            self.frame.picture_ambient = self.evaluated.environment().and_then(|e| match e.surround {
                grid4d_eval::Surround::Picture(picture) => {
                    let id = picture.texture?;
                    editor.textures.ambient(id).map(|ambient| (id, ambient))
                }
                grid4d_eval::Surround::Sky(_) => None,
            });
            let start = Instant::now();
            self.frame
                .extract_with_materials(&self.evaluated, Some(doc.scene.materials()), |id| {
                    editor.selection.contains(id)
                });
            self.frame.component_style = component_style(ui.ctx().pixels_per_point());
            // What a click would select shows where the pointer is.
            let hover: &[ComponentHit] = if interactive { &self.hover } else { &[] };
            let soft = self
                .soft
                .refresh(&self.evaluated, target, editor.transform_settings.soft)
                .then_some(grid4d_render::SoftWeights {
                    weights: &self.soft.weights,
                    generation: self.soft.generation,
                });
            self.frame.extract_components(&self.evaluated, target, hover, soft);
            self.times.add(Part::Extraction, start);
            let start = Instant::now();
            gpu.sync_textures(doc.scene.textures(), &editor.textures);
            let texture = gpu.render(index, &self.frame, pixel_size(rect, ui.ctx().pixels_per_point()));
            self.times.add(Part::Drawing, start);
            // Drawn over the background gradient: the target is cleared to transparent.
            painter.image(
                texture,
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
            if interactive {
                self.paint_render_view(ui, painter, rect, editor, doc.render.region);
            }
        } else {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                tr("3D viewport unavailable: wgpu renderer not initialised"),
                egui::FontId::proportional(14.0),
                crate::theme::view_palette().text_dim,
            );
        }

        let linked = self.linked.filter(|_| index == 0);
        let label = linked
            .and_then(|id| doc.scene.get(id))
            .map_or_else(|| tr(self.kind.label()).to_owned(), |n| n.data.name.clone());
        if interactive && let Some(node) = self.spline_target(editor) {
            self.paint_spline_points(ui, painter, rect, node);
        }
        if interactive {
            self.paint_pen(painter, rect, doc, editor);
            self.paint_polygon_pen(painter, rect, editor);
            self.paint_deformer_handle(painter, rect, doc, editor);
            self.paint_render_region(painter, rect, doc);
            self.paint_clone_selection(painter, rect, doc, editor);
            self.paint_matrices(painter, rect, doc);
        }
        // Never over a Render View's picture.
        let rendered = editor
            .renders
            .view_render()
            .is_some_and(|view| view.key.view == index && view.picture.has_pixels());
        if !rendered {
            self.paint_joints(painter, rect, doc, editor, interactive);
        }
        overlay::view_label(painter, rect, &label);
        if editor.animation.autokey {
            overlay::autokey_frame(painter, rect);
        }
        let view_proj = self.camera.view_projection(rect.aspect_ratio());
        if self.filter.shows(FilterItem::Camera) {
            overlay::camera_frustums(
                painter,
                rect,
                &view_proj,
                &self.evaluated,
                &doc.scene,
                &editor.selection,
                linked,
            );
        }
        if self.filter.shows(FilterItem::Light) {
            overlay::light_shapes(painter, rect, &view_proj, &self.evaluated, &editor.selection);
        }
        overlay::selection_brackets(
            painter,
            rect,
            &view_proj,
            &self.evaluated,
            &editor.selection,
            self.filter,
        );
        let own;
        let gizmo = match gizmo {
            Some(geo) => Some(geo),
            None if !interactive => {
                own = GizmoGeometry::new(
                    &doc.scene,
                    self.offsets_shown(editor).as_ref(),
                    self.placed(doc, editor),
                    editor,
                    &self.camera,
                    rect,
                    f64::from(doc.time.frame()),
                );
                own.as_ref()
            }
            None => None,
        };
        if let Some(geo) = gizmo {
            geo.paint(painter, if interactive { self.gizmo.hot_axis() } else { None });
        }
        if self.filter.shows(FilterItem::WorldAxis) {
            overlay::axis_triad(painter, rect, &self.camera);
        }
        if self.filter.shows(FilterItem::Hud) {
            overlay::hud(painter, rect, &self.camera);
        }
        if interactive && self.times.shown {
            self.times.paint(painter, rect);
        }
    }

    /// Brings the evaluation to the document's current (whole) frame; free
    /// when nothing changed. Timed for View ▸ Frame Time.
    fn evaluate(&mut self, doc: &Document) {
        let start = Instant::now();
        self.evaluated.set_frame(f64::from(doc.time.frame()));
        self.evaluated.set_fps(doc.time.fps());
        self.evaluated.set_field_preview(self.field_preview);
        self.evaluated.update(&doc.scene);
        self.times.add(Part::Evaluation, start);
    }

    /// Where the active object is shown when a path moves it.
    fn placed(&self, doc: &Document, editor: &EditorState) -> Option<Placed> {
        let id = editor.selection.active().filter(|&id| rides(&doc.scene, Some(id)))?;
        Placed::of(&self.evaluated, &doc.scene, id, f64::from(doc.time.frame()))
    }

    /// The active object's deformed mesh when a Point Offsets deformer edits
    /// it (its points are what component edits move).
    fn offsets_shown(&self, editor: &EditorState) -> Option<grid4d_scene::MeshHandle> {
        let id = editor.selection.active()?;
        let (_, mesh, _) = self.evaluated.polygon(id)?;
        self.evaluated.deformed(id).filter(|d| d.id() == mesh.id()).cloned()
    }

    /// The active object and the component kind of the current mode, when the
    /// mode is a component mode and the active object a visible polygon object.
    fn component_target(&self, editor: &EditorState) -> Option<(NodeId, Component)> {
        if matches!(editor.tool, Tool::Sculpt | Tool::Paint) {
            return None;
        }
        let component = editor.mode.component()?;
        let id = editor.selection.active()?;
        self.evaluated.polygon(id)?;
        Some((id, component))
    }

    /// Recomputes what a click would select (none while navigating or dragging).
    fn update_hover(
        &mut self,
        target: Option<(NodeId, Component)>,
        response: &Response,
        rect: Rect,
        editor: &EditorState,
        navigating: bool,
    ) {
        self.hover.clear();
        let (Some((node, component)), Some(pos)) = (target, response.hover_pos()) else {
            return;
        };
        if navigating || response.dragged() || !matches!(self.gesture, Gesture::None) {
            return;
        }
        let cursor = local(pos, rect);
        let wrap = |i: u32| match component {
            Component::Point => ComponentHit::Point(i),
            Component::Edge => ComponentHit::Edge(i),
            Component::Polygon => ComponentHit::Polygon(i),
        };
        match editor.tool {
            Tool::LoopSelection | Tool::RingSelection => {
                let hits = self.loop_hits(rect, node, component, editor, cursor);
                self.hover.extend(hits.into_iter().map(wrap));
            }
            // The brush circle shows what Live Selection will paint; the cut
            // tools draw their own preview.
            Tool::LiveSelection
            | Tool::LoopCut
            | Tool::LineCut
            | Tool::Pen
            | Tool::PolygonPen
            | Tool::Sculpt
            | Tool::Paint
            | Tool::Joint => {}
            // A click with Bevel/Bridge/Weld still selects; show what it would pick.
            Tool::Bevel | Tool::Bridge | Tool::Weld => {
                let view = self.screen_view(rect);
                let radius = metrics::COMPONENT_PICK_RADIUS;
                self.hover
                    .extend(pick_component(&self.evaluated, node, component, &view, cursor, radius));
            }
            // Mesh tools: a click still selects, a drag runs the tool.
            Tool::RectangleSelection
            | Tool::Move
            | Tool::Scale
            | Tool::Rotate
            | Tool::Extrude
            | Tool::Inset
            | Tool::Slide
            | Tool::PlaneCut
            | Tool::ExtrudeAlongSpline
            | Tool::Mirror
            | Tool::Array
            | Tool::Crease => {
                let view = self.screen_view(rect);
                let radius = metrics::COMPONENT_PICK_RADIUS;
                self.hover
                    .extend(pick_component(&self.evaluated, node, component, &view, cursor, radius));
            }
        }
    }

    /// The camera as screen-space picking sees it, in points relative to `rect`.
    fn screen_view(&self, rect: Rect) -> ScreenView {
        ScreenView::new(&self.camera, GVec2::new(rect.width(), rect.height()))
    }

    /// Viewport header with C4D's menu set and the navigation drag-icons.
    /// The Render View over the active view: its picture (over black, without
    /// the grid), and a line saying how far it is.
    fn paint_render_view(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        rect: Rect,
        editor: &EditorState,
        doc_region: Option<grid4d_scene::RenderRegion>,
    ) {
        let Some(view) = editor.renders.view_render() else {
            self.render_view = None;
            return;
        };
        if view.key.view != self.active {
            return;
        }
        let picture = &view.picture;
        let progress = view.progress();
        if progress.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        if picture.has_pixels() {
            if self.render_view.as_ref().is_none_or(|t| t.version != picture.version) {
                let size = [
                    usize::try_from(picture.width).unwrap_or(0),
                    usize::try_from(picture.height).unwrap_or(0),
                ];
                let image = egui::ColorImage::from_rgb(size, &picture.rgb);
                let options = egui::TextureOptions::NEAREST;
                match &mut self.render_view {
                    Some(cached) => {
                        cached.texture.set(image, options);
                        cached.version = picture.version;
                    }
                    None => {
                        self.render_view = Some(RenderViewTexture {
                            version: picture.version,
                            texture: ui.ctx().load_texture("grid4d.render_view", image, options),
                        });
                    }
                }
            }
            if let Some(cached) = &self.render_view {
                // With a render region only its part was rendered: the rest
                // of the view stays the editor's drawing.
                let (shown, uv) = match doc_region {
                    Some(region) => {
                        let [l, t, r, b] = region.fractions();
                        (
                            render_region::screen_rect(rect, region),
                            Rect::from_min_max(pos2(l, t), pos2(r, b)),
                        )
                    }
                    None => (rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))),
                };
                painter.image(cached.texture.id(), shown, uv, egui::Color32::WHITE);
            }
        }
        let seconds = picture.elapsed.as_secs_f32();
        let status = match progress {
            Some(fraction) => trf(
                "Render View · rendering {0} % · {1} of {2} samples · {3} s",
                &[
                    &format!("{:.0}", fraction * 100.0),
                    &picture.samples,
                    &picture.total_samples,
                    &format!("{seconds:.1}"),
                ],
            ),
            None => trf(
                "Render View · {0} samples · {1} s · Esc clears",
                &[&picture.samples, &format!("{seconds:.1}")],
            ),
        };
        overlay::render_view_status(painter, rect, &status);
    }

    /// Links the view to `editor.view_camera` (or back to the editor camera) and
    /// follows the linked object at the current frame. A view moved outside `show`
    /// (framing) is written to the object first.
    fn follow_view_camera(&mut self, doc: &mut Document, editor: &mut EditorState) {
        let linked = editor.view_camera.filter(|&id| doc.scene.contains(id));
        editor.view_camera = linked;
        if linked != self.linked {
            self.finish_camera_edit(editor);
            match (self.linked, linked) {
                (None, Some(_)) => self.editor_camera = Some(self.camera),
                (Some(_), None) => {
                    if let Some(camera) = self.editor_camera.take() {
                        self.camera = camera;
                    }
                }
                (Some(_), Some(_)) | (None, None) => {}
            }
            self.linked = linked;
            self.synced = None;
        }
        let Some(id) = linked else { return };
        if self.synced.is_some_and(|s| s != self.camera) {
            self.write_view_camera(doc, editor, id);
        }
        let frame = f64::from(doc.time.frame());
        self.evaluated.set_frame(frame);
        self.evaluated.set_fps(doc.time.fps());
        self.evaluated.update(&doc.scene);
        // Where the object is drawn (animation, Target tags); a hidden one from the scene.
        let world = self
            .evaluated
            .nodes()
            .iter()
            .find(|n| n.id == id)
            .map_or_else(|| doc.scene.world_matrix_at(id, frame), |n| n.world);
        let fov = match doc.scene.get(id).map(|n| &n.data.kind) {
            Some(ObjectKind::Camera { fov_y_deg, .. }) => fov_y_deg.to_radians(),
            _ => self.camera.fov_y,
        };
        self.camera = OrbitCamera::from_world(&world, fov, self.camera.distance);
        self.synced = Some(self.camera);
    }

    /// Moves the linked object to where the view now is (a temporary value or a
    /// key, as for the gizmo); a Protection tag on position or rotation holds it.
    fn write_view_camera(&mut self, doc: &mut Document, editor: &mut EditorState, id: NodeId) {
        self.synced = Some(self.camera);
        let Some(node) = doc.scene.get(id) else { return };
        let protection = node.data.tags.protection();
        let placed = rides(&doc.scene, Some(id))
            .then(|| Placed::of(&self.evaluated, &doc.scene, id, f64::from(doc.time.frame())))
            .flatten();
        // On a path only its turn is its own, and that only without Tangential.
        if protection.position || protection.rotation || placed.is_some_and(|p| p.turned) {
            return; // the next frame follows the object again
        }
        if self.camera_edit.as_ref().is_none_or(|(edited, _)| *edited != id) {
            self.finish_camera_edit(editor);
            self.camera_edit = Some((id, node.data.clone()));
        }
        let keying = crate::keys::Keying::of(doc, editor);
        let parent = placed.map_or_else(
            || doc.scene.parent_world_matrix_at(id, keying.frame),
            |p| p.parent_world,
        );
        let local = Transform::from_matrix(&(parent.inverse() * self.camera.eye_matrix()));
        let mut shown = node.data.transform_at(keying.frame);
        if !placed.is_some_and(|p| p.on_path) {
            shown.position = local.position;
        }
        // Continuous angles (no jump from 180° to −180°), as with the gizmo.
        for i in 0..3 {
            let d = local.rotation[i] - shown.rotation[i];
            shown.rotation[i] += (d + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        }
        let mut data = node.data.clone();
        data.set_transform_at(&shown, keying.frame, keying.autokey);
        if let Some(node) = doc.scene.get_mut(id)
            && node.data != data
        {
            node.data = data;
        }
    }

    /// Records the navigation that moved the linked object as one undo step.
    fn finish_camera_edit(&mut self, editor: &mut EditorState) {
        if let Some((id, before)) = self.camera_edit.take() {
            editor.commands.push(EditorCommand::CommitLive {
                inverse: grid4d_scene::SceneEdit::SetData { id, data: before },
                label: "Move Camera",
            });
        }
    }

    fn header(&mut self, ui: &mut Ui, doc: &Document, editor: &mut EditorState, index: usize) {
        egui::Frame::new()
            .fill(p().bg_header)
            .inner_margin(Margin::symmetric(6, 0))
            .show(ui, |ui| {
                ui.set_height(metrics::HEADER_HEIGHT);
                ui.horizontal_centered(|ui| {
                    egui::MenuBar::new().ui(ui, |ui| {
                        ui.menu_button(tr("View"), |ui| {
                            for (label, cmd) in [
                                (key("Frame Scene (H)"), EditorCommand::FrameScene),
                                (key("Frame Selected Objects (O)"), EditorCommand::FrameSelected),
                                (key("Reset View"), EditorCommand::ResetView),
                            ] {
                                if ui.button(tr(label)).clicked() {
                                    editor.commands.push(cmd);
                                    ui.close();
                                }
                            }
                            ui.separator();
                            if ui
                                .add(egui::Button::new(tr("Frame Time")).selected(self.times.shown))
                                .on_hover_text(tr("Shows how long frames take, and the slowest part"))
                                .clicked()
                            {
                                self.times.shown = !self.times.shown;
                                ui.close();
                            }
                        });
                        ui.menu_button(tr("Cameras"), |ui| {
                            // View 1 may look through a camera; every view picks its projection.
                            if index == 0 {
                                cameras_menu(ui, doc, editor);
                                ui.separator();
                            }
                            for kind in ViewKind::ALL {
                                let current = self.kind == kind && (index != 0 || editor.view_camera.is_none());
                                if ui.add(egui::Button::new(tr(kind.label())).selected(current)).clicked() {
                                    if index == 0 {
                                        editor.view_camera = None;
                                    }
                                    self.kind = kind;
                                    self.camera = kind.aim(self.camera);
                                    ui.close();
                                }
                            }
                        });
                        ui.menu_button(tr("Display"), |ui| {
                            // This view's own mode (the shortcuts act on the active view).
                            for (shading, label, keys) in SHADING_MENU {
                                let current = self.display.shading == shading;
                                if ui
                                    .add(egui::Button::new(tr(label)).shortcut_text(keys).selected(current))
                                    .clicked()
                                {
                                    self.display.shading = shading;
                                    ui.close();
                                }
                            }
                            ui.separator();
                            for (style, label, keys) in STYLE_MENU {
                                let current = self.display.style == style;
                                if ui
                                    .add(egui::Button::new(tr(label)).shortcut_text(keys).selected(current))
                                    .clicked()
                                {
                                    self.display.style = style;
                                    ui.close();
                                }
                            }
                            for planned in [key("Isoparms — planned"), key("Skeleton — planned")] {
                                ui.add_enabled(false, egui::Button::new(tr(planned)));
                            }
                        });
                        ui.menu_button(tr("Options"), |ui| {
                            ui.checkbox(&mut self.effects.shadows, tr("Shadows")).on_hover_text(tr(
                                "The key light's shadow (Gouraud Shading): the first light whose Shadow is not None",
                            ));
                            ui.checkbox(&mut self.effects.ssao, tr("SSAO"))
                                .on_hover_text(tr("Ambient occlusion: darkens corners, creases and contact areas"));
                            ui.separator();
                            for planned in [key("Backface Culling"), key("X-Ray")] {
                                ui.add_enabled(false, egui::Button::new(tr(planned)))
                                    .on_disabled_hover_text(tr("Planned"));
                            }
                            ui.label(
                                egui::RichText::new(tr("Grid, World Axis and HUD: Filter menu"))
                                    .color(p().text_dim)
                                    .size(11.0),
                            );
                        });
                        ui.menu_button(tr("Filter"), |ui| self.filter_menu(ui));
                        ui.menu_button(tr("Panel"), |ui| {
                            for arrangement in Arrangement::ALL {
                                let current = self.arrangement == arrangement && self.solo.is_none();
                                if ui
                                    .add(egui::Button::new(tr(arrangement.label())).selected(current))
                                    .clicked()
                                {
                                    self.arrangement = arrangement;
                                    self.solo = None;
                                    ui.close();
                                }
                            }
                            ui.separator();
                            for (i, label, key) in [
                                (0, key("View 1"), "F1"),
                                (1, key("View 2"), "F2"),
                                (2, key("View 3"), "F3"),
                                (3, key("View 4"), "F4"),
                            ] {
                                let alone = self.solo == Some(i);
                                if ui
                                    .add(egui::Button::new(tr(label)).shortcut_text(key).selected(alone))
                                    .clicked()
                                {
                                    editor.commands.push(EditorCommand::ShowView(Some(i)));
                                    ui.close();
                                }
                            }
                            if ui.add(egui::Button::new(tr("All Views")).shortcut_text("F5")).clicked() {
                                editor.commands.push(EditorCommand::ShowView(None));
                                ui.close();
                            }
                            ui.label(
                                egui::RichText::new(tr("Middle-click a view to show it alone or in place"))
                                    .color(p().text_dim)
                                    .size(11.0),
                            );
                        });
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 1.0;
                        let style = IconStyle {
                            size: 22.0,
                            ..IconStyle::default()
                        };
                        // A narrow view (four on a small window) keeps its menus
                        // and drops the icons rather than drawing them over the menus.
                        let icons = if self.camera.is_parallel() { 2.0 } else { 3.0 };
                        if ui.available_width() < icons * (style.size + 1.0) {
                            return;
                        }
                        // Orthographic views do not orbit.
                        if !self.camera.is_parallel() {
                            let orbit = icon_button(ui, Icon::Rotate, style, "Drag to orbit").interact(Sense::drag());
                            if orbit.dragged() {
                                let d = orbit.drag_delta();
                                self.camera.orbit(-d.x * ORBIT_SPEED, d.y * ORBIT_SPEED);
                            }
                        }
                        let zoom = icon_button(ui, Icon::NavZoom, style, "Drag to zoom").interact(Sense::drag());
                        if zoom.dragged() {
                            let d = zoom.drag_delta();
                            self.camera.dolly((-(d.x - d.y) * DOLLY_DRAG_SPEED).exp());
                        }
                        let pan = icon_button(ui, Icon::Move, style, "Drag to pan").interact(Sense::drag());
                        if pan.dragged() {
                            let d = pan.drag_delta();
                            self.camera.pan(GVec2::new(d.x, d.y), self.view_rect.height());
                        }
                    });
                });
            });
    }

    /// The view's Filter menu: object types and elements on or off; Ctrl + click
    /// keeps only that one.
    fn filter_menu(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.button(tr("All")).clicked() {
                self.filter = ViewFilter::ALL;
            }
            if ui.button(tr("None")).clicked() {
                self.filter = ViewFilter::NONE;
            }
        });
        ui.separator();
        let only = ui.input(|i| i.modifiers.command);
        for (index, (item, label)) in FILTER_OBJECTS.into_iter().chain(FILTER_ELEMENTS).enumerate() {
            if index == FILTER_OBJECTS.len() {
                ui.separator();
            }
            let mut shown = self.filter.shows(item);
            if ui.checkbox(&mut shown, tr(label)).clicked() {
                if only {
                    self.filter = ViewFilter::only(item);
                } else {
                    self.filter.set(item, shown);
                }
            }
        }
        ui.label(
            egui::RichText::new(tr("Ctrl+click: show only this"))
                .color(p().text_dim)
                .size(11.0),
        );
    }

    /// Cinema 4D navigation. Returns `true` while the camera is being moved.
    /// With a `brush` (Live Selection), a plain middle drag sizes it instead of panning.
    fn navigate(&mut self, ui: &Ui, response: &Response, rect: Rect, brush: Option<&mut f32>) -> bool {
        let (alt, scroll) = ui.input(|i| (i.modifiers.alt, i.smooth_scroll_delta.y));
        let d = response.drag_delta();
        let mut active = false;

        if response.dragged_by(PointerButton::Middle) {
            match brush {
                Some(radius) if !alt => *radius = (*radius + d.x).clamp(1.0, 1000.0),
                _ => self.camera.pan(GVec2::new(d.x, d.y), rect.height()),
            }
            active = true;
        } else if alt && response.dragged_by(PointerButton::Primary) {
            // Orthographic views look along an axis: Alt + left drag pans there.
            if self.camera.is_parallel() {
                self.camera.pan(GVec2::new(d.x, d.y), rect.height());
            } else {
                self.camera.orbit(-d.x * ORBIT_SPEED, d.y * ORBIT_SPEED);
            }
            active = true;
        } else if alt && response.dragged_by(PointerButton::Secondary) {
            self.camera.dolly((-(d.x - d.y) * DOLLY_DRAG_SPEED).exp());
            active = true;
        }
        if response.hovered() && scroll != 0.0 {
            self.camera.dolly((-scroll * DOLLY_WHEEL_SPEED).exp());
            active = true;
        }
        active
    }

    fn pick_on_click(&self, ui: &Ui, response: &Response, rect: Rect, editor: &mut EditorState) {
        if !response.clicked_by(PointerButton::Primary) {
            return;
        }
        let modifiers = ui.input(|i| i.modifiers);
        if modifiers.alt {
            return;
        }
        let Some(pointer) = response.interact_pointer_pos() else {
            return;
        };
        // Points mode on an editable spline picks its control points.
        if let Some(node) = self.spline_target(editor) {
            let hit = self.spline_point_at(rect, node, pointer);
            editor.commands.push(EditorCommand::SelectComponents {
                node,
                component: Component::Point,
                hits: hit.into_iter().collect(),
                mode: SelectMode::for_components(modifiers),
            });
            return;
        }
        // A component mode on a polygon object picks its components, never objects.
        if let Some((node, component)) = self.component_target(editor) {
            let hit = pick_component(
                &self.evaluated,
                node,
                component,
                &self.screen_view(rect),
                local(pointer, rect),
                metrics::COMPONENT_PICK_RADIUS,
            );
            editor.commands.push(EditorCommand::SelectComponents {
                node,
                component,
                hits: hit.map(ComponentHit::index).into_iter().collect(),
                mode: SelectMode::for_components(modifiers),
            });
            return;
        }
        let ray = self.camera.ray_from_ndc(to_ndc(pointer, rect), rect.aspect_ratio());
        // A Clone Selection tag selected: its Cloner's clones, never objects.
        if let Some(node) = self.clone_target(editor) {
            let hit = pick_clone(&self.evaluated, ray, self.filter, node);
            editor.commands.push(EditorCommand::SelectClones {
                node,
                hits: hit.into_iter().collect(),
                mode: SelectMode::for_components(modifiers),
            });
            return;
        }
        let mode = SelectMode::from_modifiers(modifiers);
        // Joints lie inside meshes: they are chosen before them.
        if let Some(hit) = self.joint_at(rect, pointer) {
            editor.commands.push(EditorCommand::Select { id: hit.joint(), mode });
            return;
        }
        // A spline right under the pointer wins over the surface behind it.
        let near = pointer - rect.min;
        let curve = pick_curve(
            &self.evaluated,
            &self.screen_view(rect),
            GVec2::new(near.x, near.y),
            metrics::COMPONENT_PICK_RADIUS,
            self.filter,
        );
        match curve.or_else(|| pick(&self.evaluated, ray, self.filter)) {
            Some(id) => editor.commands.push(EditorCommand::Select { id, mode }),
            None if mode == SelectMode::Replace => editor.commands.push(EditorCommand::DeselectAll),
            None => {}
        }
    }

    /// A material dragged from the Material Manager and released over an object
    /// is assigned to it.
    fn drop_material(&self, ui: &Ui, rect: Rect, editor: &mut EditorState) {
        let Some(drag) = editor.materials.drag else { return };
        let Some(pointer) = ui.ctx().pointer_latest_pos().filter(|p| rect.contains(*p)) else {
            return;
        };
        editor.status_hint = Some("Release over an object to give it this material");
        if !ui.input(|i| i.pointer.any_released()) {
            return;
        }
        let ray = self.camera.ray_from_ndc(to_ndc(pointer, rect), rect.aspect_ratio());
        if let Some(id) = pick(&self.evaluated, ray, self.filter) {
            editor.commands.push(EditorCommand::AssignMaterial {
                material: drag.material,
                nodes: vec![id],
                layer: ui.input(|i| i.modifiers.shift),
            });
        }
    }

    fn context_menu(&self, response: &Response, doc: &Document, editor: &mut EditorState) {
        response.context_menu(|ui| {
            // The joints that move the point under a right click.
            if editor.tool == Tool::Paint && !editor.joint_paint.here.is_empty() {
                let joints = crate::painting::Target::find(doc, editor).and_then(|t| t.joints());
                let painted = joints.and_then(|(weights, i)| weights.influences().get(i)?.object);
                ui.label(egui::RichText::new(tr("Joints Here")).color(p().text_dim));
                for &(id, weight) in &editor.joint_paint.here {
                    let Some(node) = doc.scene.get(id) else { continue };
                    let item = egui::Button::new(&node.data.name)
                        .shortcut_text(format!("{:.0} %", weight * 100.0))
                        .selected(painted == Some(id));
                    if ui.add(item).clicked() {
                        editor.commands.push(EditorCommand::ChooseJoint(id));
                        ui.close();
                    }
                }
                ui.separator();
            }
            for (label, cmd) in [
                (key("Frame Scene"), EditorCommand::FrameScene),
                (key("Frame Selected Objects"), EditorCommand::FrameSelected),
            ] {
                if ui.button(tr(label)).clicked() {
                    editor.commands.push(cmd);
                    ui.close();
                }
            }
            ui.separator();
            ui.menu_button(tr("Create"), |ui| {
                for tag in ObjectKindTag::ALL {
                    if ui.button(tr(tag.label())).clicked() {
                        editor.commands.push(EditorCommand::CreateObject(tag));
                        ui.close();
                    }
                }
            });
            if !editor.selection.is_empty() {
                ui.separator();
                if ui.button(tr("Delete")).clicked() {
                    editor.commands.push(EditorCommand::DeleteSelected);
                    ui.close();
                }
            }
        });
    }
}

/// Size of `rect` in physical pixels, at least 1 × 1.
/// The Cameras menu: the editor camera, the scene's cameras, the active object.
fn cameras_menu(ui: &mut Ui, doc: &Document, editor: &mut EditorState) {
    let linked = editor.view_camera;
    if ui
        .add(egui::Button::new(tr("Default Camera")).selected(linked.is_none()))
        .on_hover_text(tr("The view's own camera"))
        .clicked()
    {
        editor.view_camera = None;
        ui.close();
    }
    ui.menu_button(tr("Use Camera"), |ui| {
        let mut any = false;
        doc.scene.walk(&mut Vec::new(), |id, node, _, _| {
            if matches!(node.data.kind, ObjectKind::Camera { .. }) {
                any = true;
                if ui
                    .add(egui::Button::new(&node.data.name).selected(linked == Some(id)))
                    .clicked()
                {
                    editor.view_camera = Some(id);
                    ui.close();
                }
            }
            true
        });
        if !any {
            ui.add_enabled(false, egui::Button::new(tr("No cameras in the scene")));
        }
    });
    let active = editor.selection.active();
    if ui
        .add_enabled(active.is_some(), egui::Button::new(tr("Selected Object as Camera")))
        .on_hover_text(tr("Look along the active object's −Z axis (e.g. to aim a light)"))
        .clicked()
    {
        editor.view_camera = active;
        ui.close();
    }
}

fn pixel_size(rect: Rect, pixels_per_point: f32) -> [u32; 2] {
    let px = |points: f32| {
        let pixels = (points * pixels_per_point).round().clamp(1.0, 16_384.0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "rounded and clamped to 1..=16384"
        )]
        let pixels = pixels as u32;
        pixels
    };
    [px(rect.width()), px(rect.height())]
}

/// Window position → position in `rect` (points from its top-left corner).
fn local(pos: Pos2, rect: Rect) -> GVec2 {
    GVec2::new(pos.x - rect.left(), pos.y - rect.top())
}

/// The component overlay in the theme's colours, sizes in physical pixels.
fn component_style(pixels_per_point: f32) -> ComponentStyle {
    let linear = |c: egui::Color32| egui::Rgba::from(c).to_array();
    ComponentStyle {
        wire: linear(crate::theme::view_palette().accent),
        selected: linear(crate::theme::view_palette().highlight),
        hover: linear(crate::theme::view_palette().text_strong),
        point_size: metrics::COMPONENT_POINT * pixels_per_point,
        edge_width: metrics::COMPONENT_EDGE * pixels_per_point,
        selected_edge_width: metrics::COMPONENT_EDGE_SELECTED * pixels_per_point,
        ..ComponentStyle::default()
    }
}

/// Status-bar help in a component mode (`active`: a polygon object to work on).
const fn component_hint(component: Component, tool: Tool, active: bool) -> &'static str {
    if !active {
        return key("Component modes work on a polygon object: select one, or press C to make a primitive editable");
    }
    match tool {
        Tool::LiveSelection => {
            return key(
                "Live Selection: paint to select · Shift adds · Ctrl removes · middle-drag sizes the brush · Esc cancels",
            );
        }
        Tool::RectangleSelection => {
            return key("Rectangle Selection: drag a frame · Shift adds · Ctrl removes · Esc cancels");
        }
        Tool::LoopSelection => {
            return key("Loop Selection: click to select the highlighted loop · Shift adds · Ctrl removes");
        }
        Tool::RingSelection => {
            return key("Ring Selection: click to select the highlighted ring · Shift adds · Ctrl removes");
        }
        Tool::Extrude => {
            return match component {
                Component::Polygon => key(
                    "Extrude: drag left/right to extrude the selected polygons (all when none is) · click selects · Esc cancels",
                ),
                Component::Edge => key(
                    "Extrude: drag left/right to extrude the selected border edges (all when none is) · click selects · Esc cancels",
                ),
                Component::Point => key("Extrude does not work on points yet: use Edges or Polygons mode"),
            };
        }
        Tool::Inset => {
            return match component {
                Component::Polygon => key(
                    "Inset: drag left/right to inset the selected polygons (all when none is) · click selects · Esc cancels",
                ),
                Component::Point | Component::Edge => key("Inset works in Polygons mode"),
            };
        }
        Tool::LoopCut => {
            return key(
                "Loop/Path Cut: hover an edge to see the loop · click cuts it there · Number of Cuts spaces them evenly",
            );
        }
        Tool::LineCut => return key("Line Cut: drag a line across the object · release cuts · Esc cancels"),
        Tool::Bevel => {
            return match component {
                Component::Edge | Component::Point => {
                    key("Bevel: drag left/right to bevel the selection · Apply in the Attribute Manager · Esc cancels")
                }
                Component::Polygon => key("Bevel works on edges or points: switch to Edges or Points mode"),
            };
        }
        Tool::Bridge => {
            return match component {
                Component::Polygon => key("Bridge: drag from one polygon to another · Apply bridges the two selected"),
                Component::Edge => key("Bridge: drag from one border edge to another · Apply bridges the two selected"),
                Component::Point => key("Bridge works in Polygons or Edges mode"),
            };
        }
        Tool::Weld => {
            return key("Weld: click a selected point to weld onto it, or anywhere else to weld at the centre");
        }
        Tool::Paint => return Tool::Paint.hint(),
        Tool::Sculpt => return Tool::Sculpt.hint(),
        Tool::Pen => return Tool::Pen.hint(),
        Tool::PlaneCut => {
            return key(
                "Plane Cut: drag left/right to move the cutting plane · Apply in the Attribute Manager · Esc cancels",
            );
        }
        Tool::PolygonPen => return Tool::PolygonPen.hint(),
        Tool::Joint => return Tool::Joint.hint(),
        Tool::ExtrudeAlongSpline => return Tool::ExtrudeAlongSpline.hint(),
        Tool::Mirror => return Tool::Mirror.hint(),
        Tool::Array => return Tool::Array.hint(),
        Tool::Crease => {
            return match component {
                Component::Edge => key(
                    "Crease: drag left/right to set the selected edges' crease · Apply in the Attribute Manager · Esc cancels",
                ),
                Component::Point | Component::Polygon => key("Crease works on edges: switch to Edges mode"),
            };
        }
        Tool::Slide => {
            return match component {
                Component::Point => key(
                    "Slide: drag left/right to slide the selected points along their edges · Apply in the Attribute Manager · Esc cancels",
                ),
                Component::Edge => {
                    key("Slide: drag left/right to slide the selected edge loops across their neighbours · Esc cancels")
                }
                Component::Polygon => key("Slide works on points or edges: switch to Points or Edges mode"),
            };
        }
        Tool::Move | Tool::Scale | Tool::Rotate => {}
    }
    match component {
        Component::Point => {
            key("Points: drag the gizmo to transform the selection · click selects · Shift adds · Ctrl removes")
        }
        Component::Edge => key("Edges: drag the gizmo to transform the selection · click selects · double-click: loop"),
        Component::Polygon => {
            key("Polygons: drag the gizmo to transform the selection · click selects · double-click: connected part")
        }
    }
}

/// Window position → normalised device coordinates (`[-1, 1]`, Y up).
pub(super) fn to_ndc(pos: Pos2, rect: Rect) -> GVec2 {
    GVec2::new(
        (pos.x - rect.left()) / rect.width() * 2.0 - 1.0,
        1.0 - (pos.y - rect.top()) / rect.height() * 2.0,
    )
}

/// World position → window position. `None` when behind the camera.
pub(super) fn project(view_proj: &Mat4, rect: Rect, point: Vec3) -> Option<Pos2> {
    let clip = *view_proj * point.extend(1.0);
    if clip.w <= 1e-4 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    Some(pos2(
        rect.left() + (ndc.x * 0.5 + 0.5) * rect.width(),
        rect.top() + (0.5 - ndc.y * 0.5) * rect.height(),
    ))
}

/// A node's world bounds for framing: its own extent, else what evaluation
/// built for it (`shown`), else just its position.
fn framing_bounds(shown: &HashMap<NodeId, Aabb>, id: NodeId, node: &grid4d_scene::Node, world: &Mat4) -> Aabb {
    if node.data.kind.local_bounds().is_none()
        && let Some(&bounds) = shown.get(&id)
    {
        return bounds;
    }
    node.world_bounds(world)
}

/// Whether a Material tag projects through the render's own camera (Camera
/// projection without a camera object): the renderer's scene then depends
/// on the view's camera.
fn looks_through_the_view(doc: &Document) -> bool {
    doc.scene.iter().any(|(_, node)| {
        node.data.tags.iter().any(|tag| {
            matches!(tag, grid4d_scene::Tag::Material(t)
                if t.projection == grid4d_geom::uv::Projection::Camera && t.camera.is_none())
        })
    })
}
/// Whether `id` or an object above it has an Along Path tag that names a path.
fn rides(scene: &Scene, id: Option<NodeId>) -> bool {
    std::iter::successors(id, |&at| scene.get(at)?.parent())
        .filter_map(|at| scene.get(at))
        .any(|node| node.data.tags.along_path().is_some_and(|path| path.spline.is_some()))
}

#[cfg(test)]
mod tests {
    use egui::{Event, Modifiers, RawInput, Vec2, vec2};

    use super::*;
    use crate::{EditMode, EditorCommand, SelectMode, Tool, commands};

    /// Runs the viewport headless (no GPU) in a real egui context.
    struct Harness {
        ctx: egui::Context,
        time: f64,
        doc: Document,
        editor: EditorState,
        viewport: ViewportPanel,
    }

    #[test]
    fn paint_stroke_is_cancellable_and_undo_removes_the_first_tag() {
        use grid4d_scene::{MeshHandle, Node, Tags, VertexColour};
        let mut h = Harness::new();
        h.doc = Document::new("Paint");
        let mesh = MeshHandle::new(grid4d_geom::primitives::plane(200., 200., 4, 4));
        let id = h.doc.scene.insert(Node::new("Plane", ObjectKind::polygon(mesh)));
        h.editor.selection.set_single(id);
        h.editor.tool = Tool::Paint;
        h.editor.paint.rgba = [0.2, 0.4, 0.6, 0.8];
        h.editor.sculpt.strength = 1.;
        h.frame(vec![]);
        let pos = h.viewport.screen_position(Vec3::ZERO).unwrap();
        let press = || vec![Event::PointerMoved(pos), Harness::button(pos, true)];
        let before = grid4d_io::to_bytes(&h.doc).unwrap();
        h.editor.sculpt.strength = 0.;
        h.frame(press());
        h.frame(vec![Harness::button(pos, false)]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        h.editor.sculpt.strength = 1.;
        h.frame(press());
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        h.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        h.frame(vec![Harness::button(pos, false)]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        h.frame(press());
        h.frame(vec![Harness::button(pos, false)]);
        let layer = h
            .doc
            .scene
            .get(id)
            .unwrap()
            .data
            .tags
            .vertex_colour(VertexColour::DEFAULT_NAME)
            .unwrap();
        assert!((layer.at(12)[0] - 0.2).abs() < 0.001);
        assert_eq!(layer.at(0), [1.; 4]);
        let after = grid4d_io::to_bytes(&h.doc).unwrap();
        assert_eq!(
            grid4d_io::to_bytes(&grid4d_io::from_bytes(&after).unwrap()).unwrap(),
            after
        );
        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        h.editor.commands.push(EditorCommand::Redo);
        h.frame(vec![]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), after);
    }

    #[test]
    fn paint_weights_reach_bend_while_held_and_escape_restores_the_shape() {
        use grid4d_geom::field::{Blend, FieldLayer, LayerSource};
        use grid4d_scene::{MapSource, MeshHandle, Node, Tag, Tags, VertexMap};
        let mut h = Harness::new();
        h.doc = Document::new("Live weights");
        let mesh = MeshHandle::new(grid4d_geom::primitives::plane(200., 200., 4, 4));
        let mut node = Node::new("Plane", ObjectKind::polygon(mesh.clone()));
        node.data.tags.push(Tag::VertexMap(VertexMap {
            name: "Jaw".into(),
            source: MapSource::Stored(None),
        }));
        let id = h.doc.scene.insert(node);
        let mut bend = Node::new(
            "Bend",
            ObjectKind::Bend(grid4d_geom::deform::Bend {
                size: Vec3::splat(400.),
                strength: 1.5,
                mode: grid4d_geom::deform::DeformerMode::Unlimited,
                ..Default::default()
            }),
        );
        bend.data
            .fields
            .layers
            .push(FieldLayer::new(LayerSource::Map("Jaw".into()), Blend::Normal));
        h.doc.scene.insert_child(id, bend).unwrap();
        h.editor.selection.set_single(id);
        h.editor.tag_selection = crate::TagRef::at(id, &h.doc.scene.get(id).unwrap().data.tags, 0);
        h.editor.tool = Tool::Paint;
        h.editor.sculpt.world_units = true;
        h.editor.sculpt.radius = 1000.;
        h.editor.sculpt.strength = 1.;
        h.frame(vec![]);
        let pos = h.viewport.screen_position(Vec3::ZERO).unwrap();
        let before = grid4d_io::to_bytes(&h.doc).unwrap();
        let points = |h: &Harness| h.viewport.evaluated.deformed(id).unwrap().mesh().points().to_vec();
        assert_eq!(points(&h), mesh.mesh().points());
        h.frame(vec![Event::PointerMoved(pos), Harness::button(pos, true)]);
        assert!(
            h.doc
                .scene
                .get(id)
                .unwrap()
                .data
                .tags
                .vertex_map("Jaw")
                .unwrap()
                .weight(12)
                > 0.99
        );
        assert_ne!(points(&h), mesh.mesh().points());
        h.frame(vec![]);
        assert_ne!(points(&h), mesh.mesh().points());
        h.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        assert_eq!(points(&h), mesh.mesh().points());
        assert_eq!(h.editor.history.undo_len(), 0);
    }

    /// A board along X from −100 to 100 seen from the front, bound to a joint
    /// in its middle and one in each half, the front one raised.
    fn bound_board() -> (Harness, NodeId, [NodeId; 3]) {
        use grid4d_scene::{Joint, MeshHandle, Node};
        let mut h = Harness::new();
        h.doc = Document::new("Joint weights");
        let mut mesh = grid4d_geom::primitives::plane(200., 60., 20, 6);
        for p in mesh.points_mut() {
            *p = Vec3::new(p.x, -p.z, 0.);
        }
        let board = Node::new("Board", ObjectKind::polygon(MeshHandle::new(mesh)));
        let board = h.doc.scene.insert(board);
        let joint = |x: f32| {
            let mut node = Node::new("Joint", ObjectKind::Joint(Joint::default()));
            node.data.transform.position.x = x;
            node
        };
        let middle = h.doc.scene.insert(joint(0.));
        let arms = [50., -50.].map(|x| h.doc.scene.insert_child(middle, joint(x)).unwrap());
        let joints = [middle, arms[0], arms[1]];
        h.editor.binding.settings.weights = crate::binding::WeightsFrom::None;
        h.editor.selection.set_all([board, middle, arms[0], arms[1]]);
        h.editor.commands.push(EditorCommand::BindToJoints);
        h.frame(vec![]);
        h.editor.selection.set_single(board);
        // Everything belongs to the middle joint; the front one is raised.
        h.editor.commands.push(EditorCommand::PaintWeights(board));
        h.editor.commands.push(EditorCommand::ChooseJoint(middle));
        h.editor.commands.push(EditorCommand::FillJointWeights);
        h.editor.commands.push(EditorCommand::ChooseJoint(arms[0]));
        h.frame(vec![]);
        h.doc.scene.get_mut(arms[0]).unwrap().data.transform.position.y = 40.;
        h.editor.commands.push(EditorCommand::ShowView(Some(3)));
        h.editor.sculpt.strength = 1.;
        h.editor.sculpt.radius = 30.;
        h.editor.sculpt.world_units = true;
        h.frame(vec![]);
        h.frame(vec![]);
        (h, board, joints)
    }

    #[test]
    fn joint_weights_are_painted_on_the_bent_mesh_on_both_sides() {
        use grid4d_scene::Tags;
        let (mut h, board, joints) = bound_board();
        let weights = |h: &Harness| h.doc.scene.get(board).unwrap().data.tags.weights().unwrap().clone();
        let shown = |h: &Harness| -> Vec<Vec3> {
            let mut eval = EvaluatedScene::new();
            eval.update(&h.doc.scene);
            let mesh = eval.deformed(board).unwrap();
            mesh.mesh().points().to_vec()
        };
        let own: Vec<Vec3> = shown(&h);
        let of = |h: &Harness, joint: usize, x: f32, y: f32| {
            let p = own
                .iter()
                .position(|p| p.abs_diff_eq(Vec3::new(x, y, 0.), 0.01))
                .unwrap();
            *weights(h).influences()[joint].weights.get(p).unwrap()
        };
        let escape = || Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let steps = h.editor.history.undo_len();
        let before = grid4d_io::to_bytes(&h.doc).unwrap();
        let at = |h: &Harness, x: f32, y: f32| h.viewport.screen_position(Vec3::new(x, y, 0.)).unwrap();
        let pos = at(&h, 70., 0.);
        let press = |pos| vec![Event::PointerMoved(pos), Harness::button(pos, true)];

        // The mesh follows while the button is held; Esc brings it back.
        h.frame(press(pos));
        assert_eq!(of(&h, 1, 70., 0.), 1.);
        assert_eq!(of(&h, 0, 70., 0.), 0.);
        assert!(shown(&h).iter().any(|p| p.y > 35.));
        h.frame(vec![escape()]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        h.frame(vec![Harness::button(pos, false)]);
        assert_eq!(h.editor.history.undo_len(), steps);

        // Both sides at once, although only one of them is raised: the other
        // side's joint gets the image.
        h.editor.brushes.mirror = [true, false, false];
        h.frame(press(pos));
        h.frame(vec![Harness::button(pos, false)]);
        h.frame(vec![]);
        assert_eq!(h.editor.history.undo_len(), steps + 1);
        let bent = shown(&h);
        assert!(bent.iter().any(|p| p.y > 35.));
        for p in own.iter().filter(|p| p.x > 0.) {
            assert_eq!(of(&h, 1, p.x, p.y), of(&h, 2, -p.x, p.y), "{p}");
            assert_eq!(of(&h, 2, p.x, p.y), 0.);
        }
        assert!(of(&h, 1, 70., 0.) > 0.9);

        // The next stroke goes where the mesh is now, just below the raised
        // point and above where the mesh was: the middle joint takes both back.
        h.editor.commands.push(EditorCommand::ChooseJoint(joints[0]));
        h.editor.sculpt.radius = 8.;
        h.frame(vec![]);
        let raised = at(&h, 70., 37.);
        h.frame(press(raised));
        h.frame(vec![Harness::button(raised, false)]);
        h.frame(vec![]);
        assert_eq!(h.editor.history.undo_len(), steps + 2);
        let left = of(&h, 1, 70., 0.);
        assert!(left < 0.7 && (of(&h, 0, 70., 0.) + left - 1.).abs() < 1e-5, "{left}");
        assert_eq!((of(&h, 2, -70., 0.), of(&h, 0, -70., 0.)), (left, of(&h, 0, 70., 0.)));
        assert!(of(&h, 1, 60., 0.) > 0.5, "beside the brush");
        let after = grid4d_io::to_bytes(&h.doc).unwrap();
        for _ in 0..2 {
            h.editor.commands.push(EditorCommand::Undo);
        }
        h.frame(vec![]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        for _ in 0..2 {
            h.editor.commands.push(EditorCommand::Redo);
        }
        h.frame(vec![]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), after);

        // A locked joint cannot be painted.
        h.editor.commands.push(EditorCommand::ChooseJoint(joints[1]));
        h.editor.commands.push(EditorCommand::LockJoint {
            node: board,
            joint: 1,
            others: false,
        });
        h.frame(vec![]);
        let steps = h.editor.history.undo_len();
        h.frame(press(pos));
        h.frame(vec![Harness::button(pos, false)]);
        assert_eq!(h.editor.history.undo_len(), steps);
        assert!(
            h.editor
                .status_hint
                .is_some_and(|t| t.starts_with("This joint is locked"))
        );
    }

    #[test]
    fn a_right_click_lists_the_joints_that_move_the_point() {
        let (mut h, _, joints) = bound_board();
        h.editor.weight.weight = 0.25;
        h.editor.commands.push(EditorCommand::FillJointWeights);
        h.frame(vec![]);
        h.frame(vec![]);
        // A quarter of the way up with the raised joint.
        let pos = h.viewport.screen_position(Vec3::new(-50., 10., 0.)).unwrap();
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut click = |pos| {
            h.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
            h.frame(vec![button(pos, false)]);
            h.editor.joint_paint.here.clone()
        };
        let here = click(pos);
        assert_eq!(here.iter().map(|j| j.0).collect::<Vec<_>>(), [joints[0], joints[1]]);
        assert!((here[0].1 - 0.75).abs() < 1e-4 && (here[1].1 - 0.25).abs() < 1e-4);
        assert_eq!(click(Pos2::new(30., 300.)), [], "beside the mesh");
    }

    #[test]
    fn paint_weights_create_on_change_only_and_round_trip_as_one_edit() {
        use grid4d_scene::{MeshHandle, Node, Tags, VertexMap};
        let mut h = Harness::new();
        h.doc = Document::new("Paint");
        let mesh = MeshHandle::new(grid4d_geom::primitives::plane(200., 200., 4, 4));
        let id = h.doc.scene.insert(Node::new("Plane", ObjectKind::polygon(mesh)));
        h.editor.selection.set_single(id);
        h.editor.tool = Tool::Paint;
        h.editor.paint_kind = PaintKind::Map;
        h.editor.sculpt.strength = 1.;
        h.frame(vec![]);
        let pos = h.viewport.screen_position(Vec3::ZERO).unwrap();
        let press = || vec![Event::PointerMoved(pos), Harness::button(pos, true)];
        let before = grid4d_io::to_bytes(&h.doc).unwrap();
        h.editor.weight.mode = grid4d_geom::sculpt::WeightMode::Subtract;
        h.frame(press());
        h.frame(vec![Harness::button(pos, false)]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        h.editor.weight.mode = grid4d_geom::sculpt::WeightMode::Add;
        h.frame(press());
        let next = h.viewport.screen_position(Vec3::X * 50.).unwrap();
        h.frame(vec![Event::PointerMoved(next)]);
        h.frame(vec![Harness::button(next, false)]);
        assert_eq!(h.editor.history.undo_len(), 1);
        let map = h
            .doc
            .scene
            .get(id)
            .unwrap()
            .data
            .tags
            .vertex_map(VertexMap::DEFAULT_NAME)
            .unwrap();
        assert!(map.weight(12) > 0.99 && map.weight(13) > 0.);
        let after = grid4d_io::to_bytes(&h.doc).unwrap();
        assert_eq!(
            grid4d_io::to_bytes(&grid4d_io::from_bytes(&after).unwrap()).unwrap(),
            after
        );
        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        h.editor.commands.push(EditorCommand::Redo);
        h.frame(vec![]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), after);
    }

    #[test]
    fn sculpt_pen_force_counts_once_alongside_synthetic_pointer_events() {
        use grid4d_scene::{MeshHandle, Node, Tag};
        let peak = |pressure: f32| {
            let mut h = Harness::new();
            h.doc = Document::new("Pen");
            let base = MeshHandle::new(grid4d_geom::primitives::plane(500., 500., 50, 50));
            let id = h.doc.scene.insert(Node::new("Plane", ObjectKind::polygon(base)));
            h.editor.selection.set_single(id);
            h.editor.tool = Tool::Sculpt;
            h.frame(vec![]);
            let pos = h.viewport.screen_position(Vec3::ZERO).unwrap();
            let pen = |phase| Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(1),
                pos,
                phase,
                force: Some(pressure),
            };
            h.frame(vec![
                Event::PointerMoved(pos),
                Harness::button(pos, true),
                pen(egui::TouchPhase::Start),
            ]);
            h.frame(vec![Harness::button(pos, false), pen(egui::TouchPhase::End)]);
            match h.doc.scene.get(id).unwrap().data.tags.as_slice() {
                [] => 0.,
                [Tag::Sculpt(tag)] => tag.layers[0].levels[0].iter().map(|d| d.y).fold(0., f32::max),
                _ => panic!("unexpected tags"),
            }
        };
        assert_eq!(peak(0.), 0.);
        let full = peak(1.);
        assert!(full > 0.);
        assert!((peak(0.25) - full * 0.25).abs() < 0.00001);
    }

    #[test]
    fn erase_at_a_fine_level_only_changes_the_active_layer_and_undo_is_exact() {
        use grid4d_scene::{MeshHandle, Node, Sculpt, Tag, Tags};
        let mut h = Harness::new();
        h.doc = Document::new("Details");
        let base = MeshHandle::new(grid4d_geom::primitives::plane(200., 200., 4, 4));
        let mut obj = Node::new("Plane", ObjectKind::polygon(base));
        let mut tag = Sculpt::zero(25).subdivided(81).with_layer("Fine".into()).unwrap();
        tag.layers[1].strength = 0.4;
        *tag.layers[0].levels[1].get_mut(12).unwrap() = Vec3::Y * 3.;
        *tag.layers[1].levels[0].get_mut(0).unwrap() = Vec3::X;
        *tag.layers[1].levels[1].get_mut(12).unwrap() = Vec3::Y * 5.;
        obj.data.tags.push(Tag::Sculpt(tag.clone().into()));
        let id = h.doc.scene.insert(obj);
        h.editor.selection.set_single(id);
        h.editor.tool = Tool::Sculpt;
        h.editor.sculpt.brush = grid4d_geom::sculpt::Brush::Erase;
        h.editor.sculpt.strength = 1.;
        h.frame(vec![]);
        let centre = h.viewport.evaluated.sculpted(id).unwrap().mesh().points()[12];
        let pos = h.viewport.screen_position(centre).unwrap();
        h.frame(vec![Event::PointerMoved(pos), Harness::button(pos, true)]);
        h.frame(vec![Harness::button(pos, false)]);
        let edited = h.doc.scene.get(id).unwrap().data.tags.sculpt().unwrap();
        assert!(edited.layers[1].levels[1].get(12).unwrap().length() < 0.001);
        assert_eq!(edited.layers[0], tag.layers[0]);
        assert_eq!(edited.layers[1].levels[0], tag.layers[1].levels[0]);
        assert_eq!(edited.layers[1].strength, 0.4);
        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        assert_eq!(**h.doc.scene.get(id).unwrap().data.tags.sculpt().unwrap(), tag);
    }

    #[test]
    fn mirrored_mask_is_one_undo_step_and_escape_restores_the_live_mask() {
        use grid4d_scene::{MeshHandle, Node, Tags};
        let mut h = Harness::new();
        h.doc = Document::new("Mask");
        let mesh = MeshHandle::new(grid4d_geom::primitives::plane(400., 400., 8, 8));
        let id = h.doc.scene.insert(Node::new("Plane", ObjectKind::polygon(mesh)));
        h.editor.selection.set_single(id);
        h.editor.tool = Tool::Sculpt;
        h.editor.sculpt.brush = grid4d_geom::sculpt::Brush::Mask;
        h.editor.sculpt.world_units = true;
        h.editor.sculpt.radius = 30.;
        h.editor.brushes.mirror = [true, false, true];
        h.frame(vec![]);
        let pos = h.viewport.screen_position(Vec3::new(50., 0., 50.)).unwrap();
        let press = || vec![Event::PointerMoved(pos), Harness::button(pos, true)];
        let up = || vec![Harness::button(pos, false)];
        let before = grid4d_io::to_bytes(&h.doc).unwrap();
        h.frame(press());
        assert_eq!(h.editor.brushes.masked, 4);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        h.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        h.frame(up());
        assert_eq!(h.editor.brushes.masked, 0);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        h.frame(press());
        h.frame(up());
        let tag = h.doc.scene.get(id).unwrap().data.tags.sculpt().unwrap();
        assert_eq!(tag.masks[0].iter().filter(|&&m| m > 0.).count(), 4);
        assert!(tag.layers[0].levels[0].iter().all(|&d| d == Vec3::ZERO));
        let after = grid4d_io::to_bytes(&h.doc).unwrap();
        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        h.editor.commands.push(EditorCommand::Redo);
        h.frame(vec![]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), after);
        h.frame(vec![]);
        assert_eq!(h.editor.brushes.masked, 4);
    }

    #[test]
    fn sculpt_commit_cancel_and_undo_preserve_the_base() {
        use grid4d_scene::{MeshHandle, Node, Tag};
        let mut h = Harness::new();
        h.doc = Document::new("Sculpt");
        let base = MeshHandle::new(grid4d_geom::primitives::plane(500., 500., 50, 50));
        let id = h
            .doc
            .scene
            .insert(Node::new("Plane", ObjectKind::polygon(base.clone())));
        h.editor.selection.set_single(id);
        h.editor.tool = Tool::Sculpt;
        h.frame(vec![]);
        let pos = h.viewport.screen_position(Vec3::ZERO).unwrap();
        let press = || vec![Event::PointerMoved(pos), Harness::button(pos, true)];
        let up = || vec![Harness::button(pos, false)];
        let before = grid4d_io::to_bytes(&h.doc).unwrap();
        h.frame(press());
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        h.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        h.frame(up());
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        h.frame(press());
        h.frame(up());
        let [Tag::Sculpt(first)] = h.doc.scene.get(id).unwrap().data.tags.as_slice() else {
            panic!("expected a Sculpt tag")
        };
        let first = first.clone();
        assert!(first.layers[0].levels[0].iter().any(|d| *d != Vec3::ZERO));
        let (node, original, _) = h.viewport.evaluated.polygon(id).unwrap();
        assert_eq!(original.id(), base.id());
        let grid4d_eval::PickShape::Mesh(draw) = node.pick else {
            panic!("expected a pickable mesh")
        };
        assert_ne!(draw, base.id());
        let after = grid4d_io::to_bytes(&h.doc).unwrap();
        h.frame(vec![]);
        assert_eq!(
            h.viewport.evaluated.polygon(id).unwrap().0.pick,
            grid4d_eval::PickShape::Mesh(draw)
        );
        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), before);
        h.editor.commands.push(EditorCommand::Redo);
        h.frame(vec![]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), after);
        h.frame(press());
        h.frame(up());
        assert_ne!(grid4d_io::to_bytes(&h.doc).unwrap(), after);
        assert_eq!(h.doc.scene.get(id).unwrap().data.tags.len(), 1);
        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        assert_eq!(grid4d_io::to_bytes(&h.doc).unwrap(), after);
    }

    impl Harness {
        fn new() -> Self {
            let doc = Document::with_demo_scene();
            let mut editor = EditorState {
                tool: Tool::Move,
                ..EditorState::default()
            };
            let cube = doc.scene.roots()[0];
            editor.selection.set_single(cube);
            Self {
                ctx: egui::Context::default(),
                time: 0.0,
                doc,
                editor,
                viewport: ViewportPanel::new(None),
            }
        }

        /// Runs frames until the Render View has every sample.
        fn render_view_wait(&mut self) {
            let deadline = Instant::now() + std::time::Duration::from_secs(20);
            while self.editor.renders.view_render().is_some_and(|v| v.is_rendering()) {
                assert!(Instant::now() < deadline, "the Render View did not finish");
                std::thread::sleep(std::time::Duration::from_millis(2));
                self.frame(Vec::new());
            }
        }

        /// Renders the active view and waits for the Render View.
        fn render_view(&mut self) {
            self.editor.commands.push(EditorCommand::RenderView);
            self.frame(Vec::new());
            crate::rendering::tests::wait_view(&mut self.editor.renders);
            self.frame(Vec::new());
            assert!(self.editor.renders.view_render().is_some(), "the Render View shows");
        }

        /// One frame: input events, layout, then the queued commands (as the app does).
        fn frame(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let (doc, editor, viewport) = (&mut self.doc, &mut self.editor, &mut self.viewport);
            self.ctx
                .run_ui(input, |ui| {
                    egui::CentralPanel::no_frame().show(ui, |ui| viewport.show(ui, doc, editor));
                })
                // No renderer here: font textures are never uploaded.
                .drop_without_applying_deltas();
            commands::apply_pending(doc, editor, viewport);
        }

        fn button(pos: Pos2, pressed: bool) -> Event {
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }
        }

        /// Makes the object named `name` active and editable, then enters `mode` with `tool`.
        fn edit(&mut self, name: &str, mode: EditMode, tool: Tool) -> NodeId {
            let id = self.doc.scene.iter().find(|(_, n)| n.data.name == name).unwrap().0;
            self.editor.selection.set_single(id);
            self.editor.commands.push(EditorCommand::MakeEditable);
            self.frame(vec![]);
            self.editor.mode = mode;
            self.editor.tool = tool;
            self.frame(vec![]);
            id
        }

        fn mesh(&self, id: NodeId) -> grid4d_scene::MeshHandle {
            let ObjectKind::Polygon { mesh, .. } = &self.doc.scene.get(id).unwrap().data.kind else {
                panic!("not a polygon object");
            };
            mesh.clone()
        }

        fn components(&self, id: NodeId) -> Components {
            let ObjectKind::Polygon { components, .. } = &self.doc.scene.get(id).unwrap().data.kind else {
                panic!("not a polygon object");
            };
            components.clone()
        }

        fn select(&mut self, id: NodeId, component: Component, hits: Vec<u32>) {
            self.editor.commands.push(EditorCommand::SelectComponents {
                node: id,
                component,
                hits,
                mode: SelectMode::Replace,
            });
            self.frame(vec![]);
        }

        /// Drags gizmo handle `axis` by `steps` × 15 points along it.
        fn drag_handle(&mut self, axis: usize, steps: u8) {
            let geo = GizmoGeometry::new(
                &self.doc.scene,
                None,
                None,
                &self.editor,
                &self.viewport.camera,
                self.viewport.view_rect,
                f64::from(self.doc.time.frame()),
            )
            .expect("a gizmo");
            let (start, dir) = geo.handle_for_test(axis).unwrap();
            self.frame(vec![Event::PointerMoved(start)]);
            self.frame(vec![Self::button(start, true)]);
            let mut pointer = start;
            for _ in 0..steps {
                pointer += dir * 15.0;
                self.frame(vec![Event::PointerMoved(pointer)]);
            }
            self.frame(vec![Self::button(pointer, false)]);
            self.frame(vec![]);
        }

        /// Press at `from`, drag in steps to `to`, release.
        fn drag(&mut self, from: Pos2, to: Pos2) {
            self.frame(vec![Event::PointerMoved(from)]);
            self.frame(vec![Self::button(from, true)]);
            for step in 1..=4u8 {
                self.frame(vec![Event::PointerMoved(from + (to - from) * f32::from(step) / 4.0)]);
            }
            self.frame(vec![Self::button(to, false)]);
            self.frame(vec![]);
        }

        fn selected(&self, id: NodeId, component: Component) -> Vec<usize> {
            let ObjectKind::Polygon { components, .. } = &self.doc.scene.get(id).unwrap().data.kind else {
                panic!("not a polygon object");
            };
            components.selected().get(component).iter().collect()
        }

        fn position(&self, id: NodeId) -> Vec3 {
            self.doc.scene.get(id).unwrap().data.transform.position
        }
    }

    #[test]
    fn a_protection_tag_hides_the_gizmo_of_its_channels() {
        let mut h = Harness::new();
        h.frame(vec![]);
        let cube = h.editor.selection.active().unwrap();
        h.doc.scene.get_mut(cube).unwrap().data.tags = vec![grid4d_scene::Tag::Protection {
            position: true,
            scale: false,
            rotation: true,
        }];
        let gizmo = |h: &Harness, tool| {
            let mut editor = EditorState {
                tool,
                ..EditorState::default()
            };
            editor.selection.set_single(cube);
            GizmoGeometry::new(
                &h.doc.scene,
                None,
                None,
                &editor,
                &h.viewport.camera,
                h.viewport.view_rect,
                0.0,
            )
            .is_some()
        };
        assert!(!gizmo(&h, Tool::Move), "position protected");
        assert!(gizmo(&h, Tool::Scale), "scale free");
        assert!(!gizmo(&h, Tool::Rotate), "rotation protected");
    }

    #[test]
    fn a_gizmo_drag_is_one_undo_step() {
        let mut h = Harness::new();
        h.frame(vec![]); // lay out once so the viewport knows its 3D rect
        let cube = h.editor.selection.active().unwrap();
        let geo = GizmoGeometry::new(
            &h.doc.scene,
            None,
            None,
            &h.editor,
            &h.viewport.camera,
            h.viewport.view_rect,
            0.0,
        )
        .unwrap();
        let (start, dir): (Pos2, Vec2) = geo.handle_for_test(0).unwrap();
        let before = h.position(cube);

        h.frame(vec![Event::PointerMoved(start)]);
        h.frame(vec![Harness::button(start, true)]);
        let mut pointer = start;
        for _ in 0..4 {
            pointer += dir * 15.0;
            h.frame(vec![Event::PointerMoved(pointer)]);
        }
        let dragged = h.position(cube);
        assert!(
            dragged.x > before.x + 1.0,
            "the X handle moves along X: {before:?} -> {dragged:?}"
        );
        assert!((dragged.y - before.y).abs() < 1e-3 && (dragged.z - before.z).abs() < 1e-3);
        assert!(!h.editor.history.can_undo(), "nothing is recorded while dragging");

        h.frame(vec![Harness::button(pointer, false)]);
        h.frame(vec![]);
        assert_eq!(h.editor.history.undo_len(), 1, "the whole drag is one step");
        assert_eq!(h.editor.history.undo_label(), Some("Move"));

        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        assert_eq!(h.position(cube), before);
        h.editor.commands.push(EditorCommand::Redo);
        h.frame(vec![]);
        assert_eq!(h.position(cube), dragged);
    }

    #[test]
    fn a_rectangle_frame_selects_the_visible_points_inside_it() {
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Points, Tool::RectangleSelection);
        let rect = h.viewport.view_rect;
        h.drag(rect.min + vec2(4.0, 4.0), rect.max - vec2(4.0, 4.0));
        assert_eq!(
            h.selected(cube, Component::Point).len(),
            7,
            "the corner behind the cube stays out"
        );
        assert_eq!(h.editor.history.undo_label(), Some("Select Points"));
        assert!(h.viewport.gesture_is_idle());
    }

    #[test]
    fn a_live_selection_stroke_is_one_undo_step_and_esc_cancels_one() {
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Points, Tool::LiveSelection);
        h.editor.selection_settings.radius = 2000.0;
        let centre = h.viewport.view_rect.center();
        let steps = h.editor.history.undo_len();
        h.drag(centre, centre + vec2(30.0, 10.0));
        assert_eq!(h.selected(cube, Component::Point).len(), 7);
        assert_eq!(h.editor.history.undo_len(), steps + 1, "the whole stroke is one step");
        assert_eq!(h.editor.history.undo_label(), Some("Live Selection"));

        // A Ctrl stroke would remove everything; Esc puts it back and records nothing.
        let ctrl = Modifiers::COMMAND;
        h.frame(vec![Event::ModifiersChanged(ctrl), Event::PointerMoved(centre)]);
        h.frame(vec![Event::PointerButton {
            pos: centre,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: ctrl,
        }]);
        h.frame(vec![Event::PointerMoved(centre + vec2(20.0, 0.0))]);
        assert!(h.selected(cube, Component::Point).is_empty(), "painted away live");
        h.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: ctrl,
        }]);
        h.frame(vec![
            Harness::button(centre, false),
            Event::ModifiersChanged(Modifiers::NONE),
        ]);
        h.frame(vec![]);
        assert_eq!(
            h.selected(cube, Component::Point).len(),
            7,
            "Esc restored the selection"
        );
        assert_eq!(
            h.editor.history.undo_len(),
            steps + 1,
            "a cancelled stroke records nothing"
        );
    }

    #[test]
    fn loop_selection_takes_the_whole_equator() {
        let mut h = Harness::new();
        let sphere = h.edit("Sphere", EditMode::Edges, Tool::LoopSelection);
        let node = h.doc.scene.get(sphere).unwrap();
        let ObjectKind::Polygon { mesh, .. } = &node.data.kind else {
            panic!("the sphere was made editable");
        };
        let mesh = mesh.clone();
        let world = h.doc.scene.world_matrix(sphere);
        let eye = h.viewport.camera.eye();
        let points = mesh.mesh().points();
        // The equator edge nearest to the camera, at its middle.
        let middle = mesh
            .topology()
            .edges()
            .iter()
            .filter(|&&[a, b]| points[a as usize].y.abs() < 1e-3 && points[b as usize].y.abs() < 1e-3)
            .map(|&[a, b]| world.transform_point3((points[a as usize] + points[b as usize]) * 0.5))
            .min_by(|a, b| a.distance(eye).total_cmp(&b.distance(eye)))
            .unwrap();
        let rect = h.viewport.view_rect;
        let view_proj = h.viewport.camera.view_projection(rect.aspect_ratio());
        let at = project(&view_proj, rect, middle).unwrap();
        h.frame(vec![Event::PointerMoved(at)]);
        assert_eq!(h.viewport.hover.len(), 24, "the loop is previewed under the cursor");
        h.frame(vec![Harness::button(at, true)]);
        h.frame(vec![Harness::button(at, false)]);
        h.frame(vec![]);
        let corners = h.selected(sphere, Component::Edge);
        let topology = mesh.topology();
        let edges: std::collections::BTreeSet<u32> = corners.iter().filter_map(|&c| topology.corner_edge(c)).collect();
        assert_eq!(edges.len(), 24, "24 segments around");
        assert_eq!(h.editor.history.undo_label(), Some("Select Edges"));
    }

    #[test]
    fn a_rectangle_in_model_mode_selects_objects() {
        let mut h = Harness::new();
        h.editor.tool = Tool::RectangleSelection;
        h.frame(vec![]);
        let rect = h.viewport.view_rect;
        h.drag(rect.min + vec2(2.0, 2.0), rect.max - vec2(2.0, 2.0));
        let names: Vec<&str> = h
            .editor
            .selection
            .as_slice()
            .iter()
            .map(|&id| h.doc.scene.get(id).unwrap().data.name.as_str())
            .collect();
        assert!(names.contains(&"Cube") && names.contains(&"Sphere"), "{names:?}");
        assert!(!names.contains(&"Group"), "Nulls are not picked in the viewport");
    }

    #[test]
    fn a_click_in_points_mode_selects_the_visible_point_under_the_cursor() {
        let mut h = Harness::new();
        h.editor.commands.push(EditorCommand::MakeEditable);
        h.frame(vec![]);
        h.editor.mode = EditMode::Points;
        h.frame(vec![]);
        let cube = h.editor.selection.active().unwrap();
        let node = h.doc.scene.get(cube).unwrap();
        let ObjectKind::Polygon { mesh, .. } = &node.data.kind else {
            panic!("the cube was made editable");
        };
        let world = h.doc.scene.world_matrix(cube);
        let eye = h.viewport.camera.eye();
        let (nearest, position) = mesh
            .mesh()
            .points()
            .iter()
            .map(|&p| world.transform_point3(p))
            .enumerate()
            .min_by(|a, b| a.1.distance(eye).total_cmp(&b.1.distance(eye)))
            .unwrap();
        let rect = h.viewport.view_rect;
        let view_proj = h.viewport.camera.view_projection(rect.aspect_ratio());
        let at = project(&view_proj, rect, position).unwrap() + vec2(2.0, 1.0);

        h.frame(vec![Event::PointerMoved(at)]);
        assert_eq!(h.viewport.hover, [ComponentHit::Point(u32::try_from(nearest).unwrap())]);
        h.frame(vec![Harness::button(at, true)]);
        h.frame(vec![Harness::button(at, false)]);
        h.frame(vec![]);
        let node = h.doc.scene.get(cube).unwrap();
        let ObjectKind::Polygon { components, .. } = &node.data.kind else {
            panic!();
        };
        assert_eq!(components.selected().points.iter().collect::<Vec<_>>(), [nearest]);
        assert_eq!(h.editor.history.undo_label(), Some("Select Points"));
        assert_eq!(h.editor.selection.as_slice(), &[cube], "objects stay selected");
    }

    #[test]
    fn the_gizmo_moves_the_selected_points_as_one_undo_step() {
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Points, Tool::Move);
        h.select(cube, Component::Point, vec![0]);
        let (before, components) = (h.mesh(cube), h.components(cube));
        let steps = h.editor.history.undo_len();

        h.drag_handle(0, 4);
        let after = h.mesh(cube);
        assert_ne!(after.id(), before.id(), "the moved mesh is a new mesh");
        assert!(h.components(cube).same(&components), "…with the very same selection");
        let moved = after.mesh().points()[0] - before.mesh().points()[0];
        assert!(
            moved.x > 1.0 && moved.y.abs() < 1e-3 && moved.z.abs() < 1e-3,
            "along X: {moved:?}"
        );
        assert_eq!(
            after.mesh().points()[1..],
            before.mesh().points()[1..],
            "only the selected point"
        );
        assert_eq!(h.editor.history.undo_len(), steps + 1, "the whole drag is one step");
        assert_eq!(h.editor.history.undo_label(), Some("Move Points"));

        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        assert_eq!(h.mesh(cube).id(), before.id(), "undo brings the original mesh back");
    }

    /// The gizmo sits where the animation puts the object, and a drag writes a
    /// temporary value, or a key with Autokeying.
    #[test]
    fn the_gizmo_follows_animation_and_keys_with_autokeying() {
        use grid4d_scene::{Axis, Param};
        let mut h = Harness::new();
        let cube = h.doc.scene.roots()[0];
        let px = Param::Position(Axis::X);
        // Keys at 0 and 10 (x = 0 and 200); frame 10 shows x = 200.
        let data = &mut h.doc.scene.get_mut(cube).unwrap().data;
        data.record([px], 0.0, 0.0);
        data.set_value_at(px, 200.0, 10.0, true);
        h.doc.time.set_frame(10);
        h.frame(vec![]);
        let geo = GizmoGeometry::new(
            &h.doc.scene,
            None,
            None,
            &h.editor,
            &h.viewport.camera,
            h.viewport.view_rect,
            10.0,
        )
        .unwrap();
        assert!(
            (geo.origin.x - 200.0).abs() < 1e-3,
            "on the animated object: {}",
            geo.origin
        );

        h.drag_handle(0, 4);
        let data = &h.doc.scene.get(cube).unwrap().data;
        let moved = data.value_at(px, 10.0);
        assert!(moved > 201.0, "moved along X: {moved}");
        assert_eq!(data.key_state(px, 10.0), grid4d_scene::KeyState::Changed { key: true });
        assert_eq!(
            data.tracks[0].curve.key_at(10.0).unwrap().value,
            200.0,
            "the key is unchanged"
        );

        h.editor.commands.push(EditorCommand::Undo);
        h.editor.animation.autokey = true;
        h.frame(vec![]);
        h.drag_handle(0, 4);
        let data = &h.doc.scene.get(cube).unwrap().data;
        assert!(
            data.tracks[0].curve.key_at(10.0).unwrap().value > 201.0,
            "Autokeying wrote the key"
        );
        assert_eq!(data.unkeyed, None);
        assert_eq!(data.tracks.len(), 1, "unchanged parameters get no keys");
    }

    #[test]
    fn soft_selection_drags_the_points_around_the_selection_by_their_weight() {
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Points, Tool::Move);
        h.select(cube, Component::Point, vec![0]);
        let before = h.mesh(cube);
        let points = before.mesh().points().to_vec();
        let edge = points
            .iter()
            .map(|p| p.distance(points[0]))
            .filter(|&d| d > 1e-3)
            .fold(f32::INFINITY, f32::min);
        // Reaching the three neighbours along the cube's edges, not beyond.
        h.editor.transform_settings.soft = SoftSelection {
            enabled: true,
            radius: edge * 1.2,
            ..SoftSelection::default()
        };
        h.frame(vec![]);
        // The ramp's weights (drawn with the GPU, which the harness lacks).
        let mut soft = SoftView::default();
        let target = Some((cube, Component::Point));
        assert!(soft.refresh(&h.viewport.evaluated, target, h.editor.transform_settings.soft));
        assert!(
            soft.weights.iter().filter(|&&w| w > 0.0 && w < 1.0).count() == 3,
            "three neighbours"
        );
        let generation = soft.generation;
        assert!(soft.refresh(&h.viewport.evaluated, target, h.editor.transform_settings.soft));
        assert_eq!(soft.generation, generation, "unchanged: not computed again");
        let steps = h.editor.history.undo_len();
        h.drag_handle(0, 4);
        let after = h.mesh(cube);
        let moved: Vec<f32> = (0..points.len())
            .map(|p| after.mesh().points()[p].x - points[p].x)
            .collect();
        let full = moved[0];
        assert!(full > 1.0, "the selected point moves the whole way: {full}");
        for (p, &m) in moved.iter().enumerate().skip(1) {
            let d = points[p].distance(points[0]);
            if d < edge * 1.01 {
                assert!(m > 0.0 && m < full, "a neighbour follows part of the way: {m}");
            } else {
                assert_eq!(m, 0.0, "beyond the radius nothing moves");
            }
        }
        assert_eq!(h.editor.history.undo_len(), steps + 1, "one undo step");
        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        assert_eq!(h.mesh(cube).mesh().points(), &points[..], "undo restores every point");
    }

    #[test]
    fn slide_moves_a_point_along_one_of_its_edges() {
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Points, Tool::Slide);
        h.select(cube, Component::Point, vec![0]);
        let before = h.mesh(cube);
        let steps = h.editor.history.undo_len();
        let centre = h.viewport.view_rect.center();
        h.drag(centre, centre + vec2(30.0, 0.0));
        let after = h.mesh(cube);
        let (old, new) = (before.mesh().points()[0], after.mesh().points()[0]);
        assert!(new.distance(old) > 1.0, "the point slid");
        let topology = before.topology();
        let along_an_edge = topology.point_edges(0).iter().any(|&e| {
            let [a, b] = topology.edges()[e as usize];
            let other = before.mesh().points()[if a == 0 { b } else { a } as usize];
            let (edge, moved) = (other - old, new - old);
            edge.cross(moved).length() < 1e-2 * edge.length() * moved.length() + 1e-4
                && moved.length() <= edge.length() + 1e-3
        });
        assert!(along_an_edge, "on one of its edges, not beyond the neighbour");
        assert_eq!(after.mesh().points()[1..], before.mesh().points()[1..]);
        assert_eq!(h.editor.history.undo_len(), steps + 1);
        assert_eq!(h.editor.history.undo_label(), Some("Slide"));
    }

    #[test]
    fn the_polygon_pen_closes_a_polygon_on_its_first_point() {
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Polygons, Tool::PolygonPen);
        let faces = h.mesh(cube).mesh().face_count();
        let steps = h.editor.history.undo_len();
        // Four clicks in the empty view around the cube, then the first again.
        let rect = h.viewport.view_rect;
        let c = rect.left_top() + vec2(rect.width() * 0.1, rect.height() * 0.1);
        let corners = [c, c + vec2(60.0, 0.0), c + vec2(60.0, 50.0), c + vec2(0.0, 50.0)];
        let click = |h: &mut Harness, at: Pos2| {
            h.frame(vec![Event::PointerMoved(at), Harness::button(at, true)]);
            h.frame(vec![Harness::button(at, false)]);
        };
        for &at in &corners {
            click(&mut h, at);
        }
        assert_eq!(h.viewport.polygon_pen.corners.len(), 4);
        // Backspace drops the last corner; a click puts it back.
        h.frame(vec![Event::Key {
            key: egui::Key::Backspace,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert_eq!(h.viewport.polygon_pen.corners.len(), 3);
        click(&mut h, corners[3]);
        click(&mut h, corners[0]);
        h.frame(vec![]);
        let after = h.mesh(cube);
        assert_eq!(after.mesh().face_count(), faces + 1, "one new polygon");
        assert_eq!(after.mesh().face(faces).len(), 4, "a quad");
        assert_eq!(h.editor.history.undo_len(), steps + 1, "one undo step");
        assert_eq!(h.editor.history.undo_label(), Some("Polygon Pen"));
        assert!(h.viewport.polygon_pen.corners.is_empty());
    }

    #[test]
    fn scaling_a_polygon_spreads_its_points_around_its_centre() {
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Polygons, Tool::Scale);
        let before = h.mesh(cube);
        let top = (0..before.mesh().face_count())
            .find(|&f| before.mesh().face_normal(f).abs_diff_eq(Vec3::Y, 1e-5))
            .unwrap();
        h.select(cube, Component::Polygon, vec![u32::try_from(top).unwrap()]);
        h.drag_handle(0, 3);
        let after = h.mesh(cube);
        let (old_centre, new_centre) = (before.mesh().face_center(top), after.mesh().face_center(top));
        assert!(new_centre.abs_diff_eq(old_centre, 1e-3), "the pivot stays put");
        let width = |m: &grid4d_scene::MeshHandle| {
            let xs = m.mesh().face(top).iter().map(|&p| m.mesh().points()[p as usize].x);
            xs.clone().fold(f32::NEG_INFINITY, f32::max) - xs.fold(f32::INFINITY, f32::min)
        };
        assert!(
            width(&after) > width(&before) * 1.2,
            "{} -> {}",
            width(&before),
            width(&after)
        );
        assert_eq!(h.editor.history.undo_label(), Some("Scale Polygons"));
    }

    #[test]
    fn moving_points_under_point_offsets_writes_offsets() {
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Points, Tool::Move);
        let offsets = h
            .doc
            .scene
            .insert_child(
                cube,
                grid4d_scene::Node::new("Point Offsets", ObjectKindTag::PointOffsets.default_kind()),
            )
            .unwrap();
        h.frame(vec![]);
        let before = h.mesh(cube);
        h.select(cube, Component::Point, vec![0]);
        h.drag_handle(0, 4);
        let after = h.mesh(cube);
        assert_eq!(after.mesh().points(), before.mesh().points(), "the mesh is untouched");
        let read = |h: &Harness| {
            let ObjectKind::PointOffsets(settings) = &h.doc.scene.get(offsets).unwrap().data.kind else {
                panic!("Point Offsets")
            };
            settings.offsets.to_vec()
        };
        let written = read(&h);
        assert!(written[0].length() > 1.0, "{:?}", written.first());
        assert!(
            written.iter().skip(1).all(|o| *o == Vec3::ZERO),
            "only the selected point"
        );
        // The shown (deformed) point moved with it.
        let shown = h.viewport.evaluated.deformed(cube).unwrap().mesh().points()[0];
        assert!(shown.distance(before.mesh().points()[0] + written[0]) < 1e-3);
        // One undo step, on the deformer.
        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        assert!(read(&h).is_empty(), "undone");
    }

    #[test]
    fn tweak_moves_the_point_under_the_cursor_without_selecting_it() {
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Points, Tool::Move);
        h.editor.transform_settings.tweak = true;
        let before = h.mesh(cube);
        let world = h.doc.scene.world_matrix(cube);
        let eye = h.viewport.camera.eye();
        let (nearest, position) = before
            .mesh()
            .points()
            .iter()
            .map(|&p| world.transform_point3(p))
            .enumerate()
            .min_by(|a, b| a.1.distance(eye).total_cmp(&b.1.distance(eye)))
            .unwrap();
        let rect = h.viewport.view_rect;
        let view_proj = h.viewport.camera.view_projection(rect.aspect_ratio());
        let at = project(&view_proj, rect, position).unwrap();
        h.drag(at, at + vec2(40.0, 0.0));
        let after = h.mesh(cube);
        assert!(after.mesh().points()[nearest].distance(before.mesh().points()[nearest]) > 1.0);
        assert_eq!(
            after
                .mesh()
                .points()
                .iter()
                .filter(|p| !before.mesh().points().contains(p))
                .count(),
            1
        );
        assert!(
            h.selected(cube, Component::Point).is_empty(),
            "the selection is left alone"
        );
        assert_eq!(h.editor.history.undo_label(), Some("Move Points"));
    }

    /// Snap targets: only `kinds`.
    fn snap_only(kinds: &[grid4d_render::SnapKind]) -> grid4d_render::SnapTargets {
        let mut targets = grid4d_render::SnapTargets::default();
        for kind in grid4d_render::SnapKind::ALL {
            *targets.flag_mut(kind) = kinds.contains(&kind);
        }
        targets
    }

    /// Drags the active object's X handle in 3-point steps; the X position after each.
    fn drag_x_in_small_steps(h: &mut Harness, frames: usize) -> Vec<(f32, Option<grid4d_render::SnapKind>)> {
        h.frame(vec![]);
        let geo = GizmoGeometry::new(
            &h.doc.scene,
            None,
            None,
            &h.editor,
            &h.viewport.camera,
            h.viewport.view_rect,
            0.0,
        )
        .unwrap();
        let (start, dir) = geo.handle_for_test(0).unwrap();
        let cube = h.editor.selection.active().unwrap();
        h.frame(vec![Event::PointerMoved(start)]);
        h.frame(vec![Harness::button(start, true)]);
        let mut pointer = start;
        let mut xs = Vec::new();
        for _ in 0..frames {
            pointer += dir * 3.0;
            h.frame(vec![Event::PointerMoved(pointer)]);
            xs.push((h.position(cube).x, h.viewport.snap_hit.map(|hit| hit.kind)));
        }
        h.frame(vec![Harness::button(pointer, false)]);
        h.frame(vec![]);
        xs
    }

    #[test]
    fn a_snapping_move_lines_the_axis_up_with_a_target_along_the_handle() {
        use grid4d_render::SnapKind;
        let target = |h: &mut Harness| {
            // A Null on the cube's X line (the cube's axis is at y = 100).
            let null = grid4d_scene::Node::new("Target", ObjectKind::Null).with_position(Vec3::new(400.0, 100.0, 0.0));
            h.doc.scene.insert(null);
        };
        let mut h = Harness::new();
        target(&mut h);
        h.editor.snap.enabled = true;
        h.editor.snap.targets = snap_only(&[SnapKind::Axis]);
        let xs = drag_x_in_small_steps(&mut h, 150);
        let stuck: Vec<_> = xs.iter().filter(|(x, _)| (x - 400.0).abs() < 1e-3).collect();
        assert!(stuck.len() >= 3, "held at the target for a few frames: {xs:?}");
        assert!(stuck.iter().all(|(_, kind)| *kind == Some(SnapKind::Axis)), "and shown");
        assert!(xs.last().unwrap().0 > 410.0, "then let go: {xs:?}");
        assert_eq!(h.editor.history.undo_len(), 1, "one undo step");
        assert_eq!(h.viewport.snap_hit, None, "nothing shown after the drag");

        let mut free = Harness::new();
        target(&mut free);
        let xs = drag_x_in_small_steps(&mut free, 150);
        // (The first frames are below egui's drag threshold.)
        let moving: Vec<f32> = xs.iter().map(|&(x, _)| x).skip_while(|&x| x == 0.0).collect();
        assert!(
            moving.windows(2).all(|w| w[1] > w[0]),
            "without snapping it never sticks: {xs:?}"
        );
        assert!(xs.iter().all(|(_, kind)| kind.is_none()));
    }

    #[test]
    fn tweak_snaps_a_point_onto_another_point_in_3d_or_on_screen_in_2d() {
        use grid4d_render::SnapKind;
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Points, Tool::Move);
        h.editor.transform_settings.tweak = true;
        h.editor.snap.enabled = true;
        h.editor.snap.targets = snap_only(&[SnapKind::Vertex]);
        let before = h.mesh(cube);
        let world = h.doc.scene.world_matrix(cube);
        let index_of = |p: Vec3| {
            before
                .mesh()
                .points()
                .iter()
                .position(|&q| world.transform_point3(q).abs_diff_eq(p, 1e-3))
                .unwrap()
        };
        // The cube spans y 0..200: the corner nearest the camera, and the one behind it.
        let (a, b) = (Vec3::new(100.0, 200.0, 100.0), Vec3::new(100.0, 200.0, -100.0));
        let (ia, ib) = (index_of(a), index_of(b));
        let rect = h.viewport.view_rect;
        let view_proj = h.viewport.camera.view_projection(rect.aspect_ratio());
        let (from, to) = (
            project(&view_proj, rect, a).unwrap(),
            project(&view_proj, rect, b).unwrap(),
        );

        let drag = |h: &mut Harness| {
            h.frame(vec![Event::PointerMoved(from)]);
            h.frame(vec![Harness::button(from, true)]);
            for step in 1..=4u8 {
                let at = from + (to + vec2(2.0, 1.0) - from) * f32::from(step) / 4.0;
                h.frame(vec![Event::PointerMoved(at)]);
            }
            let shown = h.viewport.snap_hit.map(|hit| hit.kind);
            h.frame(vec![Harness::button(to + vec2(2.0, 1.0), false)]);
            h.frame(vec![]);
            shown
        };
        assert_eq!(
            drag(&mut h),
            Some(SnapKind::Vertex),
            "the target is shown while dragging"
        );
        let after = h.mesh(cube);
        assert!(
            after.mesh().points()[ia].abs_diff_eq(before.mesh().points()[ib], 1e-3),
            "onto the other point: {}",
            after.mesh().points()[ia]
        );
        assert_eq!(h.editor.history.undo_label(), Some("Move Points"));

        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        h.editor.snap.kind = crate::SnapType::TwoD;
        drag(&mut h);
        let moved = world.transform_point3(h.mesh(cube).mesh().points()[ia]);
        assert!(
            project(&view_proj, rect, moved).unwrap().distance(to) < 0.1,
            "lined up on screen"
        );
        assert!(moved.distance(b) > 10.0, "but at its own depth: {moved}");
    }

    #[test]
    fn an_extrude_drag_is_one_undo_step_and_esc_cancels_one() {
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Polygons, Tool::Extrude);
        let before = h.mesh(cube);
        let top = (0..before.mesh().face_count())
            .find(|&f| before.mesh().face_normal(f).abs_diff_eq(Vec3::Y, 1e-5))
            .unwrap();
        h.select(cube, Component::Polygon, vec![u32::try_from(top).unwrap()]);
        let steps = h.editor.history.undo_len();
        let centre = h.viewport.view_rect.center();

        h.drag(centre, centre + vec2(60.0, 0.0));
        let after = h.mesh(cube);
        assert_eq!(after.mesh().face_count(), 6 + 4, "the top face extruded");
        assert!(
            after.mesh().face_center(top).y > before.mesh().face_center(top).y + 1.0,
            "dragging right extrudes outwards"
        );
        assert_eq!(
            h.selected(cube, Component::Polygon),
            [top],
            "the moved face stays selected"
        );
        assert_eq!(h.editor.history.undo_len(), steps + 1);
        assert_eq!(h.editor.history.undo_label(), Some("Extrude"));
        let offset = h.editor.modeling_settings.extrude.offset;
        assert!(offset > 1.0, "the dragged offset is kept: {offset}");

        // Esc mid-drag restores the mesh and records nothing.
        let to = centre + vec2(40.0, 0.0);
        h.frame(vec![Event::PointerMoved(centre)]);
        h.frame(vec![Harness::button(centre, true)]);
        h.frame(vec![Event::PointerMoved(to)]);
        assert_ne!(h.mesh(cube).id(), after.id(), "live while dragging");
        h.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        h.frame(vec![Harness::button(to, false)]);
        h.frame(vec![]);
        assert_eq!(h.mesh(cube).id(), after.id(), "Esc restores");
        assert_eq!(h.editor.history.undo_len(), steps + 1);

        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        assert_eq!(h.mesh(cube).id(), before.id(), "undo brings the cube back");
    }

    #[test]
    fn inset_needs_polygons_mode_and_a_click_still_selects() {
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Edges, Tool::Inset);
        let before = h.mesh(cube);
        let centre = h.viewport.view_rect.center();
        h.drag(centre, centre + vec2(60.0, 0.0));
        assert_eq!(h.mesh(cube).id(), before.id(), "Inset does nothing in Edges mode");

        h.editor.mode = EditMode::Polygons;
        h.frame(vec![]);
        h.drag(centre, centre + vec2(30.0, 0.0));
        assert_eq!(
            h.mesh(cube).mesh().face_count(),
            6 + 6 * 4,
            "nothing selected: every polygon"
        );
        assert_eq!(h.editor.history.undo_label(), Some("Inset"));
    }

    #[test]
    fn a_loop_cut_click_cuts_where_the_cursor_is() {
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Edges, Tool::LoopCut);
        let before = h.mesh(cube);
        // The middle of a vertical edge facing the camera, on screen.
        let world = h.doc.scene.world_matrix(cube);
        let eye = h.viewport.camera.eye();
        let topology = before.topology();
        let points = before.mesh().points();
        let vertical = (0..topology.edge_count())
            .filter(|&e| {
                let [a, b] = topology.edges()[e];
                let (pa, pb) = (points[a as usize], points[b as usize]);
                (pa.x - pb.x).abs() < 1e-3 && (pa.z - pb.z).abs() < 1e-3
            })
            .min_by(|&e, &f| {
                let middle = |e: usize| {
                    let [a, b] = topology.edges()[e];
                    world.transform_point3((points[a as usize] + points[b as usize]) * 0.5)
                };
                middle(e).distance(eye).total_cmp(&middle(f).distance(eye))
            })
            .unwrap();
        let [a, b] = topology.edges()[vertical];
        let middle = world.transform_point3((points[a as usize] + points[b as usize]) * 0.5);
        let rect = h.viewport.view_rect;
        let at = project(&h.viewport.camera.view_projection(rect.aspect_ratio()), rect, middle).unwrap();

        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![]);
        let preview = h.viewport.loop_preview.as_ref().expect("a preview of the loop");
        assert_eq!(preview.segments.len(), 4, "round the four sides");
        h.frame(vec![Harness::button(at, true)]);
        h.frame(vec![Harness::button(at, false)]);
        h.frame(vec![]);
        let after = h.mesh(cube);
        assert_eq!((after.mesh().point_count(), after.mesh().face_count()), (12, 10));
        assert_eq!(h.editor.history.undo_label(), Some("Loop Cut"));
        let offset = h.editor.modeling_settings.loop_cut.offset;
        assert!((offset - 0.5).abs() < 0.05, "clicked in the middle: {offset}");

        // A click with no hover before it (move, press and release in one frame).
        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![Event::PointerGone]);
        h.frame(vec![]);
        h.frame(vec![
            Event::PointerMoved(at),
            Harness::button(at, true),
            Harness::button(at, false),
            Event::PointerGone,
        ]);
        h.frame(vec![]);
        assert_eq!(
            h.mesh(cube).mesh().face_count(),
            10,
            "cut in one frame, even if the pointer left right after"
        );
    }

    /// Phase 4's acceptance (`docs/IMPLEMENTATION_PLAN.md`): a box modelled with
    /// the tools — extrude, loop cut, bevel, Subdivision Surface — each step undone
    /// and redone, then saved and reloaded.
    #[test]
    fn phase_4_acceptance_model_undo_redo_save_and_reload() {
        let mut h = Harness::new();
        let state = |h: &Harness, cube: NodeId| {
            let node = h.doc.scene.get(cube).unwrap();
            let faces = match &node.data.kind {
                ObjectKind::Polygon { mesh, .. } => mesh.mesh().face_count(),
                _ => 0,
            };
            let parent = node
                .parent()
                .and_then(|p| h.doc.scene.get(p))
                .map(|n| n.data.kind.tag());
            (faces, parent)
        };
        // 1. The box, made editable.
        let cube = h.edit("Cube", EditMode::Polygons, Tool::Extrude);
        let mut states = vec![state(&h, cube)];
        assert_eq!(states[0].0, 6);

        // 2. Extrude the top polygon (Apply).
        let mesh = h.mesh(cube);
        let top = (0..mesh.mesh().face_count())
            .find(|&f| mesh.mesh().face_normal(f).abs_diff_eq(Vec3::Y, 1e-4))
            .unwrap();
        h.select(cube, Component::Polygon, vec![u32::try_from(top).unwrap()]);
        h.editor.modeling_settings.extrude.offset = 100.0;
        h.editor.commands.push(EditorCommand::ApplyMeshTool);
        h.frame(vec![]);
        states.push(state(&h, cube));
        assert_eq!(states[1].0, 10, "four new walls");

        // 3. A loop cut around the box: click the middle of the nearest vertical edge.
        h.editor.mode = EditMode::Edges;
        h.editor.tool = Tool::LoopCut;
        h.frame(vec![]);
        let mesh = h.mesh(cube);
        let world = h.doc.scene.world_matrix(cube);
        let eye = h.viewport.camera.eye();
        let topology = mesh.topology();
        let points = mesh.mesh().points();
        let middle = |e: usize| {
            let [a, b] = topology.edges()[e];
            world.transform_point3((points[a as usize] + points[b as usize]) * 0.5)
        };
        let vertical = (0..topology.edge_count())
            .filter(|&e| {
                let [a, b] = topology.edges()[e];
                let (pa, pb) = (points[a as usize], points[b as usize]);
                (pa.x - pb.x).abs() < 1e-3 && (pa.z - pb.z).abs() < 1e-3
            })
            .min_by(|&e, &f| middle(e).distance(eye).total_cmp(&middle(f).distance(eye)))
            .unwrap();
        let rect = h.viewport.view_rect;
        let at = project(
            &h.viewport.camera.view_projection(rect.aspect_ratio()),
            rect,
            middle(vertical),
        )
        .unwrap();
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![]);
        h.frame(vec![Harness::button(at, true)]);
        h.frame(vec![Harness::button(at, false)]);
        h.frame(vec![Event::PointerGone]);
        states.push(state(&h, cube));
        assert_eq!(states[2].0, 14, "the cut adds a ring of four polygons");

        // 4. Bevel one edge (Apply).
        h.editor.tool = Tool::Bevel;
        h.select(cube, Component::Edge, vec![0]);
        h.editor.commands.push(EditorCommand::ApplyMeshTool);
        h.frame(vec![]);
        states.push(state(&h, cube));
        assert!(states[3].0 > states[2].0, "bevelled: {states:?}");

        // 5. Smooth it: Alt-create a Subdivision Surface around it.
        h.editor.mode = EditMode::Model;
        h.editor.selection.set_single(cube);
        h.editor
            .commands
            .push(EditorCommand::WrapInGenerator(ObjectKindTag::SubdivisionSurface));
        h.frame(vec![]);
        states.push(state(&h, cube));
        assert_eq!(states[4].1, Some(ObjectKindTag::SubdivisionSurface));
        assert_eq!(
            h.editor.history.undo_len(),
            7,
            "one step per tool, plus the two selections"
        );

        // Every step undoes and redoes exactly (selection steps change no geometry).
        let final_mesh = h.mesh(cube);
        let step = |h: &mut Harness, command: EditorCommand, to: (usize, Option<ObjectKindTag>)| {
            for _ in 0..2 {
                h.editor.commands.push(command.clone());
                h.frame(vec![]);
                if state(h, cube) == to {
                    return;
                }
            }
            panic!("{command:?} did not reach {to:?}: {:?}", state(h, cube));
        };
        for expected in states.iter().rev().skip(1) {
            step(&mut h, EditorCommand::Undo, *expected);
        }
        step(&mut h, EditorCommand::Undo, (0, None));
        assert!(!h.editor.history.can_undo(), "back to the parametric cube");
        for expected in &states {
            step(&mut h, EditorCommand::Redo, *expected);
        }
        assert!(!h.editor.history.can_redo());
        assert_eq!(h.mesh(cube).mesh(), final_mesh.mesh());

        // Saved and reloaded: the same mesh under the same generator.
        let loaded = grid4d_io::from_bytes(&grid4d_io::to_bytes(&h.doc).unwrap()).unwrap();
        let (id, node) = loaded.scene.iter().find(|(_, n)| n.data.name == "Cube").unwrap();
        let ObjectKind::Polygon { mesh, .. } = &node.data.kind else {
            panic!("not a polygon object after loading")
        };
        assert_eq!(mesh.mesh(), final_mesh.mesh());
        let parent = loaded
            .scene
            .get(id)
            .and_then(|n| n.parent())
            .and_then(|p| loaded.scene.get(p));
        assert_eq!(
            parent.map(|n| n.data.kind.tag()),
            Some(ObjectKindTag::SubdivisionSurface)
        );
    }

    fn camera_id(h: &Harness) -> NodeId {
        h.doc.scene.iter().find(|(_, n)| n.data.name == "Camera").unwrap().0
    }

    /// Orbits with Alt + left drag across the view.
    fn orbit(h: &mut Harness) {
        let rect = h.viewport.view_rect;
        let (from, to) = (rect.center(), rect.center() + vec2(80.0, 30.0));
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::ALT,
        };
        h.frame(vec![Event::ModifiersChanged(Modifiers::ALT), Event::PointerMoved(from)]);
        h.frame(vec![press(from, true)]);
        for k in 1..=6 {
            h.frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / 6.0))]);
        }
        h.frame(vec![press(to, false)]);
        h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        h.frame(vec![]);
    }

    #[test]
    fn the_view_looks_through_a_linked_camera_and_navigation_moves_it() {
        let mut h = Harness::new();
        let camera = camera_id(&h);
        let editor_view = h.viewport.camera;
        h.editor.view_camera = Some(camera);
        h.frame(vec![]);
        let world = h.doc.scene.world_matrix(camera);
        let view = h.viewport.camera;
        assert!(view.eye().abs_diff_eq(world.w_axis.truncate(), 1e-2), "at the camera");
        let forward = world.transform_vector3(Vec3::NEG_Z).normalize();
        assert!(view.forward().abs_diff_eq(forward, 1e-4), "along its −Z");
        assert!((view.fov_y - 40f32.to_radians()).abs() < 1e-5, "its field of view");

        let before = h.doc.scene.get(camera).unwrap().data.clone();
        let steps = h.editor.history.undo_len();
        orbit(&mut h);
        let after = h.doc.scene.get(camera).unwrap().data.transform;
        assert_ne!(after, before.transform, "orbiting moved the camera object");
        assert!(
            h.viewport
                .camera
                .eye()
                .abs_diff_eq(h.doc.scene.world_matrix(camera).w_axis.truncate(), 1e-2),
            "and the view stays on it"
        );
        assert_eq!(h.editor.history.undo_len(), steps + 1, "one step per gesture");
        assert_eq!(h.editor.history.undo_label(), Some("Move Camera"));

        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        h.frame(vec![]);
        assert_eq!(h.doc.scene.get(camera).unwrap().data, before);
        assert!(
            h.viewport.camera.eye().abs_diff_eq(view.eye(), 1e-2),
            "the view follows the undo"
        );

        // Framing moves the camera too.
        h.editor.commands.push(EditorCommand::FrameScene);
        h.frame(vec![]);
        h.frame(vec![]);
        assert_ne!(h.doc.scene.get(camera).unwrap().data.transform, before.transform);
        assert_eq!(h.editor.history.undo_label(), Some("Move Camera"));

        // Back to the default camera: the editor view as it was.
        h.editor.view_camera = None;
        h.frame(vec![]);
        assert_eq!(h.viewport.camera, editor_view);
    }

    #[test]
    fn an_animated_camera_is_followed_and_autokeying_keys_it() {
        use grid4d_scene::{Axis, Param};
        let mut h = Harness::new();
        let camera = camera_id(&h);
        let px = Param::Position(Axis::X);
        let data = &mut h.doc.scene.get_mut(camera).unwrap().data;
        data.record([px], 0.0, 0.0);
        data.set_value_at(px, 500.0, 10.0, true);
        h.editor.view_camera = Some(camera);
        h.doc.time.set_frame(10);
        h.frame(vec![]);
        assert!(
            (h.viewport.camera.eye().x - 500.0).abs() < 1e-2,
            "at its frame-10 place"
        );

        h.editor.animation.autokey = true;
        orbit(&mut h);
        let data = &h.doc.scene.get(camera).unwrap().data;
        let key = data
            .tracks
            .iter()
            .find(|t| t.param == px)
            .unwrap()
            .curve
            .key_at(10.0)
            .unwrap();
        assert!(
            (key.value - 500.0).abs() > 1.0,
            "the key moved with the view: {}",
            key.value
        );
        assert!(
            data.tracks.iter().any(|t| t.param == px),
            "Autokeying writes keys for animated channels"
        );
    }

    #[test]
    fn a_protected_camera_holds_the_view() {
        let mut h = Harness::new();
        let camera = camera_id(&h);
        h.doc
            .scene
            .get_mut(camera)
            .unwrap()
            .data
            .tags
            .push(grid4d_scene::TagKind::Protection.default_tag());
        h.editor.view_camera = Some(camera);
        h.frame(vec![]);
        let (before, view) = (h.doc.scene.get(camera).unwrap().data.clone(), h.viewport.camera);
        let steps = h.editor.history.undo_len();
        orbit(&mut h);
        assert_eq!(h.doc.scene.get(camera).unwrap().data, before);
        assert_eq!(h.editor.history.undo_len(), steps, "nothing recorded");
        assert!(
            h.viewport.camera.eye().abs_diff_eq(view.eye(), 1e-3),
            "the view snaps back"
        );
    }

    #[test]
    fn any_object_can_be_the_view_and_deleting_it_unlinks() {
        let mut h = Harness::new();
        let light = h.doc.scene.iter().find(|(_, n)| n.data.name == "Light").unwrap().0;
        let fov = h.viewport.camera.fov_y;
        let editor_view = h.viewport.camera;
        h.editor.view_camera = Some(light);
        h.frame(vec![]);
        let at = h.doc.scene.world_matrix(light).w_axis.truncate();
        assert!(h.viewport.camera.eye().abs_diff_eq(at, 1e-2));
        assert_eq!(
            h.viewport.camera.fov_y, fov,
            "not a camera: the view's own field of view"
        );
        h.editor.selection.set_single(light);
        h.editor.commands.push(EditorCommand::DeleteSelected);
        h.frame(vec![]);
        h.frame(vec![]);
        assert_eq!(h.editor.view_camera, None);
        assert_eq!(h.viewport.camera, editor_view, "the editor view returns");
    }

    #[test]
    fn four_views_each_keep_their_camera_and_a_press_activates_one() {
        let mut h = Harness::new();
        let perspective = h.viewport.camera;
        h.editor.commands.push(EditorCommand::ShowView(None));
        h.frame(vec![]);
        h.frame(vec![]);
        assert_eq!(h.viewport.layout(), (Arrangement::Four, None));
        let first = h.viewport.view_rect;
        assert!(first.width() < 520.0 && first.height() < 360.0, "a quarter: {first:?}");

        // A click in the bottom-right quarter: View 4, Front, becomes active.
        let corner = pos2(first.right() + 300.0, first.bottom() + 200.0);
        h.frame(vec![Event::PointerMoved(corner)]);
        h.frame(vec![Harness::button(corner, true)]);
        h.frame(vec![Harness::button(corner, false)]);
        assert_eq!(h.viewport.view_kind(), ViewKind::Front);
        assert!(h.viewport.camera.is_parallel());
        assert!(h.viewport.camera.forward().abs_diff_eq(Vec3::NEG_Z, 1e-5));

        // In the Top view a click on the cube selects it.
        let top_right = pos2(first.right() + 300.0, first.top() + 100.0);
        h.frame(vec![Event::PointerMoved(top_right)]);
        h.frame(vec![Harness::button(top_right, true)]);
        h.frame(vec![Harness::button(top_right, false)]);
        assert_eq!(h.viewport.view_kind(), ViewKind::Top);
        h.editor.selection.clear();
        for _ in 0..30 {
            h.frame(vec![]); // past the double-click delay
        }
        let cube = h.doc.scene.roots()[0];
        let rect = h.viewport.view_rect;
        let view_proj = h.viewport.camera.view_projection(rect.aspect_ratio());
        let at = project(&view_proj, rect, h.doc.scene.world_matrix(cube).w_axis.truncate()).unwrap();
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![Harness::button(at, true)]);
        h.frame(vec![Harness::button(at, false)]);
        assert_eq!(h.editor.selection.as_slice(), &[cube], "picked from above");

        // Back in View 1: its own camera, untouched.
        h.editor.commands.push(EditorCommand::ShowView(Some(0)));
        h.frame(vec![]);
        h.frame(vec![]);
        assert_eq!(h.viewport.layout(), (Arrangement::Four, Some(0)), "View 1 alone");
        assert_eq!(h.viewport.view_kind(), ViewKind::Perspective);
        assert_eq!(h.viewport.camera, perspective);

        // A middle click (no drag) puts it back among the others.
        let centre = h.viewport.view_rect.center();
        let middle = |pressed| Event::PointerButton {
            pos: centre,
            button: PointerButton::Middle,
            pressed,
            modifiers: Modifiers::NONE,
        };
        h.frame(vec![Event::PointerMoved(centre)]);
        h.frame(vec![middle(true)]);
        h.frame(vec![middle(false)]);
        h.frame(vec![]);
        assert_eq!(h.viewport.layout(), (Arrangement::Four, None));

        // And alone again, then back, each with one middle click.
        for _ in 0..30 {
            h.frame(vec![]); // past the double-click delay
        }
        for solo in [Some(0), None] {
            let at = h.viewport.view_rect.center();
            let click = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Middle,
                pressed,
                modifiers: Modifiers::NONE,
            };
            h.frame(vec![Event::PointerMoved(at), click(true), click(false)]);
            h.frame(vec![]);
            assert_eq!(h.viewport.layout(), (Arrangement::Four, solo));
            for _ in 0..30 {
                h.frame(vec![]);
            }
        }
    }

    #[test]
    fn orthographic_views_pan_instead_of_orbiting() {
        let mut h = Harness::new();
        h.viewport.kind = ViewKind::Right;
        h.viewport.camera = ViewKind::Right.aim(h.viewport.camera);
        h.frame(vec![]);
        let before = h.viewport.camera;
        orbit(&mut h);
        let after = h.viewport.camera;
        assert_eq!(
            (after.yaw, after.pitch),
            (before.yaw, before.pitch),
            "still looking along −X"
        );
        assert_ne!(after.target, before.target, "panned");
    }

    #[test]
    fn each_view_keeps_its_display_mode_and_the_commands_change_the_active_one() {
        let mut h = Harness::new();
        assert_eq!(h.viewport.display(), DisplayMode::default());
        h.editor.commands.push(EditorCommand::ShowView(None));
        h.editor.commands.push(EditorCommand::SetShading(ShadingMode::Lines));
        h.editor
            .commands
            .push(EditorCommand::SetDisplayStyle(DisplayStyle::Box));
        h.frame(vec![]);
        h.frame(vec![]);
        let lines_box = DisplayMode {
            shading: ShadingMode::Lines,
            style: DisplayStyle::Box,
        };
        assert_eq!(h.viewport.display(), lines_box, "View 1 changed");

        // View 4 (Front) is untouched; its own change stays its own.
        h.editor.commands.push(EditorCommand::ShowView(Some(3)));
        h.editor
            .commands
            .push(EditorCommand::SetShading(ShadingMode::HiddenLine));
        h.frame(vec![]);
        h.frame(vec![]);
        assert_eq!(
            h.viewport.display(),
            DisplayMode {
                shading: ShadingMode::HiddenLine,
                style: DisplayStyle::Wireframe,
            }
        );
        h.editor.commands.push(EditorCommand::ShowView(Some(0)));
        h.frame(vec![]);
        h.frame(vec![]);
        assert_eq!(h.viewport.display(), lines_box, "View 1 kept its mode");
    }

    #[test]
    fn a_view_neither_shows_nor_picks_the_types_its_filter_hides() {
        let mut h = Harness::new();
        h.frame(vec![]);
        let cube = h.doc.scene.roots()[0];
        let click_cube = |h: &mut Harness| {
            for _ in 0..30 {
                h.frame(vec![]); // past the double-click delay
            }
            let rect = h.viewport.view_rect;
            let view_proj = h.viewport.camera.view_projection(rect.aspect_ratio());
            let at = project(&view_proj, rect, h.doc.scene.world_matrix(cube).w_axis.truncate()).unwrap();
            h.frame(vec![Event::PointerMoved(at)]);
            h.frame(vec![Harness::button(at, true)]);
            h.frame(vec![Harness::button(at, false)]);
            h.frame(vec![]);
        };
        h.viewport.filter.set(FilterItem::Generator, false);
        h.editor.selection.clear();
        click_cube(&mut h);
        assert!(
            h.editor.selection.is_empty(),
            "primitives are hidden: the click goes through"
        );

        // Another view keeps its own filter.
        h.editor.commands.push(EditorCommand::ShowView(Some(1)));
        h.frame(vec![]);
        assert_eq!(h.viewport.filter, ViewFilter::ALL);
        h.editor.commands.push(EditorCommand::ShowView(Some(0)));
        h.frame(vec![]);
        assert!(!h.viewport.filter.shows(FilterItem::Generator));

        h.viewport.filter = ViewFilter::ALL;
        h.editor.commands.push(EditorCommand::ShowView(None));
        h.editor.commands.push(EditorCommand::ShowView(Some(0)));
        h.frame(vec![]);
        click_cube(&mut h);
        assert_eq!(h.editor.selection.as_slice(), &[cube]);
    }

    #[test]
    fn each_view_keeps_its_own_effects() {
        let mut h = Harness::new();
        h.frame(vec![]);
        h.viewport.effects.shadows = true;
        h.editor.commands.push(EditorCommand::ShowView(Some(1)));
        h.frame(vec![]);
        assert_eq!(h.viewport.effects, ViewEffects::default(), "View 2: off by default");
        h.viewport.effects.ssao = true;
        h.editor.commands.push(EditorCommand::ShowView(Some(0)));
        h.frame(vec![]);
        assert_eq!(
            h.viewport.effects,
            ViewEffects {
                shadows: true,
                ssao: false
            }
        );
    }

    #[test]
    fn a_material_dropped_on_an_object_is_assigned_to_it() {
        let mut h = Harness::new();
        let cube = h.doc.scene.roots()[0];
        let material = h.doc.scene.materials_mut().insert(grid4d_scene::Material::new("Mat"));
        h.frame(vec![]);
        let world = h.doc.scene.world_matrix(cube);
        let rect = h.viewport.view_rect;
        let view_proj = h.viewport.camera.view_projection(rect.aspect_ratio());
        let centre = project(&view_proj, rect, world.transform_point3(Vec3::ZERO)).unwrap();
        // As the Material Manager leaves it: a drag in progress, released over the cube.
        h.editor.materials.drag = Some(crate::MaterialDrag { material });
        h.frame(vec![Event::PointerMoved(centre)]);
        h.frame(vec![Harness::button(centre, false)]);
        let tags = &h.doc.scene.get(cube).unwrap().data.tags;
        assert_eq!(tags.material(), Some(material));
        assert_eq!(h.editor.history.undo_label(), Some("Assign Material"));
    }

    #[test]
    fn a_line_cut_drag_cuts_and_esc_cancels() {
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Polygons, Tool::LineCut);
        let before = h.mesh(cube);
        let world = h.doc.scene.world_matrix(cube);
        let rect = h.viewport.view_rect;
        let view_proj = h.viewport.camera.view_projection(rect.aspect_ratio());
        let centre = project(&view_proj, rect, world.transform_point3(Vec3::ZERO)).unwrap();
        let (from, to) = (centre - vec2(200.0, 0.0), centre + vec2(200.0, 0.0));

        // Esc while drawing: nothing.
        h.frame(vec![Event::PointerMoved(from)]);
        h.frame(vec![Harness::button(from, true)]);
        h.frame(vec![Event::PointerMoved(to)]);
        h.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        h.frame(vec![Harness::button(to, false)]);
        h.frame(vec![]);
        assert_eq!(h.mesh(cube).id(), before.id(), "Esc cancels");

        h.drag(from, to);
        let after = h.mesh(cube);
        assert!(
            after.mesh().face_count() > 6,
            "the visible faces were cut: {}",
            after.mesh().face_count()
        );
        assert_eq!(h.editor.history.undo_label(), Some("Line Cut"));
        assert!(!h.selected(cube, Component::Edge).is_empty(), "the cuts are selected");
    }

    #[test]
    fn bevel_drag_bridge_drag_and_weld_click() {
        // Bevel: drag with one edge selected, like Extrude.
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Edges, Tool::Bevel);
        h.select(cube, Component::Edge, vec![0]);
        let centre = h.viewport.view_rect.center();
        h.drag(centre, centre + vec2(40.0, 0.0));
        assert_eq!(h.mesh(cube).mesh().face_count(), 7);
        assert_eq!(h.editor.history.undo_label(), Some("Bevel"));

        // Bridge: drag from the front face's middle polygon to the top's.
        let mut h = Harness::new();
        let cube = h.doc.scene.iter().find(|(_, n)| n.data.name == "Cube").unwrap().0;
        h.doc.scene.get_mut(cube).unwrap().data.kind = ObjectKind::Cube {
            size: Vec3::splat(200.0),
            segments: [3, 3, 3],
        };
        let cube = h.edit("Cube", EditMode::Polygons, Tool::Bridge);
        let mesh = h.mesh(cube);
        let world = h.doc.scene.world_matrix(cube);
        let rect = h.viewport.view_rect;
        let view_proj = h.viewport.camera.view_projection(rect.aspect_ratio());
        let middle_of = |normal: Vec3| {
            let f = (0..mesh.mesh().face_count())
                .find(|&f| {
                    let c = mesh.mesh().face_center(f) * (Vec3::ONE - normal.abs());
                    mesh.mesh().face_normal(f).abs_diff_eq(normal, 1e-4) && c.length() < 1e-3
                })
                .unwrap();
            project(&view_proj, rect, world.transform_point3(mesh.mesh().face_center(f))).unwrap()
        };
        let (front, top) = (middle_of(Vec3::Z), middle_of(Vec3::Y));
        h.drag(front, top);
        assert_eq!(h.mesh(cube).mesh().face_count(), 54 - 2 + 4);
        assert_eq!(h.editor.history.undo_label(), Some("Bridge"));

        // Weld: select two points, click empty space: they meet in the middle.
        let mut h = Harness::new();
        let cube = h.edit("Cube", EditMode::Points, Tool::Weld);
        let [a, b] = h.mesh(cube).topology().edges()[0];
        h.select(cube, Component::Point, vec![a, b]);
        let corner = h.viewport.view_rect.left_top() + vec2(20.0, 20.0);
        h.frame(vec![Event::PointerMoved(corner)]);
        h.frame(vec![Harness::button(corner, true)]);
        h.frame(vec![Harness::button(corner, false)]);
        h.frame(vec![]);
        assert_eq!(h.mesh(cube).mesh().point_count(), 7);
        assert_eq!(h.editor.history.undo_label(), Some("Weld"));
    }

    #[test]
    fn a_subdivision_surface_is_picked_by_its_result_and_its_cage_is_edited() {
        let mut h = Harness::new();
        let cube = h.editor.selection.active().unwrap();
        h.editor.commands.push(EditorCommand::MakeEditable);
        h.frame(vec![]);
        h.editor
            .commands
            .push(EditorCommand::WrapInGenerator(ObjectKindTag::SubdivisionSurface));
        h.frame(vec![]);
        let sds = h.editor.selection.active().unwrap();
        assert_ne!(sds, cube);

        // Model mode: a click on the smooth surface selects the generator.
        h.editor.selection.clear();
        h.frame(vec![]);
        let rect = h.viewport.view_rect;
        let view_proj = h.viewport.camera.view_projection(rect.aspect_ratio());
        let centre = h.doc.scene.world_matrix(cube).transform_point3(Vec3::ZERO);
        let at = project(&view_proj, rect, centre).unwrap();
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![Harness::button(at, true)]);
        h.frame(vec![Harness::button(at, false)]);
        h.frame(vec![]);
        assert_eq!(h.editor.selection.as_slice(), &[sds]);

        // Points mode on the cage: its corners stay visible outside the smooth surface.
        h.editor.selection.set_single(cube);
        h.editor.mode = EditMode::Points;
        h.frame(vec![]);
        let world = h.doc.scene.world_matrix(cube);
        let eye = h.viewport.camera.eye();
        let (nearest, position) = h
            .mesh(cube)
            .mesh()
            .points()
            .iter()
            .map(|&p| world.transform_point3(p))
            .enumerate()
            .min_by(|a, b| a.1.distance(eye).total_cmp(&b.1.distance(eye)))
            .unwrap();
        let at = project(&view_proj, rect, position).unwrap() + vec2(2.0, 1.0);
        h.frame(vec![Event::PointerMoved(at)]);
        assert_eq!(h.viewport.hover, [ComponentHit::Point(u32::try_from(nearest).unwrap())]);
    }

    #[test]
    fn a_click_without_drag_records_nothing() {
        let mut h = Harness::new();
        h.frame(vec![]);
        let geo = GizmoGeometry::new(
            &h.doc.scene,
            None,
            None,
            &h.editor,
            &h.viewport.camera,
            h.viewport.view_rect,
            0.0,
        )
        .unwrap();
        let (start, _) = geo.handle_for_test(1).unwrap();
        h.frame(vec![Event::PointerMoved(start)]);
        h.frame(vec![Harness::button(start, true)]);
        h.frame(vec![Harness::button(start, false)]);
        h.frame(vec![]);
        assert!(!h.editor.history.can_undo());
    }

    #[test]
    fn the_interactive_render_view_follows_the_view_and_never_goes_blank() {
        let mut h = Harness::new();
        h.doc.render.samples = 2;
        h.frame(Vec::new());
        h.render_view();
        let builds = |h: &Harness| h.editor.renders.view_render().unwrap().picture.builds;
        assert_eq!(builds(&h), 1);
        // Idle frames and selecting change nothing: no new run, and the time it
        // took stands still.
        let took = h.editor.renders.view_render().unwrap().picture.elapsed;
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.editor.selection.clear();
        for _ in 0..3 {
            h.frame(Vec::new());
        }
        let view = h.editor.renders.view_render().unwrap();
        assert!(!view.is_rendering());
        assert_eq!(view.picture.elapsed, took);

        // Moving the camera: the same scene through the new camera, the old
        // picture shown until the first pass is in.
        h.viewport.camera.orbit(0.2, 0.0);
        h.frame(Vec::new());
        let view = h.editor.renders.view_render().expect("it follows");
        assert!(view.is_rendering() && view.picture.has_pixels(), "never blank");
        h.render_view_wait();
        assert_eq!(builds(&h), 1, "a camera move builds nothing");
        assert_eq!(h.editor.renders.view_render().unwrap().key, h.viewport.view_key(&h.doc));

        // An edit, a frame change, the Render Settings: built again.
        let cube = h.doc.scene.roots()[0];
        let mut data = h.doc.scene.get(cube).unwrap().data.clone();
        data.transform.position.x += 50.0;
        h.editor.commands.push(EditorCommand::Edit {
            edit: grid4d_scene::SceneEdit::SetData { id: cube, data },
            label: "Move",
        });
        h.frame(Vec::new());
        h.frame(Vec::new());
        assert!(h.editor.renders.view_render().unwrap().picture.has_pixels());
        h.render_view_wait();
        assert_eq!(builds(&h), 2);
        h.doc.time.set_frame(5);
        h.frame(Vec::new());
        h.render_view_wait();
        h.doc.render.samples = 3;
        h.frame(Vec::new());
        h.render_view_wait();
        assert_eq!(builds(&h), 4);
        assert_eq!(h.editor.renders.view_render().unwrap().picture.samples, 3);

        // Ctrl+R again stops it.
        h.editor.commands.push(EditorCommand::RenderView);
        h.frame(Vec::new());
        assert!(h.editor.renders.view_render().is_none());
    }

    #[test]
    fn the_render_view_goes_away_when_what_it_shows_changes() {
        let mut h = Harness::new();
        // Render › Interactive Render View off: the 1.1 behaviour.
        h.editor.interactive_render_view = false;
        h.doc.render.samples = 1;
        h.frame(Vec::new());
        h.render_view();
        let view = h.editor.renders.view_render().unwrap();
        assert_eq!(
            [view.picture.width, view.picture.height],
            pixel_size(h.viewport.view_rect, 1.0),
            "rendered at the view's size"
        );
        for _ in 0..3 {
            h.frame(Vec::new());
        }
        h.editor.selection.clear();
        h.frame(Vec::new());
        assert!(
            h.editor.renders.view_render().is_some(),
            "idle frames and selecting keep it"
        );

        // A command applies at the end of a frame; the next one notices.
        let gone = |h: &mut Harness, what: &str| {
            h.frame(Vec::new());
            h.frame(Vec::new());
            assert!(h.editor.renders.view_render().is_none(), "{what} clears it");
        };
        h.viewport.camera.orbit(0.2, 0.0);
        gone(&mut h, "moving the camera");

        h.render_view();
        let cube = h.doc.scene.roots()[0];
        let mut data = h.doc.scene.get(cube).unwrap().data.clone();
        data.transform.position.x += 50.0;
        h.editor.commands.push(EditorCommand::Edit {
            edit: grid4d_scene::SceneEdit::SetData { id: cube, data },
            label: "Move",
        });
        gone(&mut h, "an edit");

        h.render_view();
        h.doc.render.samples = 2;
        gone(&mut h, "changing the Render Settings");

        h.render_view();
        h.doc.time.set_frame(5);
        gone(&mut h, "another frame");

        h.render_view();
        h.editor.commands.push(EditorCommand::ShowView(None));
        h.frame(Vec::new());
        gone(&mut h, "four views (another size)");
    }

    #[test]
    fn a_click_near_a_spline_selects_it() {
        let mut h = Harness::new();
        h.editor
            .commands
            .push(EditorCommand::CreateObject(ObjectKindTag::Circle));
        h.frame(Vec::new());
        let circle = h.doc.scene.iter().find(|(_, n)| n.data.name == "Circle").unwrap().0;
        assert!(h.editor.selection.contains(circle), "a new object is selected");
        h.editor.selection.clear();
        h.frame(Vec::new());

        // Project the circle's rightmost point into the view.
        let rect = h.viewport.view_rect;
        let view = h.viewport.screen_view(rect);
        let p = view.view_proj * Vec3::new(200.0, 0.0, 0.0).extend(1.0);
        let ndc = p.truncate().truncate() / p.w;
        let at = Pos2::new(
            rect.left() + (ndc.x * 0.5 + 0.5) * rect.width(),
            rect.top() + (0.5 - ndc.y * 0.5) * rect.height(),
        );
        let click = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        h.frame(vec![Event::PointerMoved(at), click(true)]);
        h.frame(vec![click(false)]);
        assert!(h.editor.selection.contains(circle), "picked by its line");
    }

    /// A Circle made editable, in Points mode, its id; and the screen position
    /// of a point of it (object space, the circle at the origin).
    fn editable_circle(h: &mut Harness) -> NodeId {
        h.editor
            .commands
            .push(EditorCommand::CreateObject(ObjectKindTag::Circle));
        h.frame(Vec::new());
        h.editor.commands.push(EditorCommand::MakeEditable);
        h.frame(Vec::new());
        h.editor.mode = EditMode::Points;
        h.frame(Vec::new());
        h.editor.selection.active().unwrap()
    }

    fn on_screen(h: &Harness, point: Vec3) -> Pos2 {
        let rect = h.viewport.view_rect;
        project(&h.viewport.camera.view_projection(rect.aspect_ratio()), rect, point).unwrap()
    }

    fn spline_state(h: &Harness, id: NodeId) -> (grid4d_geom::spline::Spline, Vec<usize>) {
        let ObjectKind::Spline { spline, components, .. } = &h.doc.scene.get(id).unwrap().data.kind else {
            panic!("an editable spline");
        };
        (spline.spline().clone(), components.selected().points.iter().collect())
    }

    #[test]
    fn spline_points_are_clicked_framed_and_their_handles_dragged() {
        let mut h = Harness::new();
        let id = editable_circle(&mut h);
        let (right, top) = (
            on_screen(&h, Vec3::new(200.0, 0.0, 0.0)),
            on_screen(&h, Vec3::new(0.0, 200.0, 0.0)),
        );

        // A click selects the point under the cursor.
        h.frame(vec![Event::PointerMoved(right), Harness::button(right, true)]);
        h.frame(vec![Harness::button(right, false)]);
        h.frame(Vec::new());
        assert_eq!(spline_state(&h, id).1, [0]);

        // A rectangle frame takes the points inside it.
        h.editor.tool = Tool::RectangleSelection;
        let (min, max) = (right.min(top) - Vec2::splat(12.0), right.max(top) + Vec2::splat(12.0));
        h.drag(min, max);
        assert_eq!(spline_state(&h, id).1, [0, 1]);

        // Back to point 0 alone; drag its lower (incoming) handle to the right.
        h.editor.tool = Tool::Move;
        h.frame(vec![Event::PointerMoved(right), Harness::button(right, true)]);
        h.frame(vec![Harness::button(right, false)]);
        h.frame(Vec::new());
        assert_eq!(spline_state(&h, id).1, [0]);
        let [left, outgoing] = spline_state(&h, id).0.tangents[0];
        let handle = on_screen(&h, Vec3::new(200.0, 0.0, 0.0) + left);
        h.drag(handle, handle + Vec2::new(60.0, 0.0));
        let [moved_left, moved_right] = spline_state(&h, id).0.tangents[0];
        assert!(moved_left.x > 1.0, "the dragged handle followed: {moved_left}");
        assert!(
            (moved_right.length() - outgoing.length()).abs() < 1e-3,
            "the other keeps its length"
        );
        assert!(
            moved_right.normalize().dot(-moved_left.normalize()) > 0.9999,
            "and stays in line"
        );
        assert_eq!(h.editor.history.undo_label(), Some("Move Tangent"));
        h.editor.commands.push(EditorCommand::Undo);
        h.frame(Vec::new());
        assert_eq!(spline_state(&h, id).0.tangents[0], [left, outgoing]);
    }

    #[test]
    fn transforming_spline_points_turns_their_tangents() {
        let mut h = Harness::new();
        let id = editable_circle(&mut h);
        let (spline, _) = spline_state(&h, id);
        let ObjectKind::Spline { spline: handle, .. } = h.doc.scene.get(id).unwrap().data.kind.clone() else {
            panic!()
        };
        let points: grid4d_geom::BitSet = [0].into_iter().collect();
        let pivot = spline.points[0];
        let mut edit = gizmo::PointEdit::spline(&handle, &points, Mat4::IDENTITY, pivot);
        edit.angle = std::f32::consts::FRAC_PI_2;
        edit.apply(Tool::Rotate, Vec3::Z, &mut h.doc.scene, id);
        let (turned, _) = spline_state(&h, id);
        assert!(turned.points[0].abs_diff_eq(pivot, 1e-4), "rotated about itself");
        let expected = Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2).transform_vector3(spline.tangents[0][1]);
        assert!(
            turned.tangents[0][1].abs_diff_eq(expected, 1e-3),
            "{}",
            turned.tangents[0][1]
        );
        assert_eq!(turned.points[1], spline.points[1], "other points stay");
    }

    #[test]
    fn the_pen_draws_on_the_floor_and_closes_on_the_first_point() {
        let mut h = Harness::new();
        h.editor.selection.clear();
        h.editor.tool = Tool::Pen;
        h.frame(Vec::new());
        let floor = [
            Vec3::new(-300.0, 0.0, 200.0),
            Vec3::new(300.0, 0.0, 200.0),
            Vec3::new(0.0, 0.0, 400.0),
        ];
        let click = |h: &mut Harness, at: Pos2| {
            h.frame(vec![Event::PointerMoved(at)]);
            h.frame(vec![Harness::button(at, true)]);
            h.frame(vec![Harness::button(at, false)]);
            h.frame(Vec::new());
        };
        let first = on_screen(&h, floor[0]);
        click(&mut h, first);
        let id = h.editor.selection.active().expect("a new spline");
        let second = on_screen(&h, floor[1]);
        click(&mut h, second);
        // The preview line ends where the cursor meets the floor.
        let third = on_screen(&h, floor[2]);
        h.frame(vec![Event::PointerMoved(third)]);
        let hover = h.viewport.pen.hover.expect("the cursor on the floor");
        assert!(hover.abs_diff_eq(floor[2], 0.5), "{hover}");
        // A drag pulls the third point's tangents towards the pointer.
        h.drag(third, third + Vec2::new(80.0, 0.0));
        let (spline, _) = spline_state(&h, id);
        assert_eq!(spline.points.len(), 3);
        for (point, expected) in spline.points.iter().zip(floor) {
            assert!(point.abs_diff_eq(expected, 0.5), "{point} on the floor at {expected}");
        }
        assert_eq!(spline.tangents[0], [Vec3::ZERO; 2]);
        let [incoming, outgoing] = spline.tangents[2];
        assert!(
            outgoing.x > 10.0 && outgoing.y.abs() < 1e-3,
            "pulled right along the floor: {outgoing}"
        );
        assert_eq!(incoming, -outgoing);

        // A click on the first point closes the spline and finishes it.
        click(&mut h, first);
        let (spline, _) = spline_state(&h, id);
        assert!(spline.segments[0].closed && spline.points.len() == 3);
        assert_eq!(h.editor.history.undo_label(), Some("Close Spline"));
        // The next click starts a new spline, even pressed and released in one frame.
        let next = on_screen(&h, Vec3::new(0.0, 0.0, 300.0));
        h.frame(vec![
            Event::PointerMoved(next),
            Harness::button(next, true),
            Harness::button(next, false),
        ]);
        h.frame(Vec::new());
        let other = h.editor.selection.active().expect("a second spline");
        assert_ne!(other, id);
        assert_eq!(spline_state(&h, other).0.points.len(), 1);
    }

    #[test]
    fn framing_uses_what_evaluation_built_for_texts_and_generators() {
        let mut h = Harness::new();
        h.doc = Document::new("text");
        let extrude = h.doc.scene.insert(grid4d_scene::Node::new(
            "Extrude",
            ObjectKindTag::Extrude.default_kind(),
        ));
        let mut text = grid4d_scene::Node::new("Text", ObjectKindTag::Text.default_kind());
        text.data.transform.position = Vec3::new(2000.0, 0.0, 0.0);
        h.doc.scene.insert_child(extrude, text).unwrap();
        h.editor.selection.clear();
        h.frame(Vec::new());
        h.viewport.frame_scene(&h.doc.scene);
        let target = h.viewport.camera().target;
        assert!(
            target.x > 2000.0 && target.y > 0.0,
            "the letters are framed, not the origin: {target}"
        );
        h.editor.selection.set_single(extrude);
        h.viewport.frame_selection(&h.doc.scene, &h.editor.selection);
        assert!(h.viewport.camera().target.x > 2000.0);
    }

    #[test]
    fn a_render_region_is_drawn_and_reshaped_one_undo_step_each() {
        let mut h = Harness::new();
        h.frame(vec![]);
        let rect = h.viewport.view_rect;
        let at = |x: f32, y: f32| pos2(rect.left() + x * rect.width(), rect.top() + y * rect.height());
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
        let (steps, cube) = (h.editor.history.undo_len(), h.doc.scene.roots()[0]);
        let place = h.position(cube);
        h.editor.commands.push(EditorCommand::DrawRenderRegion);
        h.frame(vec![]);
        assert!(h.editor.drawing_region);
        // Drawn over the selected cube: the gizmo does not take the drag.
        h.drag(at(0.6, 0.8), at(0.2, 0.3));
        let region = h.doc.render.region.expect("a region");
        assert!(
            near(region.fractions(), [0.2, 0.3, 0.6, 0.8]),
            "{:?}",
            region.fractions()
        );
        assert!(!h.editor.drawing_region, "one region per Render Region");
        assert_eq!(h.position(cube), place);
        assert_eq!(h.editor.history.undo_len(), steps + 1);
        assert_eq!(h.editor.history.undo_label(), Some("Render Region"));
        // Its right edge dragged further right.
        h.drag(at(0.6, 0.5), at(0.9, 0.5));
        let region = h.doc.render.region.unwrap();
        assert!(
            near(region.fractions(), [0.2, 0.3, 0.9, 0.8]),
            "{:?}",
            region.fractions()
        );
        assert_eq!(h.editor.history.undo_len(), steps + 2);
        // Undo goes back one drag at a time; Clear is a step of its own.
        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        assert!(near(h.doc.render.region.unwrap().fractions(), [0.2, 0.3, 0.6, 0.8]));
        h.editor.commands.push(EditorCommand::ClearRenderRegion);
        h.frame(vec![]);
        assert_eq!(h.doc.render.region, None);
        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        assert!(h.doc.render.region.is_some());
        // Esc during a drag puts it back.
        h.frame(vec![Event::PointerMoved(at(0.2, 0.55))]);
        h.frame(vec![Harness::button(at(0.2, 0.55), true)]);
        h.frame(vec![Event::PointerMoved(at(0.05, 0.55))]);
        h.frame(vec![Event::PointerMoved(at(0.02, 0.55))]);
        h.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        h.frame(vec![Harness::button(at(0.02, 0.55), false)]);
        assert!(near(h.doc.render.region.unwrap().fractions(), [0.2, 0.3, 0.6, 0.8]));
    }

    #[test]
    fn dragging_a_bends_handle_sets_its_strength_in_one_step() {
        let mut h = Harness::new();
        let mut node = grid4d_scene::Node::new("Bend", ObjectKindTag::Bend.default_kind());
        let ObjectKind::Bend(bend) = &mut node.data.kind else {
            unreachable!()
        };
        bend.size = Vec3::new(100.0, 200.0, 100.0);
        bend.keep_length = true;
        let wanted = grid4d_geom::deform::Bend {
            strength: std::f32::consts::FRAC_PI_2,
            ..*bend
        };
        let id = h.doc.scene.insert(node);
        h.editor.selection.set_single(id);
        h.frame(Vec::new());
        let steps = h.editor.history.undo_len();
        let from = on_screen(&h, Vec3::new(0.0, 100.0, 0.0));
        let to = on_screen(&h, wanted.handle());
        h.drag(from, to);
        let ObjectKind::Bend(bent) = h.doc.scene.get(id).unwrap().data.kind else {
            panic!("not a bend")
        };
        assert!(
            (bent.strength - std::f32::consts::FRAC_PI_2).abs() < 0.05,
            "{}°",
            bent.strength.to_degrees()
        );
        assert_eq!(h.editor.history.undo_len(), steps + 1);
        assert_eq!(h.editor.history.undo_label(), Some("Move Handle"));
        assert_eq!(
            h.doc.scene.get(id).unwrap().data.transform,
            Transform::IDENTITY,
            "not moved"
        );
    }

    #[test]
    fn moving_lattice_points_writes_the_ffd() {
        let mut h = Harness::new();
        let id = h
            .doc
            .scene
            .insert(grid4d_scene::Node::new("FFD", ObjectKindTag::Ffd.default_kind()));
        let ObjectKind::Ffd { lattice, .. } = h.doc.scene.get(id).unwrap().data.kind.clone() else {
            panic!()
        };
        let points: grid4d_geom::BitSet = [26].into_iter().collect();
        let corner = lattice.spline().points[26];
        let mut edit = gizmo::PointEdit::spline(&lattice, &points, Mat4::IDENTITY, corner);
        edit.moved = Vec3::Y * 30.0;
        edit.apply(Tool::Move, Vec3::X, &mut h.doc.scene, id);
        let ObjectKind::Ffd { lattice: moved, .. } = &h.doc.scene.get(id).unwrap().data.kind else {
            panic!()
        };
        assert_eq!(moved.spline().points[26], corner + Vec3::Y * 30.0);
        assert_eq!(moved.spline().points[0], lattice.spline().points[0], "others stay");
    }

    /// Puts `id` on a new circle, at 30 % of it.
    fn put_on_path(h: &mut Harness, id: NodeId, tangential: bool) {
        let path = h
            .doc
            .scene
            .insert(grid4d_scene::Node::new("Path", ObjectKindTag::Circle.default_kind()));
        let node = h.doc.scene.get_mut(id).unwrap();
        let tag = grid4d_scene::AlongPath {
            spline: Some(path),
            position: 0.3,
            tangential,
            ..grid4d_scene::AlongPath::for_kind(&node.data.kind)
        };
        node.data.tags.push(grid4d_scene::Tag::AlongPath(tag));
    }

    fn shown_at(h: &Harness, id: NodeId) -> Mat4 {
        h.viewport.evaluated.nodes().iter().find(|n| n.id == id).unwrap().world
    }

    #[test]
    fn a_view_through_a_camera_on_a_path_stays_on_it() {
        let mut h = Harness::new();
        let camera = camera_id(&h);
        put_on_path(&mut h, camera, true);
        h.editor.view_camera = Some(camera);
        h.frame(vec![]);
        h.frame(vec![]);
        let eye = shown_at(&h, camera).w_axis.truncate();
        assert!(h.viewport.camera.eye().abs_diff_eq(eye, 1e-2), "at the path's place");
        let before = h.doc.scene.get(camera).unwrap().data.clone();
        let steps = h.editor.history.undo_len();
        orbit(&mut h);
        assert_eq!(h.doc.scene.get(camera).unwrap().data, before, "the path decides");
        assert_eq!(h.editor.history.undo_len(), steps);

        // Without Tangential navigating turns it, and only that.
        let node = h.doc.scene.get_mut(camera).unwrap();
        for tag in &mut node.data.tags {
            if let grid4d_scene::Tag::AlongPath(path) = tag {
                path.tangential = false;
            }
        }
        h.frame(vec![]);
        orbit(&mut h);
        let after = h.doc.scene.get(camera).unwrap().data.transform;
        assert_eq!(after.position, before.transform.position);
        assert_ne!(after.rotation, before.transform.rotation);
        h.frame(vec![]);
        assert!(h.viewport.camera.eye().abs_diff_eq(eye, 1e-2), "still on the path");
    }

    #[test]
    fn the_gizmo_knows_an_object_on_a_path() {
        let mut h = Harness::new();
        h.frame(vec![]);
        let cube = h.editor.selection.active().unwrap();
        put_on_path(&mut h, cube, true);
        let child = h
            .doc
            .scene
            .insert_child(
                cube,
                grid4d_scene::Node::new("Child", ObjectKindTag::Sphere.default_kind()),
            )
            .unwrap();
        h.frame(vec![]);
        let gizmo = |h: &mut Harness, id, tool| {
            h.editor.selection.set_single(id);
            h.editor.tool = tool;
            GizmoGeometry::new(
                &h.doc.scene,
                None,
                h.viewport.placed(&h.doc, &h.editor),
                &h.editor,
                &h.viewport.camera,
                h.viewport.view_rect,
                0.0,
            )
        };
        assert!(gizmo(&mut h, cube, Tool::Move).is_none(), "the path places it");
        assert!(gizmo(&mut h, cube, Tool::Rotate).is_none(), "and turns it");
        let at = shown_at(&h, cube).w_axis.truncate();
        let scale = gizmo(&mut h, cube, Tool::Scale).expect("its scale is its own");
        assert!(scale.origin.abs_diff_eq(at, 1e-2));

        // Framing finds it there.
        h.editor.commands.push(EditorCommand::FrameSelected);
        h.frame(vec![]);
        h.frame(vec![]);
        assert!(h.viewport.camera.target.distance(at) < 60.0, "framed at {at}");

        // Below it, the gizmo is where the object shows, and drags follow it.
        let geo = gizmo(&mut h, child, Tool::Move).expect("free below");
        let start = shown_at(&h, child).w_axis.truncate();
        assert!(geo.origin.abs_diff_eq(start, 1e-2));
        let (from, dir) = geo.handle_for_test(1).unwrap();
        h.drag(from, from + dir * 60.0);
        h.frame(vec![]);
        let moved = shown_at(&h, child).w_axis.truncate() - start;
        assert!(moved.length() > 1.0, "{moved}");
        let axis = shown_at(&h, child).y_axis.truncate().normalize();
        assert!(moved.normalize().dot(axis) > 0.999, "along its own axis: {moved}");
        assert_eq!(h.editor.history.undo_label(), Some("Move"));
    }

    /// A Joint tool over an upright cylinder, 40 cm thick, in front of the
    /// camera.
    fn limb() -> Harness {
        let mut h = Harness::new();
        h.doc = Document::new("Limb");
        let mut limb = grid4d_scene::Node::new(
            "Limb",
            ObjectKind::Cylinder {
                radius: 20.0,
                height: 300.0,
                rotation_segments: 48,
                height_segments: 1,
            },
        );
        limb.data.transform.position = Vec3::new(0.0, 150.0, 0.0);
        h.doc.scene.insert(limb);
        h.editor.selection = Selection::default();
        h.editor.tool = Tool::Joint;
        h.viewport.camera.target = Vec3::new(0.0, 150.0, 0.0);
        h.viewport.camera.pitch = 0.0;
        h.frame(vec![]);
        h
    }

    impl Harness {
        /// A click at the screen place of `world`, with Ctrl held if `ctrl`.
        fn click_at(&mut self, world: Vec3, ctrl: bool) {
            let at = self.viewport.screen_position(world).unwrap();
            let modifiers = if ctrl { Modifiers::COMMAND } else { Modifiers::NONE };
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            };
            self.time += 1.0; // never a double click
            self.frame(vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(at)]);
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)]);
            self.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        }

        fn joint_places(&self) -> Vec<Vec3> {
            self.viewport.evaluated.joints().iter().map(|j| j.place).collect()
        }
    }

    #[test]
    fn three_clicks_along_a_limb_make_a_chain_in_its_axis() {
        let mut h = limb();
        for y in [280.0, 150.0, 20.0] {
            h.click_at(Vec3::new(0.0, y, 0.0), true);
        }
        let joints = h.viewport.evaluated.joints().to_vec();
        let above: Vec<Option<usize>> = joints.iter().map(|j| j.above).collect();
        assert_eq!(above, [None, Some(0), Some(1)]);
        for (joint, y) in joints.iter().zip([280.0, 150.0, 20.0]) {
            let place = joint.place;
            assert!(place.x.hypot(place.z) < 1.0 && (place.y - y).abs() < 3.0, "{place}");
        }
        assert_eq!(h.editor.history.undo_len(), 3);
        assert_eq!(h.editor.history.undo_label(), Some("Add Joint"));
        assert_eq!(h.editor.selection.active(), Some(joints[2].id));
        // The first two point down the limb.
        for joint in &joints[..2] {
            let z = h.doc.scene.world_matrix(joint.id).z_axis.truncate();
            assert!(z.dot(Vec3::NEG_Y) > 0.99, "{z}");
        }

        // A click on the bone puts one in it; the others stay.
        let before = h.joint_places();
        h.click_at(before[1].lerp(before[2], 0.5), true);
        let after = h.viewport.evaluated.joints().to_vec();
        assert_eq!(after.len(), 4);
        for (now, was) in [after[0], after[1], after[3]].iter().zip(&before) {
            assert!(now.place.abs_diff_eq(*was, 1e-2), "{} was {was}", now.place);
        }
        assert_eq!(after[3].above, Some(2));
        assert!((after[2].place.y - 85.0).abs() < 4.0);
        for _ in 0..4 {
            h.editor.commands.push(EditorCommand::Undo);
            h.frame(vec![]);
        }
        assert_eq!(h.doc.scene.len(), 1);
    }

    #[test]
    fn joints_beside_meshes_go_on_a_plane_and_on_the_surface_when_asked() {
        let mut h = limb();
        h.editor.joint_settings.middle = false;
        h.click_at(Vec3::new(0.0, 150.0, 0.0), true);
        let skin = h.joint_places()[0];
        assert!((skin.x.hypot(skin.z) - 20.0).abs() < 0.5, "{skin}");
        // Beside the limb: as far from the eye as the joint before.
        h.click_at(skin + h.viewport.camera.right() * 80.0, true);
        let beside = h.joint_places()[1];
        assert!(
            beside.abs_diff_eq(skin + h.viewport.camera.right() * 80.0, 0.5),
            "{beside}"
        );
        // Nothing selected: a new skeleton, on the grid's plane.
        h.viewport.camera.pitch = 0.5;
        h.click_at(Vec3::new(150.0, 0.0, 30.0), false);
        assert!(h.editor.selection.is_empty());
        h.click_at(Vec3::new(150.0, 0.0, 30.0), true);
        let joints = h.viewport.evaluated.joints();
        assert_eq!(joints[2].above, None);
        assert!(
            joints[2].place.abs_diff_eq(Vec3::new(150.0, 0.0, 30.0), 0.5),
            "{}",
            joints[2].place
        );
    }

    #[test]
    fn a_joint_is_dragged_with_one_undo_step_and_escape_brings_it_back() {
        let mut h = limb();
        for y in [280.0, 150.0, 20.0] {
            h.click_at(Vec3::new(0.0, y, 0.0), true);
        }
        let before = h.joint_places();
        let from = h.viewport.screen_position(before[1]).unwrap();
        let to = before[1] + h.viewport.camera.right() * 60.0;
        let to = (to, h.viewport.screen_position(to).unwrap());
        h.drag(from, to.1);
        let after = h.joint_places();
        assert!(after[1].abs_diff_eq(to.0, 0.5), "{} is not {}", after[1], to.0);
        assert!(after[0].abs_diff_eq(before[0], 1e-2) && after[2].abs_diff_eq(before[2], 1e-2));
        assert_eq!(h.editor.history.undo_len(), 4);
        assert_eq!(h.editor.history.undo_label(), Some("Move Joint"));
        assert_eq!(h.editor.selection.active(), Some(h.viewport.evaluated.joints()[1].id));

        // Esc gives it back and records nothing.
        h.frame(vec![Event::PointerMoved(to.1), Harness::button(to.1, true)]);
        for _ in 0..3 {
            h.frame(vec![Event::PointerMoved(from)]);
        }
        assert!(!h.joint_places()[1].abs_diff_eq(after[1], 1.0));
        h.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        h.frame(vec![Harness::button(from, false)]);
        h.frame(vec![]);
        assert_eq!(h.joint_places(), after);
        assert_eq!(h.editor.history.undo_len(), 4);
        h.editor.commands.push(EditorCommand::Undo);
        h.frame(vec![]);
        h.frame(vec![]);
        assert_eq!(h.joint_places(), before);
    }

    #[test]
    fn joints_are_chosen_before_the_mesh_round_them_and_the_filter_hides_them() {
        let mut h = limb();
        for y in [280.0, 20.0] {
            h.click_at(Vec3::new(0.0, y, 0.0), true);
        }
        let joints: Vec<NodeId> = h.viewport.evaluated.joints().iter().map(|j| j.id).collect();
        let limb = h.doc.scene.roots()[0];
        h.editor.tool = Tool::Move;
        h.editor.selection = Selection::default();
        h.frame(vec![]);
        h.click_at(Vec3::new(0.0, 20.0, 0.0), false);
        assert_eq!(h.editor.selection.active(), Some(joints[1]));
        // The bone selects the joint it starts from.
        h.editor.selection = Selection::default();
        h.click_at(Vec3::new(0.0, 180.0, 0.0), false);
        assert_eq!(h.editor.selection.active(), Some(joints[0]));
        // A frame takes joints like objects.
        h.editor.selection = Selection::default();
        h.editor.tool = Tool::RectangleSelection;
        let at = h.viewport.screen_position(Vec3::new(0.0, 20.0, 0.0)).unwrap();
        h.drag(at - vec2(30.0, 30.0), at + vec2(30.0, 30.0));
        assert_eq!(h.editor.selection.as_slice(), [joints[1]]);
        // Hidden: the mesh is chosen.
        h.viewport.filter.set(FilterItem::Joint, false);
        h.editor.selection = Selection::default();
        h.editor.tool = Tool::Move;
        h.click_at(Vec3::new(0.0, 180.0, 0.0), false);
        assert_eq!(h.editor.selection.active(), Some(limb));
    }
}
