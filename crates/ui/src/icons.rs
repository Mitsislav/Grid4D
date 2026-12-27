//! Vector icons painted with egui shapes.
//!
//! Painting icons (instead of using font glyphs or bitmaps) keeps them crisp at
//! any DPI, tintable from the palette, and free of third-party artwork.
//! Coordinates below are in a unit square: (0, 0) top-left, (1, 1) bottom-right.

use std::f32::consts::{PI, TAU};

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, vec2};
use grid4d_scene::{ObjectKindTag, TagKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Object(ObjectKindTag),
    Tag(TagKind),
    Brush(grid4d_geom::sculpt::Brush),
    // Tools
    LiveSelection,
    RectangleSelection,
    LoopSelection,
    RingSelection,
    Move,
    Scale,
    Rotate,
    // Component modes
    MakeEditable,
    ModelMode,
    PointsMode,
    EdgesMode,
    PolygonsMode,
    // Edit
    Undo,
    Redo,
    CoordWorld,
    CoordObject,
    Snap,
    // Render
    RenderView,
    RenderPictureViewer,
    RenderSettings,
    // Transport
    GoToStart,
    StepBack,
    PlayBackward,
    PlayForward,
    Pause,
    StepForward,
    GoToEnd,
    Record,
    /// Autokeying: a ring with an "A".
    Autokey,
    Loop,
    /// Play Sound: a speaker, with waves or crossed out.
    Speaker,
    SpeakerOff,
    // Viewport navigation
    NavZoom,
    // Small glyphs
    Check,
    Cross,
    FoldRight,
    FoldDown,
}

/// Paints `icon` centred in `rect` (the largest square that fits).
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let side = rect.width().min(rect.height());
    let c = Canvas {
        painter,
        rect: Rect::from_center_size(rect.center(), Vec2::splat(side)),
        color,
        stroke: Stroke::new((side / 11.0).clamp(1.0, 1.8), color),
    };
    let soft = color.gamma_multiply(0.3);

    match icon {
        Icon::Brush(brush) => paint_brush(&c, brush, soft),
        Icon::Object(tag) => paint_object(&c, tag, soft),
        Icon::Tag(kind) => paint_tag(&c, kind, soft),

        Icon::LiveSelection => {
            c.circle((0.42, 0.42), 0.3);
            c.fill(&[(0.55, 0.52), (0.95, 0.72), (0.72, 0.95)]);
        }
        Icon::RectangleSelection => {
            // A dashed frame and the pointer dragging it.
            for (a, b) in [
                ((0.08, 0.12), (0.32, 0.12)),
                ((0.48, 0.12), (0.72, 0.12)),
                ((0.08, 0.12), (0.08, 0.34)),
                ((0.08, 0.5), (0.08, 0.72)),
                ((0.08, 0.72), (0.3, 0.72)),
                ((0.72, 0.12), (0.72, 0.32)),
            ] {
                c.line(a, b);
            }
            c.fill(&[(0.55, 0.52), (0.95, 0.72), (0.72, 0.95)]);
        }
        Icon::LoopSelection => {
            // A quad grid with one row of edges picked out along it.
            let faint = color.gamma_multiply(0.4);
            for x in [0.1, 0.5, 0.9] {
                c.polyline_stroke(&[(x, 0.1), (x, 0.9)], false, Stroke::new(c.stroke.width, faint));
            }
            c.polyline_stroke(&[(0.1, 0.1), (0.9, 0.1)], false, Stroke::new(c.stroke.width, faint));
            c.polyline_stroke(&[(0.1, 0.9), (0.9, 0.9)], false, Stroke::new(c.stroke.width, faint));
            let thick = Stroke::new(c.stroke.width * 1.7, color);
            c.polyline_stroke(&[(0.04, 0.5), (0.96, 0.5)], false, thick);
        }
        Icon::RingSelection => {
            // The same grid with the parallel edges across a row picked out.
            let faint = color.gamma_multiply(0.4);
            for y in [0.1, 0.5, 0.9] {
                c.polyline_stroke(&[(0.1, y), (0.9, y)], false, Stroke::new(c.stroke.width, faint));
            }
            let thick = Stroke::new(c.stroke.width * 1.7, color);
            for x in [0.1, 0.5, 0.9] {
                c.polyline_stroke(&[(x, 0.08), (x, 0.52)], false, thick);
            }
        }
        Icon::Move => {
            c.line((0.5, 0.14), (0.5, 0.86));
            c.line((0.14, 0.5), (0.86, 0.5));
            for (tip, dir) in [
                ((0.5, 0.04), (0.0, -1.0)),
                ((0.5, 0.96), (0.0, 1.0)),
                ((0.04, 0.5), (-1.0, 0.0)),
                ((0.96, 0.5), (1.0, 0.0)),
            ] {
                c.arrow_head(tip, dir, 0.17);
            }
        }
        Icon::Scale => {
            c.rect_stroke((0.08, 0.08), (0.92, 0.92), color.gamma_multiply(0.45));
            c.rect_fill((0.08, 0.6), (0.4, 0.92), color);
            c.line((0.4, 0.6), (0.78, 0.22));
            c.arrow_head((0.9, 0.1), (1.0, -1.0), 0.22);
        }
        Icon::Rotate => {
            let end = c.arc_points((0.5, 0.5), 0.36, 0.2 * PI, 1.8 * PI);
            c.arrow_head_at(end, 0.2);
        }

        Icon::MakeEditable => {
            // The cube's wireframe with its points showing: now it can be edited.
            paint_object(&c, ObjectKindTag::Cube, Color32::TRANSPARENT);
            for p in [
                (0.5, 0.08),
                (0.9, 0.29),
                (0.9, 0.71),
                (0.5, 0.92),
                (0.1, 0.71),
                (0.1, 0.29),
                (0.5, 0.5),
            ] {
                c.disc(p, 0.08);
            }
        }
        Icon::ModelMode => paint_object(&c, ObjectKindTag::Cube, Color32::TRANSPARENT),
        Icon::PointsMode => {
            c.rect_stroke((0.18, 0.18), (0.82, 0.82), color.gamma_multiply(0.35));
            for p in [(0.18, 0.18), (0.82, 0.18), (0.82, 0.82), (0.18, 0.82)] {
                c.disc(p, 0.11);
            }
        }
        Icon::EdgesMode => {
            let thick = Stroke::new(c.stroke.width * 1.6, color);
            c.polyline_stroke(&[(0.15, 0.15), (0.85, 0.15), (0.85, 0.85), (0.15, 0.85)], true, thick);
            c.line((0.15, 0.85), (0.85, 0.15));
        }
        Icon::PolygonsMode => {
            c.fill(&[(0.15, 0.15), (0.85, 0.15), (0.85, 0.85), (0.15, 0.85)]);
        }

        Icon::Undo => {
            let end = c.arc_points((0.55, 0.62), 0.32, 0.0, -PI);
            c.arrow_head_at(end, 0.22);
        }
        Icon::Redo => {
            let end = c.arc_points((0.45, 0.62), 0.32, PI, TAU);
            c.arrow_head_at(end, 0.22);
        }
        Icon::CoordWorld => {
            c.circle((0.5, 0.5), 0.4);
            c.ellipse((0.5, 0.5), (0.4, 0.14));
            c.ellipse((0.5, 0.5), (0.15, 0.4));
        }
        Icon::CoordObject => {
            let o = (0.22, 0.78);
            c.line(o, (0.22, 0.14));
            c.line(o, (0.86, 0.78));
            c.line(o, (0.6, 0.42));
            c.arrow_head((0.22, 0.06), (0.0, -1.0), 0.16);
            c.arrow_head((0.94, 0.78), (1.0, 0.0), 0.16);
        }
        Icon::Snap => {
            let thick = Stroke::new(c.stroke.width * 2.0, color);
            c.polyline_stroke(&[(0.24, 0.2), (0.24, 0.55)], false, thick);
            c.polyline_stroke(&[(0.76, 0.2), (0.76, 0.55)], false, thick);
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = PI - PI * i as f32 / 16.0;
                    c.p(0.5 + 0.26 * a.cos(), 0.55 + 0.3 * a.sin())
                })
                .collect();
            painter.add(Shape::line(pts, thick));
            c.rect_fill((0.12, 0.08), (0.36, 0.22), color);
            c.rect_fill((0.64, 0.08), (0.88, 0.22), color);
        }

        Icon::RenderView => {
            c.rect_stroke((0.06, 0.16), (0.94, 0.84), color);
            c.fill(&[(0.4, 0.32), (0.68, 0.5), (0.4, 0.68)]);
        }
        Icon::RenderPictureViewer => {
            c.rect_stroke((0.26, 0.06), (0.96, 0.66), color.gamma_multiply(0.5));
            c.rect_fill((0.04, 0.3), (0.76, 0.94), soft);
            c.rect_stroke((0.04, 0.3), (0.76, 0.94), color);
            c.fill(&[(0.3, 0.46), (0.54, 0.62), (0.3, 0.78)]);
        }
        Icon::RenderSettings => {
            c.circle((0.5, 0.5), 0.2);
            let teeth = Stroke::new(c.stroke.width * 1.9, color);
            for i in 0..8 {
                let a = TAU * i as f32 / 8.0;
                let (s, co) = a.sin_cos();
                painter.line_segment(
                    [
                        c.p(0.5 + co * 0.27, 0.5 + s * 0.27),
                        c.p(0.5 + co * 0.42, 0.5 + s * 0.42),
                    ],
                    teeth,
                );
            }
        }

        Icon::GoToStart => {
            c.rect_fill((0.14, 0.22), (0.24, 0.78), color);
            c.fill(&[(0.56, 0.22), (0.56, 0.78), (0.26, 0.5)]);
            c.fill(&[(0.88, 0.22), (0.88, 0.78), (0.58, 0.5)]);
        }
        Icon::StepBack => {
            c.rect_fill((0.24, 0.22), (0.34, 0.78), color);
            c.fill(&[(0.76, 0.22), (0.76, 0.78), (0.38, 0.5)]);
        }
        Icon::PlayBackward => c.fill(&[(0.76, 0.18), (0.76, 0.82), (0.24, 0.5)]),
        Icon::PlayForward => c.fill(&[(0.26, 0.18), (0.26, 0.82), (0.78, 0.5)]),
        Icon::Pause => {
            c.rect_fill((0.26, 0.2), (0.42, 0.8), color);
            c.rect_fill((0.58, 0.2), (0.74, 0.8), color);
        }
        Icon::StepForward => {
            c.fill(&[(0.24, 0.22), (0.24, 0.78), (0.62, 0.5)]);
            c.rect_fill((0.66, 0.22), (0.76, 0.78), color);
        }
        Icon::GoToEnd => {
            c.fill(&[(0.12, 0.22), (0.12, 0.78), (0.42, 0.5)]);
            c.fill(&[(0.44, 0.22), (0.44, 0.78), (0.74, 0.5)]);
            c.rect_fill((0.76, 0.22), (0.86, 0.78), color);
        }
        Icon::Record => c.disc((0.5, 0.5), 0.28),
        Icon::Autokey => {
            c.circle((0.5, 0.5), 0.36);
            c.polyline(&[(0.37, 0.68), (0.5, 0.3), (0.63, 0.68)], false);
            c.line((0.42, 0.56), (0.58, 0.56));
        }
        Icon::Loop => {
            let top = c.arc_points((0.5, 0.5), 0.32, PI + 0.35, TAU - 0.35);
            c.arrow_head_at(top, 0.2);
            let bottom = c.arc_points((0.5, 0.5), 0.32, 0.35, PI - 0.35);
            c.arrow_head_at(bottom, 0.2);
        }

        Icon::Speaker | Icon::SpeakerOff => {
            c.fill(&[(0.12, 0.38), (0.28, 0.38), (0.28, 0.62), (0.12, 0.62)]);
            c.fill(&[(0.28, 0.38), (0.5, 0.18), (0.5, 0.82), (0.28, 0.62)]);
            if icon == Icon::Speaker {
                c.arc_points((0.5, 0.5), 0.17, -0.9, 0.9);
                c.arc_points((0.5, 0.5), 0.34, -0.9, 0.9);
            } else {
                c.line((0.62, 0.38), (0.86, 0.62));
                c.line((0.86, 0.38), (0.62, 0.62));
            }
        }

        Icon::NavZoom => {
            c.circle((0.42, 0.42), 0.27);
            let thick = Stroke::new(c.stroke.width * 1.8, color);
            c.polyline_stroke(&[(0.62, 0.62), (0.9, 0.9)], false, thick);
        }

        Icon::Check => {
            let thick = Stroke::new(c.stroke.width * 1.4, color);
            c.polyline_stroke(&[(0.18, 0.52), (0.42, 0.76), (0.84, 0.26)], false, thick);
        }
        Icon::Cross => {
            let thick = Stroke::new(c.stroke.width * 1.4, color);
            c.polyline_stroke(&[(0.24, 0.24), (0.76, 0.76)], false, thick);
            c.polyline_stroke(&[(0.76, 0.24), (0.24, 0.76)], false, thick);
        }
        Icon::FoldRight => c.fill(&[(0.34, 0.22), (0.34, 0.78), (0.74, 0.5)]),
        Icon::FoldDown => c.fill(&[(0.22, 0.34), (0.78, 0.34), (0.5, 0.74)]),
    }
}

fn paint_object(c: &Canvas<'_>, tag: ObjectKindTag, soft: Color32) {
    match tag {
        // Two joints and the bone between them.
        ObjectKindTag::Joint => {
            let bone = [(0.26, 0.74), (0.3, 0.46), (0.78, 0.22), (0.54, 0.7)];
            c.fill_with(&bone, soft);
            c.polyline(&bone, true);
            c.line(bone[0], bone[2]);
            c.disc((0.24, 0.76), 0.13);
            c.disc((0.8, 0.2), 0.1);
        }
        ObjectKindTag::Cube => {
            c.fill_with(&[(0.5, 0.08), (0.9, 0.29), (0.5, 0.5), (0.1, 0.29)], soft);
            c.polyline(
                &[
                    (0.5, 0.08),
                    (0.9, 0.29),
                    (0.9, 0.71),
                    (0.5, 0.92),
                    (0.1, 0.71),
                    (0.1, 0.29),
                ],
                true,
            );
            c.line((0.1, 0.29), (0.5, 0.5));
            c.line((0.9, 0.29), (0.5, 0.5));
            c.line((0.5, 0.5), (0.5, 0.92));
        }
        ObjectKindTag::Sphere => {
            c.disc_with((0.5, 0.5), 0.41, soft);
            c.circle((0.5, 0.5), 0.41);
            c.ellipse((0.5, 0.5), (0.41, 0.14));
            c.ellipse((0.5, 0.5), (0.14, 0.41));
        }
        ObjectKindTag::Cylinder => {
            c.painter
                .add(Shape::ellipse_filled(c.p(0.5, 0.24), c.v(0.34, 0.11), soft));
            c.ellipse((0.5, 0.24), (0.34, 0.11));
            c.line((0.16, 0.24), (0.16, 0.76));
            c.line((0.84, 0.24), (0.84, 0.76));
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = PI * i as f32 / 16.0;
                    c.p(0.5 + 0.34 * a.cos(), 0.76 + 0.11 * a.sin())
                })
                .collect();
            c.painter.add(Shape::line(pts, c.stroke));
        }
        ObjectKindTag::Plane => {
            let quad = [(0.28, 0.28), (0.96, 0.28), (0.72, 0.74), (0.04, 0.74)];
            c.fill_with(&quad, soft);
            c.polyline(&quad, true);
        }
        ObjectKindTag::Cone => {
            // Apex plus the front half of the base ellipse: a convex outline.
            let mut outline: Vec<P> = vec![(0.5, 0.1)];
            outline.extend((0..=16).map(|i| {
                let a = PI * i as f32 / 16.0;
                (0.5 + 0.36 * a.cos(), 0.78 + 0.11 * a.sin())
            }));
            c.fill_with(&outline, soft);
            c.ellipse((0.5, 0.78), (0.36, 0.11));
            c.line((0.5, 0.1), (0.14, 0.78));
            c.line((0.5, 0.1), (0.86, 0.78));
        }
        ObjectKindTag::Torus => {
            c.painter
                .add(Shape::ellipse_filled(c.p(0.5, 0.52), c.v(0.43, 0.27), soft));
            c.ellipse((0.5, 0.52), (0.43, 0.27));
            c.ellipse((0.5, 0.47), (0.17, 0.08));
        }
        ObjectKindTag::Disc => {
            c.painter
                .add(Shape::ellipse_filled(c.p(0.5, 0.55), c.v(0.43, 0.2), soft));
            c.ellipse((0.5, 0.55), (0.43, 0.2));
            c.disc((0.5, 0.55), 0.05);
        }
        ObjectKindTag::Capsule => {
            let (r, top, bottom) = (0.2, 0.28, 0.72);
            // Upper half circle left to right, then the lower one right to left.
            let mut outline: Vec<P> = (0..=12)
                .map(|i| {
                    let a = PI + PI * i as f32 / 12.0;
                    (0.5 + r * a.cos(), top + r * a.sin())
                })
                .collect();
            outline.extend((0..=12).map(|i| {
                let a = PI * i as f32 / 12.0;
                (0.5 + r * a.cos(), bottom + r * a.sin())
            }));
            c.fill_with(&outline, soft);
            c.polyline(&outline, true);
            c.ellipse((0.5, 0.5), (0.2, 0.06));
        }
        ObjectKindTag::Null => {
            c.circle((0.5, 0.5), 0.2);
            c.line((0.5, 0.06), (0.5, 0.3));
            c.line((0.5, 0.7), (0.5, 0.94));
            c.line((0.06, 0.5), (0.3, 0.5));
            c.line((0.7, 0.5), (0.94, 0.5));
        }
        ObjectKindTag::Camera => {
            c.rect_fill((0.06, 0.34), (0.66, 0.78), soft);
            c.rect_stroke((0.06, 0.34), (0.66, 0.78), c.color);
            c.fill(&[(0.66, 0.56), (0.95, 0.36), (0.95, 0.76)]);
            c.circle((0.22, 0.2), 0.1);
            c.circle((0.48, 0.2), 0.1);
        }
        ObjectKindTag::Polygon => {
            // A triangle split into four: a mesh of polygons.
            let outline = [(0.5, 0.1), (0.92, 0.86), (0.08, 0.86)];
            c.fill_with(&outline, soft);
            c.polyline(&outline, true);
            c.polyline(&[(0.71, 0.48), (0.5, 0.86), (0.29, 0.48)], true);
        }
        ObjectKindTag::SubdivisionSurface => {
            // A smooth shape inside its square cage, with the cage's corner points.
            let cage = [(0.12, 0.12), (0.88, 0.12), (0.88, 0.88), (0.12, 0.88)];
            c.polyline(&cage, true);
            c.disc_with((0.5, 0.5), 0.27, soft);
            c.circle((0.5, 0.5), 0.27);
            for corner in cage {
                c.disc(corner, 0.07);
            }
        }
        ObjectKindTag::Extrude => {
            // A flat outline pushed back into a solid: its front face, the face
            // it was pushed to, and the edges joining them.
            let front = [(0.08, 0.42), (0.36, 0.42), (0.62, 0.62), (0.62, 0.92), (0.08, 0.92)];
            let back = front.map(|(x, y)| (x + 0.3, y - 0.32));
            c.polyline(&back, true);
            for (a, b) in front.iter().zip(&back) {
                c.line(*a, *b);
            }
            c.fill_with(&front, soft);
            c.polyline(&front, true);
        }
        ObjectKindTag::Lathe => {
            // A goblet: a profile turned around a dashed axis.
            let half: [P; 6] = [
                (0.5, 0.92),
                (0.72, 0.9),
                (0.56, 0.78),
                (0.56, 0.56),
                (0.82, 0.36),
                (0.8, 0.08),
            ];
            let mut outline: Vec<P> = half.to_vec();
            outline.extend(half.iter().rev().map(|&(x, y)| (1.0 - x, y)));
            c.fill_with(&outline, soft);
            c.polyline(&outline, true);
            c.ellipse((0.5, 0.08), (0.3, 0.06));
            for k in 0..4 {
                let y = 0.16 + 0.2 * k as f32;
                c.line((0.5, y), (0.5, y + 0.1));
            }
        }
        ObjectKindTag::Boolean => {
            // A block and a disc overlapping its corner: two solids combined.
            let block = [(0.1, 0.34), (0.74, 0.34), (0.74, 0.9), (0.1, 0.9)];
            c.fill_with(&block, soft);
            c.polyline(&block, true);
            c.ellipse((0.7, 0.32), (0.22, 0.22));
        }
        ObjectKindTag::Symmetry => {
            // A half shape and its mirror image across a dashed line.
            let half: [P; 5] = [(0.5, 0.12), (0.22, 0.24), (0.12, 0.56), (0.3, 0.88), (0.5, 0.88)];
            c.fill_with(&half, soft);
            c.polyline(&half, false);
            let mirrored: Vec<P> = half.iter().map(|&(x, y)| (1.0 - x, y)).collect();
            c.polyline(&mirrored, false);
            for k in 0..4 {
                let y = 0.1 + 0.21 * k as f32;
                c.line((0.5, y), (0.5, y + 0.11));
            }
        }
        ObjectKindTag::Instance => {
            // A shape and its copy behind it, linked by an arrow.
            let back = [(0.42, 0.1), (0.9, 0.1), (0.9, 0.58), (0.42, 0.58)];
            c.polyline(&back, true);
            let front = [(0.1, 0.42), (0.58, 0.42), (0.58, 0.9), (0.1, 0.9)];
            c.fill_with(&front, soft);
            c.polyline(&front, true);
            c.line((0.34, 0.66), (0.66, 0.34));
            c.line((0.66, 0.34), (0.52, 0.36));
            c.line((0.66, 0.34), (0.64, 0.48));
        }
        ObjectKindTag::Join => {
            // Two blocks pressed into one: one outline, the seam faint.
            let outline = [
                (0.08, 0.3),
                (0.5, 0.3),
                (0.5, 0.18),
                (0.92, 0.18),
                (0.92, 0.82),
                (0.08, 0.82),
            ];
            c.fill_with(&outline, soft);
            c.polyline(&outline, true);
            for k in 0..3 {
                let y = 0.36 + 0.16 * k as f32;
                c.line((0.5, y), (0.5, y + 0.08));
            }
        }
        ObjectKindTag::SplineBoolean => {
            // Two overlapping outlines; the shape they share filled.
            let (r, a, b) = (0.3f32, (0.36f32, 0.5f32), (0.64f32, 0.5f32));
            let half = (r * r - 0.14 * 0.14).sqrt();
            let reach = (half / r).asin();
            let arc = |centre: P, from: f32, to: f32| -> Vec<P> {
                (0..=8)
                    .map(|i| {
                        let t = from + (to - from) * i as f32 / 8.0;
                        (centre.0 + r * t.cos(), centre.1 - r * t.sin())
                    })
                    .collect()
            };
            // The lens: the right circle's left side, then the left circle's
            // right side.
            let mut lens = arc(b, PI - reach, PI + reach);
            lens.extend(arc(a, -reach, reach));
            c.fill_with(&lens, soft);
            c.circle(a, r);
            c.circle(b, r);
        }
        ObjectKindTag::Reduce => {
            // A surface dense on the left, light on the right.
            let outline = [(0.08, 0.2), (0.92, 0.2), (0.92, 0.8), (0.08, 0.8)];
            c.fill_with(&outline, soft);
            c.polyline(&outline, true);
            for k in 1..4 {
                let x = 0.08 + 0.1 * k as f32;
                c.line((x, 0.2), (x, 0.8));
            }
            for k in 1..3 {
                let y = 0.2 + 0.2 * k as f32;
                c.line((0.08, y), (0.48, y));
            }
            c.line((0.48, 0.2), (0.48, 0.8));
            c.line((0.48, 0.8), (0.92, 0.2));
        }
        ObjectKindTag::Sweep => {
            // A tube following a curve: its two edges and its end opening.
            let curve = |offset: f32| -> Vec<P> {
                (0..=12)
                    .map(|i| {
                        let t = i as f32 / 12.0;
                        (0.1 + 0.62 * t, 0.86 - offset - 0.62 * t + 0.28 * (t * PI).sin())
                    })
                    .collect()
            };
            let (outer, inner) = (curve(0.0), curve(0.2));
            let mut band = outer.clone();
            band.extend(inner.iter().rev());
            c.fill_with(&band, soft);
            c.polyline(&outer, false);
            c.polyline(&inner, false);
            c.ellipse((0.82, 0.3), (0.1, 0.13));
        }
        ObjectKindTag::PlainEffector => {
            // A square lifted by an arrow.
            let square = [(0.18, 0.55), (0.52, 0.55), (0.52, 0.89), (0.18, 0.89)];
            c.fill_with(&square, soft);
            c.polyline(&square, true);
            c.line((0.74, 0.86), (0.74, 0.16));
            c.polyline(&[(0.6, 0.3), (0.74, 0.14), (0.88, 0.3)], false);
        }
        // Fields: a shape with its strongest place marked, or a source.
        ObjectKindTag::SphereField => {
            c.disc_with((0.5, 0.5), 0.24, soft);
            c.circle((0.5, 0.5), 0.41);
            c.circle((0.5, 0.5), 0.24);
            c.disc((0.5, 0.5), 0.07);
        }
        ObjectKindTag::BoxField => {
            c.rect_fill((0.3, 0.3), (0.7, 0.7), soft);
            c.polyline(&[(0.12, 0.12), (0.88, 0.12), (0.88, 0.88), (0.12, 0.88)], true);
            c.polyline(&[(0.3, 0.3), (0.7, 0.3), (0.7, 0.7), (0.3, 0.7)], true);
            c.disc((0.5, 0.5), 0.07);
        }
        ObjectKindTag::CylinderField => {
            paint_object(c, ObjectKindTag::Cylinder, soft);
            c.disc((0.5, 0.52), 0.07);
        }
        ObjectKindTag::ConeField => {
            paint_object(c, ObjectKindTag::Cone, soft);
            c.disc((0.5, 0.62), 0.07);
        }
        ObjectKindTag::TorusField => {
            paint_object(c, ObjectKindTag::Torus, soft);
            for dot in [(0.13, 0.52), (0.87, 0.52)] {
                c.disc(dot, 0.06);
            }
        }
        ObjectKindTag::LinearField => {
            // A ramp from nothing to full.
            c.fill_with(&[(0.12, 0.78), (0.88, 0.22), (0.88, 0.78)], soft);
            c.polyline(&[(0.12, 0.22), (0.88, 0.22), (0.88, 0.78), (0.12, 0.78)], true);
            c.line((0.12, 0.78), (0.88, 0.22));
        }
        ObjectKindTag::RadialField => {
            // Three quarters of a turn.
            let mut pie: Vec<P> = vec![(0.5, 0.5)];
            pie.extend((0..=18).map(|i| {
                let a = 1.5 * PI * i as f32 / 18.0;
                (0.5 + 0.4 * a.cos(), 0.5 - 0.4 * a.sin())
            }));
            c.fill_with(&pie, soft);
            c.polyline(&pie, true);
        }
        ObjectKindTag::RandomField => {
            for (dot, r) in [
                ((0.22, 0.26), 0.07),
                ((0.62, 0.18), 0.05),
                ((0.8, 0.5), 0.08),
                ((0.4, 0.52), 0.06),
                ((0.2, 0.78), 0.05),
                ((0.6, 0.8), 0.07),
            ] {
                c.disc(dot, r);
            }
        }
        ObjectKindTag::NoiseField => {
            for y in [0.28f32, 0.5, 0.72] {
                let wave: Vec<P> = (0..=12)
                    .map(|i| {
                        let t = i as f32 / 12.0;
                        (0.1 + 0.8 * t, y + 0.07 * (t * 9.0 + y * 7.0).sin())
                    })
                    .collect();
                c.polyline(&wave, false);
            }
        }
        ObjectKindTag::FormulaField => {
            // Axes and a wave on them.
            c.line((0.12, 0.5), (0.9, 0.5));
            c.line((0.2, 0.12), (0.2, 0.88));
            let wave: Vec<P> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    (0.2 + 0.68 * t, 0.5 - 0.28 * (t * 2.0 * PI).sin())
                })
                .collect();
            c.polyline(&wave, false);
        }
        ObjectKindTag::PictureField => {
            // A picture: its frame, a hill and a sun.
            let frame = [(0.1, 0.18), (0.9, 0.18), (0.9, 0.82), (0.1, 0.82)];
            c.polyline(&frame, true);
            let hill = [
                (0.1, 0.82),
                (0.42, 0.44),
                (0.62, 0.64),
                (0.74, 0.54),
                (0.9, 0.72),
                (0.9, 0.82),
            ];
            c.fill_with(&hill, soft);
            c.polyline(&hill[..5], false);
            c.disc((0.7, 0.34), 0.07);
        }
        // Step 18.5's effectors.
        ObjectKindTag::PictureEffector => {
            // A framed picture of a hill under a sun.
            let frame = [(0.1, 0.18), (0.9, 0.18), (0.9, 0.82), (0.1, 0.82)];
            c.polyline(&frame, true);
            let hill = [
                (0.1, 0.82),
                (0.38, 0.45),
                (0.58, 0.66),
                (0.72, 0.52),
                (0.9, 0.72),
                (0.9, 0.82),
            ];
            c.fill_with(&hill, soft);
            c.polyline(&hill, false);
            c.disc((0.7, 0.34), 0.07);
        }
        ObjectKindTag::FormulaEffector => {
            // A wave over an axis.
            c.line((0.08, 0.5), (0.92, 0.5));
            let wave: Vec<P> = (0..=24)
                .map(|i| {
                    let t = i as f32 / 24.0;
                    (0.08 + 0.84 * t, 0.5 - 0.3 * (t * TAU).sin())
                })
                .collect();
            c.polyline(&wave, false);
        }
        ObjectKindTag::StepEffector => {
            // Stairs rising to the right.
            let stairs = [
                (0.1, 0.88),
                (0.1, 0.7),
                (0.3, 0.7),
                (0.3, 0.5),
                (0.5, 0.5),
                (0.5, 0.3),
                (0.7, 0.3),
                (0.7, 0.12),
                (0.9, 0.12),
                (0.9, 0.88),
            ];
            c.fill_with(&stairs, soft);
            c.polyline(&stairs, true);
        }
        ObjectKindTag::TimeEffector => {
            // A clock.
            c.disc_with((0.5, 0.5), 0.4, soft);
            c.circle((0.5, 0.5), 0.4);
            c.line((0.5, 0.5), (0.5, 0.22));
            c.line((0.5, 0.5), (0.7, 0.6));
        }
        ObjectKindTag::LookAtEffector => {
            // An eye.
            c.fill_with(
                &[(0.08, 0.5), (0.3, 0.3), (0.7, 0.3), (0.92, 0.5), (0.7, 0.7), (0.3, 0.7)],
                soft,
            );
            c.polyline(
                &[(0.08, 0.5), (0.3, 0.3), (0.7, 0.3), (0.92, 0.5), (0.7, 0.7), (0.3, 0.7)],
                true,
            );
            c.disc((0.5, 0.5), 0.13);
        }
        ObjectKindTag::SpacingEffector => {
            // Two balls pushed apart.
            c.disc_with((0.28, 0.5), 0.17, soft);
            c.circle((0.28, 0.5), 0.17);
            c.disc_with((0.72, 0.5), 0.17, soft);
            c.circle((0.72, 0.5), 0.17);
            c.polyline(&[(0.16, 0.16), (0.04, 0.22), (0.16, 0.28)], false);
            c.polyline(&[(0.84, 0.72), (0.96, 0.78), (0.84, 0.84)], false);
        }
        ObjectKindTag::VolumeEffector => {
            // A box with a dot inside.
            c.fill_with(&[(0.5, 0.1), (0.88, 0.3), (0.5, 0.5), (0.12, 0.3)], soft);
            c.polyline(
                &[
                    (0.5, 0.1),
                    (0.88, 0.3),
                    (0.88, 0.7),
                    (0.5, 0.9),
                    (0.12, 0.7),
                    (0.12, 0.3),
                ],
                true,
            );
            c.line((0.5, 0.5), (0.5, 0.9));
            c.disc((0.5, 0.62), 0.08);
        }
        ObjectKindTag::AlongSplineEffector => {
            // Dots along a curve.
            let curve: Vec<P> = (0..=20)
                .map(|i| {
                    let t = i as f32 / 20.0;
                    (0.08 + 0.84 * t, 0.5 + 0.28 * (t * PI * 2.0).sin())
                })
                .collect();
            c.polyline(&curve, false);
            for i in [2usize, 7, 13, 18] {
                c.disc(curve[i], 0.07);
            }
        }
        ObjectKindTag::CopyFromEffector => {
            // A square and its copy.
            let back = [(0.1, 0.1), (0.6, 0.1), (0.6, 0.6), (0.1, 0.6)];
            c.polyline(&back, true);
            let front = [(0.4, 0.4), (0.9, 0.4), (0.9, 0.9), (0.4, 0.9)];
            c.fill_with(&front, soft);
            c.polyline(&front, true);
        }
        ObjectKindTag::RandomEffector => {
            // A die: five dots.
            let face = [(0.14, 0.14), (0.86, 0.14), (0.86, 0.86), (0.14, 0.86)];
            c.fill_with(&face, soft);
            c.polyline(&face, true);
            for dot in [(0.32, 0.32), (0.68, 0.32), (0.5, 0.5), (0.32, 0.68), (0.68, 0.68)] {
                c.disc(dot, 0.06);
            }
        }
        ObjectKindTag::Matrix => {
            // A grid of small axes.
            for (x, y) in [(0.2, 0.3), (0.55, 0.3), (0.2, 0.7), (0.55, 0.7)] {
                c.line((x, y), (x + 0.25, y));
                c.line((x, y), (x, y - 0.22));
                c.disc((x, y), 0.05);
            }
        }
        ObjectKindTag::TextClones => {
            // Two block letters, the second lifted.
            let t = [
                (0.08, 0.3),
                (0.46, 0.3),
                (0.46, 0.42),
                (0.33, 0.42),
                (0.33, 0.9),
                (0.21, 0.9),
                (0.21, 0.42),
                (0.08, 0.42),
            ];
            c.fill_with(&t, soft);
            c.polyline(&t, true);
            let l = [
                (0.58, 0.1),
                (0.7, 0.1),
                (0.7, 0.58),
                (0.92, 0.58),
                (0.92, 0.7),
                (0.58, 0.7),
            ];
            c.fill_with(&l, soft);
            c.polyline(&l, true);
        }
        ObjectKindTag::DelayEffector => {
            // A square and two fading copies behind it.
            for (i, x) in [0.06f32, 0.26, 0.46].into_iter().enumerate() {
                let square = [(x, 0.32), (x + 0.42, 0.32), (x + 0.42, 0.74), (x, 0.74)];
                if i == 2 {
                    c.fill_with(&square, soft);
                }
                c.polyline(&square, true);
            }
        }
        ObjectKindTag::Trails => {
            // A ball trailing a curve.
            let curve: Vec<P> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    (0.08 + 0.62 * t, 0.82 - 0.5 * t + 0.12 * (t * PI * 2.0).sin())
                })
                .collect();
            c.polyline(&curve, false);
            c.disc_with((0.76, 0.28), 0.14, soft);
            c.circle((0.76, 0.28), 0.14);
        }
        ObjectKindTag::Fracture => {
            // A square broken into three shards, drifting apart.
            let shards: [&[(f32, f32)]; 3] = [
                &[(0.1, 0.1), (0.55, 0.1), (0.4, 0.45), (0.1, 0.55)],
                &[(0.62, 0.14), (0.9, 0.14), (0.9, 0.6), (0.48, 0.5)],
                &[(0.08, 0.64), (0.44, 0.54), (0.88, 0.68), (0.88, 0.9), (0.08, 0.9)],
            ];
            for shard in shards {
                c.fill_with(shard, soft);
                c.polyline(shard, true);
            }
        }
        ObjectKindTag::Cloner => {
            // Three squares in a rising row: one shape, repeated.
            for i in 0..3 {
                let (x, y) = (0.08 + 0.28 * i as f32, 0.6 - 0.25 * i as f32);
                let square = [(x, y), (x + 0.3, y), (x + 0.3, y + 0.3), (x, y + 0.3)];
                c.fill_with(&square, soft);
                c.polyline(&square, true);
            }
        }
        ObjectKindTag::Loft => {
            // Three sections, large to small, with the skin's outline over them.
            let skin = [
                (0.1, 0.84),
                (0.2, 0.5),
                (0.36, 0.16),
                (0.64, 0.16),
                (0.8, 0.5),
                (0.9, 0.84),
            ];
            c.fill_with(&skin, soft);
            c.line((0.1, 0.84), (0.2, 0.5));
            c.line((0.2, 0.5), (0.36, 0.16));
            c.line((0.9, 0.84), (0.8, 0.5));
            c.line((0.8, 0.5), (0.64, 0.16));
            c.ellipse((0.5, 0.84), (0.4, 0.09));
            c.ellipse((0.5, 0.5), (0.3, 0.07));
            c.ellipse((0.5, 0.16), (0.14, 0.05));
        }
        ObjectKindTag::Text => {
            // A serif "T" with control points at its corners.
            let thick = Stroke::new(c.stroke.width * 1.6, c.color);
            c.polyline_stroke(&[(0.16, 0.26), (0.16, 0.14), (0.84, 0.14), (0.84, 0.26)], false, thick);
            c.polyline_stroke(&[(0.5, 0.14), (0.5, 0.86)], false, thick);
            c.line((0.36, 0.86), (0.64, 0.86));
            for p in [(0.16, 0.26), (0.84, 0.26), (0.36, 0.86), (0.64, 0.86)] {
                c.disc(p, 0.055);
            }
        }
        ObjectKindTag::Bend => {
            // A bar bent through a quarter turn inside its faint box.
            c.rect_stroke((0.1, 0.1), (0.9, 0.9), soft);
            let arc = |radius: f32| -> Vec<P> {
                (0..=12)
                    .map(|i| {
                        let a = PI + 0.5 * PI * i as f32 / 12.0;
                        (0.9 + radius * a.cos(), 0.9 + radius * a.sin())
                    })
                    .collect()
            };
            let (outer, inner) = (arc(0.68), arc(0.46));
            let mut band = outer.clone();
            band.extend(inner.iter().rev());
            c.fill_with(&band, soft);
            c.polyline(&outer, false);
            c.polyline(&inner, false);
            c.line((0.22, 0.9), (0.44, 0.9));
            c.line((0.9, 0.22), (0.9, 0.44));
        }
        ObjectKindTag::Twist => {
            // A ribbon wound about a vertical axis.
            c.rect_stroke((0.1, 0.1), (0.9, 0.9), soft);
            let strand = |phase: f32| -> Vec<P> {
                (0..=16)
                    .map(|i| {
                        let t = i as f32 / 16.0;
                        (0.5 + 0.3 * (PI * 1.5 * t + phase).sin(), 0.88 - 0.76 * t)
                    })
                    .collect()
            };
            c.polyline(&strand(0.0), false);
            c.polyline(&strand(PI), false);
        }
        ObjectKindTag::Taper => {
            // A column narrowing to the top.
            c.rect_stroke((0.1, 0.1), (0.9, 0.9), soft);
            let outline = [(0.24, 0.88), (0.76, 0.88), (0.6, 0.14), (0.4, 0.14)];
            c.fill_with(&outline, soft);
            c.polyline(&outline, true);
        }
        ObjectKindTag::Bulge => {
            // A barrel: a column swelling in the middle.
            c.rect_stroke((0.1, 0.1), (0.9, 0.9), soft);
            let side = |sign: f32| -> Vec<P> {
                (0..=12)
                    .map(|i| {
                        let t = i as f32 / 12.0;
                        (0.5 + sign * (0.18 + 0.2 * (PI * t).sin()), 0.88 - 0.76 * t)
                    })
                    .collect()
            };
            let mut outline = side(-1.0);
            outline.extend(side(1.0).into_iter().rev());
            c.fill_with(&outline, soft);
            c.polyline(&outline, true);
        }
        ObjectKindTag::Wrap => {
            // A band laid round a drum.
            c.ellipse((0.5, 0.2), (0.32, 0.1));
            c.line((0.18, 0.2), (0.18, 0.8));
            c.line((0.82, 0.2), (0.82, 0.8));
            let around = |y: f32| -> Vec<P> {
                (0..=12)
                    .map(|i| {
                        let a = PI * i as f32 / 12.0;
                        (0.5 + 0.32 * a.cos(), y + 0.1 * a.sin())
                    })
                    .collect()
            };
            let (top, bottom) = (around(0.42), around(0.6));
            let mut band = top.clone();
            band.extend(bottom.iter().rev());
            c.fill_with(&band, soft);
            c.polyline(&top, false);
            c.polyline(&bottom, false);
            c.polyline(&around(0.8), false);
        }
        ObjectKindTag::FollowSpline => {
            // A path with a block bent along it.
            let path: Vec<P> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    (0.1 + 0.8 * t, 0.62 - 0.3 * (PI * t).sin())
                })
                .collect();
            let lifted: Vec<P> = path[4..13].iter().map(|&(x, y)| (x, y - 0.14)).collect();
            let mut block = path[4..13].to_vec();
            block.extend(lifted.iter().rev());
            c.fill_with(&block, soft);
            c.polyline(&block, true);
            c.polyline(&path, false);
        }
        ObjectKindTag::Displace => {
            // A surface pushed into bumps.
            let ground: Vec<P> = (0..=20)
                .map(|i| {
                    let t = i as f32 / 20.0;
                    (0.1 + 0.8 * t, 0.62 - 0.16 * (TAU * 1.5 * t).sin().max(0.0))
                })
                .collect();
            let mut area = ground.clone();
            area.extend([(0.9, 0.86), (0.1, 0.86)]);
            c.fill_with(&area, soft);
            c.polyline(&ground, false);
            c.line((0.1, 0.86), (0.9, 0.86));
            c.line((0.3, 0.3), (0.3, 0.16));
            c.line((0.3, 0.16), (0.25, 0.22));
            c.line((0.3, 0.16), (0.35, 0.22));
        }
        ObjectKindTag::ProjectToSurface => {
            // Points dropped onto a curved surface.
            let surface: Vec<P> = (0..=16)
                .map(|i| {
                    let a = PI * (0.15 + 0.7 * i as f32 / 16.0);
                    (0.5 - 0.46 * a.cos(), 1.2 - 0.46 * a.sin())
                })
                .collect();
            let mut shell = surface.clone();
            shell.extend([(0.9, 0.92), (0.1, 0.92)]);
            c.fill_with(&shell, soft);
            c.polyline(&surface, false);
            for x in [0.3, 0.5, 0.7] {
                c.disc((x, 0.12), 0.05);
                c.line((x, 0.2), (x, 0.6));
            }
        }
        ObjectKindTag::Smooth => {
            // A jagged line over the smooth one it becomes.
            c.polyline(
                &[
                    (0.1, 0.38),
                    (0.24, 0.2),
                    (0.36, 0.42),
                    (0.5, 0.16),
                    (0.64, 0.4),
                    (0.76, 0.18),
                    (0.9, 0.36),
                ],
                false,
            );
            let smooth: Vec<P> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    (0.1 + 0.8 * t, 0.72 - 0.08 * (TAU * t).sin())
                })
                .collect();
            let mut area = smooth.clone();
            area.extend([(0.9, 0.9), (0.1, 0.9)]);
            c.fill_with(&area, soft);
            c.polyline(&smooth, false);
        }
        ObjectKindTag::PointOffsets => {
            // A bent line with one point pulled off it.
            let bent = [(0.1, 0.75), (0.35, 0.55), (0.65, 0.55), (0.9, 0.75)];
            c.polyline(&bent, false);
            c.line((0.5, 0.55), (0.5, 0.22));
            c.arrow_head((0.5, 0.18), (0.0, -1.0), 0.12);
            c.disc((0.5, 0.55), 0.06);
            c.fill_with(&[(0.1, 0.9), (0.9, 0.9), (0.9, 0.82), (0.1, 0.82)], soft);
        }
        ObjectKindTag::Skin => {
            // A bent limb around its two bones.
            let outline = [
                (0.1, 0.36),
                (0.52, 0.36),
                (0.7, 0.1),
                (0.94, 0.24),
                (0.66, 0.68),
                (0.1, 0.68),
            ];
            c.fill_with(&outline, soft);
            c.polyline(&outline, true);
            c.line((0.2, 0.52), (0.56, 0.52));
            c.line((0.56, 0.52), (0.78, 0.24));
            c.disc((0.56, 0.52), 0.07);
        }
        ObjectKindTag::Explode => {
            // Pieces flying out from a centre.
            for i in 0..6 {
                let a = TAU * i as f32 / 6.0 + 0.3;
                let (s, co) = a.sin_cos();
                let at = (0.5 + co * 0.3, 0.5 + s * 0.3);
                let piece = [
                    (at.0 + co * 0.1, at.1 + s * 0.1),
                    (at.0 - s * 0.07, at.1 + co * 0.07),
                    (at.0 + s * 0.07, at.1 - co * 0.07),
                ];
                c.fill_with(&piece, soft);
                c.polyline(&piece, true);
                c.line((0.5 + co * 0.08, 0.5 + s * 0.08), (0.5 + co * 0.17, 0.5 + s * 0.17));
            }
        }
        ObjectKindTag::Ffd => {
            // A 3 × 3 lattice with one point pulled out.
            let at = |i: usize, j: usize| -> P {
                let (x, y) = (0.16 + 0.34 * i as f32, 0.16 + 0.34 * j as f32);
                if (i, j) == (2, 0) { (x + 0.02, y - 0.06) } else { (x, y) }
            };
            for j in 0..3 {
                c.polyline(&[at(0, j), at(1, j), at(2, j)], false);
            }
            for i in 0..3 {
                c.polyline(&[at(i, 0), at(i, 1), at(i, 2)], false);
            }
            for j in 0..3 {
                for i in 0..3 {
                    c.disc(at(i, j), 0.05);
                }
            }
        }
        ObjectKindTag::Light => {
            c.disc((0.5, 0.5), 0.19);
            for i in 0..8 {
                let a = TAU * i as f32 / 8.0;
                let (s, co) = a.sin_cos();
                c.line((0.5 + co * 0.29, 0.5 + s * 0.29), (0.5 + co * 0.44, 0.5 + s * 0.44));
            }
        }
        // The sun rising over the horizon, under the sky's dome.
        ObjectKindTag::Sky => {
            let dome: Vec<P> = (0..=16)
                .map(|i| {
                    let a = PI * i as f32 / 16.0;
                    (0.5 - 0.42 * a.cos(), 0.7 - 0.5 * a.sin())
                })
                .collect();
            c.polyline(&dome, false);
            c.line((0.04, 0.7), (0.96, 0.7));
            c.disc((0.5, 0.7), 0.15);
        }
        // A globe: the picture all round.
        ObjectKindTag::Environment => {
            c.circle((0.5, 0.5), 0.4);
            c.line((0.1, 0.5), (0.9, 0.5));
            let meridian: Vec<P> = (0..=16)
                .map(|i| {
                    let a = PI * i as f32 / 16.0;
                    (0.5 + 0.17 * a.sin(), 0.5 - 0.4 * a.cos())
                })
                .collect();
            c.polyline(&meridian, false);
            let other: Vec<P> = meridian.iter().map(|&(x, y)| (1.0 - x, y)).collect();
            c.polyline(&other, false);
            c.line((0.18, 0.3), (0.82, 0.3));
            c.line((0.18, 0.7), (0.82, 0.7));
        }
        // Splines: the curve, with dots on its control points.
        ObjectKindTag::Circle => {
            c.circle((0.5, 0.5), 0.36);
            for p in [(0.86, 0.5), (0.5, 0.14), (0.14, 0.5), (0.5, 0.86)] {
                c.disc(p, 0.065);
            }
        }
        ObjectKindTag::Rectangle => {
            let corners = [(0.14, 0.24), (0.86, 0.24), (0.86, 0.76), (0.14, 0.76)];
            c.polyline(&corners, true);
            for p in corners {
                c.disc(p, 0.065);
            }
        }
        ObjectKindTag::Arc => {
            let arc: Vec<P> = (0..=16)
                .map(|i| {
                    let a = PI * (0.1 + 0.8 * i as f32 / 16.0);
                    (0.5 + 0.38 * a.cos(), 0.72 - 0.38 * a.sin())
                })
                .collect();
            c.polyline(&arc, false);
            if let (Some(&first), Some(&last)) = (arc.first(), arc.last()) {
                c.disc(first, 0.065);
                c.disc(last, 0.065);
            }
        }
        ObjectKindTag::NSide => {
            let hexagon: Vec<P> = (0..6)
                .map(|i| {
                    let a = PI / 2.0 + TAU * i as f32 / 6.0;
                    (0.5 + 0.38 * a.cos(), 0.5 - 0.38 * a.sin())
                })
                .collect();
            c.polyline(&hexagon, true);
        }
        ObjectKindTag::Star => {
            let star: Vec<P> = (0..10)
                .map(|i| {
                    let a = PI / 2.0 + PI * i as f32 / 5.0;
                    let r = if i % 2 == 0 { 0.42 } else { 0.18 };
                    (0.5 + r * a.cos(), 0.54 - r * a.sin())
                })
                .collect();
            c.polyline(&star, true);
        }
        ObjectKindTag::Helix => {
            // A coil seen from the side.
            let coil: Vec<P> = (0..=48)
                .map(|i| {
                    let t = i as f32 / 48.0;
                    (
                        0.5 + 0.3 * (t * TAU * 3.0).cos(),
                        0.86 - 0.72 * t + 0.07 * (t * TAU * 3.0).sin(),
                    )
                })
                .collect();
            c.polyline(&coil, false);
        }
        ObjectKindTag::Flower => {
            let flower: Vec<P> = (0..=60)
                .map(|i| {
                    let a = TAU * i as f32 / 60.0;
                    let r = 0.2 + 0.22 * (3.0 * a).cos().abs();
                    (0.5 + r * a.cos(), 0.5 - r * a.sin())
                })
                .collect();
            c.polyline(&flower, true);
        }
        ObjectKindTag::Spline => {
            // A free curve through three points, the middle one's tangent shown.
            let curve: Vec<P> = (0..=24)
                .map(|i| {
                    let t = i as f32 / 24.0;
                    (0.12 + 0.76 * t, 0.62 - 0.34 * (t * PI).sin() + 0.16 * (t * TAU).sin())
                })
                .collect();
            c.polyline(&curve, false);
            c.line((0.24, 0.22), (0.76, 0.42));
            for p in [(0.12, 0.62), (0.5, 0.32), (0.88, 0.62)] {
                c.disc(p, 0.065);
            }
            c.disc((0.24, 0.22), 0.045);
            c.disc((0.76, 0.42), 0.045);
        }
        ObjectKindTag::Plugin => {
            // A cog: whatever a plugin makes.
            let cog: Vec<P> = (0..48)
                .map(|i| {
                    let a = TAU * i as f32 / 48.0;
                    let r = if (i / 3) % 2 == 0 { 0.4 } else { 0.31 };
                    (0.5 + r * a.cos(), 0.5 - r * a.sin())
                })
                .collect();
            c.fill_with(&cog, soft);
            c.polyline(&cog, true);
            let hole: Vec<P> = (0..16)
                .map(|i| {
                    let a = TAU * i as f32 / 16.0;
                    (0.5 + 0.12 * a.cos(), 0.5 - 0.12 * a.sin())
                })
                .collect();
            c.polyline(&hole, true);
        }
    }
}

/// Maps unit-square coordinates into the icon rect.
struct Canvas<'a> {
    painter: &'a Painter,
    rect: Rect,
    color: Color32,
    stroke: Stroke,
}

type P = (f32, f32);

impl Canvas<'_> {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.rect.min + vec2(x * self.rect.width(), y * self.rect.height())
    }

    fn v(&self, x: f32, y: f32) -> Vec2 {
        vec2(x * self.rect.width(), y * self.rect.height())
    }

    fn pts(&self, points: &[P]) -> Vec<Pos2> {
        points.iter().map(|&(x, y)| self.p(x, y)).collect()
    }

    fn line(&self, a: P, b: P) {
        self.painter
            .line_segment([self.p(a.0, a.1), self.p(b.0, b.1)], self.stroke);
    }

    fn polyline(&self, points: &[P], closed: bool) {
        self.polyline_stroke(points, closed, self.stroke);
    }

    fn polyline_stroke(&self, points: &[P], closed: bool, stroke: Stroke) {
        let pts = self.pts(points);
        self.painter.add(if closed {
            Shape::closed_line(pts, stroke)
        } else {
            Shape::line(pts, stroke)
        });
    }

    /// Filled convex polygon in the icon colour.
    fn fill(&self, points: &[P]) {
        self.fill_with(points, self.color);
    }

    fn fill_with(&self, points: &[P], color: Color32) {
        self.painter
            .add(Shape::convex_polygon(self.pts(points), color, Stroke::NONE));
    }

    fn circle(&self, center: P, r: f32) {
        self.painter
            .circle_stroke(self.p(center.0, center.1), r * self.rect.width(), self.stroke);
    }

    fn disc(&self, center: P, r: f32) {
        self.disc_with(center, r, self.color);
    }

    fn disc_with(&self, center: P, r: f32, color: Color32) {
        self.painter
            .circle_filled(self.p(center.0, center.1), r * self.rect.width(), color);
    }

    fn ellipse(&self, center: P, radius: P) {
        let thin = Stroke::new(self.stroke.width * 0.8, self.stroke.color);
        self.painter.add(Shape::ellipse_stroke(
            self.p(center.0, center.1),
            self.v(radius.0, radius.1),
            thin,
        ));
    }

    fn rect_fill(&self, min: P, max: P, color: Color32) {
        let r = Rect::from_min_max(self.p(min.0, min.1), self.p(max.0, max.1));
        self.painter.rect_filled(r, CornerRadius::same(1), color);
    }

    fn rect_stroke(&self, min: P, max: P, color: Color32) {
        let r = Rect::from_min_max(self.p(min.0, min.1), self.p(max.0, max.1));
        self.painter.rect_stroke(
            r,
            CornerRadius::same(1),
            Stroke::new(self.stroke.width, color),
            StrokeKind::Inside,
        );
    }

    /// Arc from angle `a0` to `a1` (radians, screen space: y points down).
    /// Returns the end point and the direction of travel there.
    fn arc_points(&self, center: P, r: f32, a0: f32, a1: f32) -> (Pos2, Vec2) {
        const SEGMENTS: usize = 24;
        let pts: Vec<Pos2> = (0..=SEGMENTS)
            .map(|i| {
                let a = a0 + (a1 - a0) * i as f32 / SEGMENTS as f32;
                self.p(center.0 + r * a.cos(), center.1 + r * a.sin())
            })
            .collect();
        let end = *pts.last().unwrap_or(&self.rect.center());
        let sign = (a1 - a0).signum();
        let dir = vec2(-a1.sin(), a1.cos()) * sign;
        self.painter.add(Shape::line(pts, self.stroke));
        (end, dir)
    }

    /// Filled arrow head with its tip at `tip` (unit coords), pointing along `dir`.
    fn arrow_head(&self, tip: P, dir: P, size: f32) {
        self.arrow_head_at((self.p(tip.0, tip.1), vec2(dir.0, dir.1)), size);
    }

    fn arrow_head_at(&self, (tip, dir): (Pos2, Vec2), size: f32) {
        let d = dir.normalized() * size * self.rect.width();
        let n = d.rot90() * 0.6;
        let base = tip - d;
        self.painter.add(Shape::convex_polygon(
            vec![tip, base + n, base - n],
            self.color,
            Stroke::NONE,
        ));
    }
}

/// Tag icons: a smooth curve over a faceted one (Phong), a padlock (Protection),
/// a sight (Target), a lit ball (Material; painted in the material's colour), a
/// ball over a floor (Dynamics).
fn paint_tag(c: &Canvas<'_>, kind: TagKind, soft: Color32) {
    match kind {
        TagKind::VertexColour | TagKind::VertexMap => {
            // Points of a grid, larger where the weight is higher.
            for (i, r) in [0.05f32, 0.08, 0.11, 0.07, 0.1, 0.13, 0.09, 0.12, 0.15]
                .into_iter()
                .enumerate()
            {
                let (x, y) = ((i % 3) as f32, (i / 3) as f32);
                c.disc((0.2 + 0.3 * x, 0.2 + 0.3 * y), r);
            }
            c.fill_with(&[(0.1, 0.9), (0.9, 0.9), (0.9, 0.82), (0.1, 0.82)], soft);
        }
        TagKind::Sculpt => {
            c.polyline(
                &[
                    (0.06, 0.78),
                    (0.24, 0.67),
                    (0.39, 0.37),
                    (0.55, 0.32),
                    (0.7, 0.6),
                    (0.94, 0.74),
                ],
                false,
            );
            c.polyline(&[(0.15, 0.89), (0.85, 0.89)], false);
            c.disc((0.5, 0.16), 0.09);
        }
        TagKind::Weights => {
            // Two joints and the point between them, tied to both.
            c.line((0.18, 0.8), (0.5, 0.24));
            c.line((0.82, 0.8), (0.5, 0.24));
            c.disc((0.5, 0.24), 0.13);
            c.circle((0.18, 0.8), 0.1);
            c.circle((0.82, 0.8), 0.1);
            c.fill_with(&[(0.34, 0.76), (0.66, 0.76), (0.66, 0.84), (0.34, 0.84)], soft);
        }
        TagKind::CloneSelection => {
            // Three small cubes in a row, the middle one picked (filled).
            for (i, x) in [0.08f32, 0.38, 0.68].into_iter().enumerate() {
                let square = [(x, 0.4), (x + 0.24, 0.4), (x + 0.24, 0.64), (x, 0.64)];
                if i == 1 {
                    c.fill_with(&square, soft);
                }
                c.polyline(&square, true);
            }
            c.polyline(&[(0.34, 0.24), (0.66, 0.24), (0.66, 0.8), (0.34, 0.8)], true);
        }
        TagKind::Phong => {
            c.polyline(&[(0.1, 0.8), (0.3, 0.42), (0.7, 0.42), (0.9, 0.8)], false);
            let curve: Vec<P> = (0..=16)
                .map(|i| {
                    let a = PI * i as f32 / 16.0;
                    (0.5 - 0.4 * a.cos(), 0.62 - 0.42 * a.sin())
                })
                .collect();
            c.polyline_stroke(&curve, false, Stroke::new(c.stroke.width * 1.3, c.color));
            c.fill_with(&[(0.1, 0.8), (0.9, 0.8), (0.9, 0.9), (0.1, 0.9)], soft);
        }
        TagKind::Protection => {
            c.rect_fill((0.18, 0.45), (0.82, 0.9), c.color);
            let shackle: Vec<P> = (0..=12)
                .map(|i| {
                    let a = PI + PI * i as f32 / 12.0;
                    (0.5 + 0.22 * a.cos(), 0.45 + 0.28 * a.sin())
                })
                .collect();
            c.polyline_stroke(&shackle, false, Stroke::new(c.stroke.width * 1.4, c.color));
            c.disc_with((0.5, 0.64), 0.07, soft);
        }
        TagKind::Target => {
            c.circle((0.5, 0.5), 0.34);
            c.disc((0.5, 0.5), 0.1);
            for (a, b) in [
                ((0.5, 0.04), (0.5, 0.26)),
                ((0.5, 0.74), (0.5, 0.96)),
                ((0.04, 0.5), (0.26, 0.5)),
                ((0.74, 0.5), (0.96, 0.5)),
            ] {
                c.line(a, b);
            }
        }
        TagKind::Ik => {
            // A bent leg, its foot on the goal.
            let leg = [(0.3, 0.12), (0.66, 0.44), (0.4, 0.8)];
            c.polyline_stroke(&leg, false, Stroke::new(c.stroke.width * 1.6, c.color));
            c.disc(leg[0], 0.09);
            c.disc(leg[1], 0.09);
            let at = leg[2];
            c.circle(at, 0.15);
            c.disc(at, 0.06);
        }
        TagKind::Constraint => {
            // Two links of a chain.
            for x in [0.33, 0.67] {
                let link: Vec<P> = (0..=20)
                    .map(|i| {
                        let a = 2.0 * PI * i as f32 / 20.0;
                        (x + 0.26 * a.cos(), 0.5 + 0.17 * a.sin())
                    })
                    .collect();
                c.polyline_stroke(&link, false, Stroke::new(c.stroke.width * 1.4, c.color));
            }
        }
        TagKind::AlongPath => {
            // A winding path with the object on it, both ends marked.
            let path: Vec<P> = (0..=20)
                .map(|i| {
                    let t = i as f32 / 20.0;
                    (0.1 + 0.8 * t, 0.5 - 0.3 * (t * 2.0 * PI).sin())
                })
                .collect();
            c.polyline_stroke(&path, false, Stroke::new(c.stroke.width * 1.3, c.color));
            c.disc_with(path[0], 0.07, soft);
            c.disc_with(path[20], 0.07, soft);
            c.disc((0.5, 0.5), 0.16);
        }
        TagKind::Material => {
            c.disc((0.5, 0.5), 0.42);
            c.disc_with((0.38, 0.36), 0.12, Color32::from_white_alpha(150));
        }
        TagKind::Dynamics => {
            // A ball falling onto a floor, with speed lines.
            c.fill_with(&[(0.08, 0.82), (0.92, 0.82), (0.92, 0.94), (0.08, 0.94)], soft);
            c.disc((0.5, 0.5), 0.2);
            for x in [0.38, 0.5, 0.62] {
                c.line((x, 0.06), (x, 0.22));
            }
        }
    }
}

/// A material preview: a ball in `colour` (linear RGB), lit from the upper left,
/// in `rect`.
pub fn paint_material_ball(painter: &Painter, rect: Rect, colour: [f32; 3]) {
    let radius = rect.width().min(rect.height()) * 0.5;
    let centre = rect.center();
    // Rings from the rim inwards, brighter towards the light.
    let rings = 14;
    for k in 0..rings {
        let t = k as f32 / rings as f32;
        let shade = 0.35 + 0.75 * t;
        let lit = colour.map(|c| (c * shade).min(1.0));
        let offset = vec2(-0.22, -0.25) * radius * t;
        painter.circle_filled(centre + offset, radius * (1.0 - t * 0.85), linear(lit));
    }
    painter.circle_filled(
        centre + vec2(-0.35, -0.38) * radius,
        radius * 0.13,
        Color32::from_white_alpha(120),
    );
    painter.circle_stroke(centre, radius, Stroke::new(1.0, Color32::from_black_alpha(140)));
}

/// Linear RGB as an egui colour (which is sRGB).
#[must_use]
pub fn linear(colour: [f32; 3]) -> Color32 {
    let [r, g, b] = colour.map(|c| c.clamp(0.0, 1.0));
    Color32::from(egui::Rgba::from_rgb(r, g, b))
}

/// Paints an icon into a `size × size` square centred on `center`.
pub fn paint_centered(painter: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    paint(painter, Rect::from_center_size(center, Vec2::splat(size)), icon, color);
}

/// Brush profiles and directions in the same unit square as the other tools.
fn paint_brush(c: &Canvas<'_>, brush: grid4d_geom::sculpt::Brush, soft: Color32) {
    use grid4d_geom::sculpt::Brush;
    let rise = [
        (0.06, 0.77),
        (0.24, 0.72),
        (0.38, 0.48),
        (0.5, 0.42),
        (0.62, 0.48),
        (0.76, 0.72),
        (0.94, 0.77),
    ];
    let arrow = |x: f32, y: f32, sign: f32| {
        c.line((x, y), (x, y + sign * 0.29));
        c.polyline(
            &[(x - 0.12, y + sign * 0.12), (x, y), (x + 0.12, y + sign * 0.12)],
            false,
        );
    };
    match brush {
        Brush::Draw => {
            c.polyline(&rise, false);
            arrow(0.5, 0.04, 1.);
        }
        Brush::Inflate => {
            c.circle((0.5, 0.5), 0.28);
            c.disc_with((0.5, 0.5), 0.26, soft);
            for (dx, dy) in [(0., 1.), (1., 0.), (0., -1.), (-1., 0.)] {
                c.line((0.5 + dx * 0.32, 0.5 + dy * 0.32), (0.5 + dx * 0.46, 0.5 + dy * 0.46));
            }
        }
        Brush::Smooth => {
            c.polyline(
                &[(0.06, 0.42), (0.25, 0.14), (0.44, 0.38), (0.68, 0.17), (0.94, 0.36)],
                false,
            );
            c.polyline(&[(0.06, 0.8), (0.32, 0.67), (0.56, 0.64), (0.94, 0.74)], false);
        }
        Brush::Grab => {
            c.circle((0.29, 0.69), 0.21);
            c.line((0.29, 0.69), (0.88, 0.1));
            c.polyline(&[(0.51, 0.1), (0.88, 0.1), (0.88, 0.47)], false);
        }
        Brush::Clay => {
            c.fill_with(&[(0.08, 0.81), (0.29, 0.29), (0.74, 0.29), (0.92, 0.81)], soft);
            c.polyline(&[(0.08, 0.81), (0.29, 0.29), (0.74, 0.29), (0.92, 0.81)], true);
            c.line((0.45, 0.31), (0.27, 0.8));
        }
        Brush::Layer => {
            for y in [0.26, 0.5, 0.74] {
                c.polyline(&[(0.08, y - 0.08), (0.5, y + 0.1), (0.92, y - 0.08)], false);
            }
        }
        Brush::Flatten => {
            c.line((0.06, 0.5), (0.94, 0.5));
            arrow(0.5, 0.39, -1.);
            arrow(0.5, 0.61, 1.);
        }
        Brush::Fill => {
            c.polyline(
                &[
                    (0.05, 0.36),
                    (0.26, 0.36),
                    (0.4, 0.8),
                    (0.6, 0.8),
                    (0.74, 0.36),
                    (0.95, 0.36),
                ],
                false,
            );
            arrow(0.5, 0.23, 1.);
        }
        Brush::Scrape => {
            c.polyline(&rise, false);
            c.line((0.08, 0.61), (0.92, 0.61));
            arrow(0.5, 0.33, -1.);
        }
        Brush::Pinch | Brush::Crease => {
            for x in [0.08, 0.92] {
                c.polyline(&[(x, 0.19), (0.5 + (x - 0.5) * 0.38, 0.47), (x, 0.75)], false);
            }
            if brush == Brush::Crease {
                c.polyline(&[(0.32, 0.12), (0.5, 0.88), (0.68, 0.12)], false);
            } else {
                c.disc((0.5, 0.47), 0.07);
            }
        }
        Brush::Mask => {
            c.polyline(&[(0.1, 0.2), (0.9, 0.2), (0.82, 0.68), (0.5, 0.9), (0.18, 0.68)], true);
            c.disc((0.35, 0.45), 0.09);
            c.disc((0.65, 0.45), 0.09);
        }
        Brush::Erase => {
            c.polyline(
                &[(0.1, 0.62), (0.62, 0.1), (0.92, 0.4), (0.46, 0.86), (0.34, 0.86)],
                true,
            );
            c.line((0.32, 0.4), (0.62, 0.7));
            c.line((0.34, 0.86), (0.94, 0.86));
        }
    }
}
