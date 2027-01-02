//! Local formula geometry in em, measured right and down from the top left.
use super::{Cap, Join, MathBox, MathPart, P, PathCmd, Rgba, Stroke};
use crate::font::math::{Faces, FontId, glyph_slot};

/// The final output of the layout engine: a flat list of drawing commands
/// with absolute coordinates, ready for platform renderers.
#[derive(Debug, Clone)]
pub struct MathLayout {
    /// Nominal baseline before expanding the visible area, in em.
    pub baseline: f64,
    /// Axis for aligning fallback glyphs, in em above the baseline.
    pub axis: f64,
    /// Drawing order, back to front.
    pub items: Vec<MathDraw>,
    /// Horizontal advance in em.
    pub width: f64,
    /// Height above the baseline after including visible ink.
    pub height: f64,
    /// Depth below the baseline after including visible ink.
    pub depth: f64,
}

/// A single drawing instruction with absolute position.
#[derive(Debug, Clone, PartialEq)]
pub enum MathDraw {
    /// Draw a glyph outline at the given position.
    Glyph {
        /// Horizontal position of the glyph origin in em.
        x: f64,
        /// Distance down to the glyph's baseline in em.
        y: f64,
        /// Glyph em size as a multiple of the formula em size.
        scale: f64,
        /// Math face used for glyph lookup.
        font: FontId,
        /// Unicode character after layout, before mapping it to a font slot.
        char_code: u32,
        /// Ink applied to the glyph outline.
        color: Rgba,
    },
    /// Draw a horizontal line (fraction bars, overlines, etc.).
    Line {
        /// Left end of the rule in em.
        x: f64,
        /// Distance down to the center line in em.
        y: f64,
        /// Horizontal span in em.
        width: f64,
        /// Full stroke width in em.
        thickness: f64,
        /// Ink applied to the rule.
        color: Rgba,
        /// If true, render as a dashed line (for \hdashline).
        dashed: bool,
    },
    /// Draw a filled rectangle.
    Rect {
        /// Left edge in em.
        x: f64,
        /// Top edge measured down from the formula origin in em.
        y: f64,
        /// Extent to the right in em.
        width: f64,
        /// Extent downward in em.
        height: f64,
        /// Interior paint.
        color: Rgba,
    },
    /// All contours of a path share a single nonzero fill or round stroke.
    Path {
        /// Horizontal offset of the contour origin in em.
        x: f64,
        /// Downward offset of the contour origin in em.
        y: f64,
        /// Contours in the path's local frame, in drawing order.
        commands: Vec<MathPath>,
        /// Fill with the nonzero winding rule. When false, use [`Self::OUTLINE_WIDTH`].
        fill: bool,
        /// Ink for the fill or stroke.
        color: Rgba,
    },
}

impl MathDraw {
    /// Stroke width of an unfilled outline, in em.
    pub const OUTLINE_WIDTH: f32 = 0.04;
    /// Both the ink and the gap of a dashed rule, in units of its thickness.
    pub const DASH_FACTOR: f32 = 3.0;

    /// An unfilled formula contour uses a solid round pen at the projected width.
    pub fn outline_stroke(color: Rgba, width: f32) -> Stroke {
        Stroke {
            color,
            width,
            cap: Cap::Round,
            join: Join::Round,
            miterlimit: 10.,
            dash: None,
            dashphase: 0.,
        }
    }
}

/// Local contour commands relative to the origin of a formula path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MathPath {
    /// Start a contour without drawing a segment.
    MoveTo {
        /// Start point, rightward in em.
        x: f64,
        /// Start point, downward in em.
        y: f64,
    },
    /// Draw a straight segment to the endpoint.
    LineTo {
        /// Endpoint, rightward in em.
        x: f64,
        /// Endpoint, downward in em.
        y: f64,
    },
    /// Draw a cubic Bézier segment.
    CubicTo {
        /// First control point, rightward in em.
        x1: f64,
        /// First control point, downward in em.
        y1: f64,
        /// Second control point, rightward in em.
        x2: f64,
        /// Second control point, downward in em.
        y2: f64,
        /// Endpoint, rightward in em.
        x: f64,
        /// Endpoint, downward in em.
        y: f64,
    },
    /// Draw a quadratic Bézier segment.
    QuadTo {
        /// Control point, rightward in em.
        x1: f64,
        /// Control point, downward in em.
        y1: f64,
        /// Endpoint, rightward in em.
        x: f64,
        /// Endpoint, downward in em.
        y: f64,
    },
    /// Join the current contour to its most recent [`Self::MoveTo`].
    Close,
}

impl MathPath {
    /// Apply the same coordinate transform to the endpoint and all controls.
    pub fn map_points(mut self, map: impl Fn(f64, f64) -> (f64, f64)) -> Self {
        let apply = |x: &mut f64, y: &mut f64| (*x, *y) = map(*x, *y);
        match &mut self {
            Self::MoveTo { x, y } | Self::LineTo { x, y } => apply(x, y),
            Self::QuadTo { x1, y1, x, y } => {
                apply(x1, y1);
                apply(x, y);
            }
            Self::CubicTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => {
                apply(x1, y1);
                apply(x2, y2);
                apply(x, y);
            }
            Self::Close => {}
        }
        self
    }
}

/// A formula laid out once: what it measures, and what it is made of.
#[derive(Debug)]
pub struct Typeset {
    /// Measured box, in logical pixels.
    pub metrics: MathBox,
    /// Drawable pieces, in the formula's own frame.
    pub parts: Vec<MathPart>,
}

/// A view of one formula instruction in baseline-relative, y-up logical pixels.
/// The font stays typed and the path borrows its original contours.
#[derive(Debug, Clone, Copy)]
pub enum ProjectedMathPart<'a> {
    /// A character at its baseline origin and scaled em size.
    Glyph {
        /// Glyph origin relative to the formula baseline.
        at: P,
        /// Local em size in logical pixels, including script scaling.
        size: f32,
        /// Face whose character map accepts `slot`.
        font: FontId,
        /// Character in the drawing, for example `𝑥`.
        ch: char,
        /// Character in the font's cmap, for example `x` in Math-Italic.
        slot: char,
        /// Ink applied to the glyph outline.
        color: Rgba,
    },
    /// Horizontal rule starting at the left end of its center line.
    Rule {
        /// Left endpoint in the baseline frame.
        at: P,
        /// Horizontal length in logical pixels.
        width: f32,
        /// Full stroke width in logical pixels.
        thickness: f32,
        /// Use equal dashes and gaps scaled by [`MathDraw::DASH_FACTOR`].
        dashed: bool,
        /// Ink applied to the rule.
        color: Rgba,
    },
    /// Filled rectangle with its bottom left corner at `at`.
    Rect {
        /// Bottom left in the baseline frame.
        at: P,
        /// Width and height in logical pixels.
        size: P,
        /// Interior paint.
        color: Rgba,
    },
    /// Contours sharing a fill or stroke.
    Path {
        /// Borrowed contours transformed into baseline coordinates on iteration.
        cmds: ProjectedMathPath<'a>,
        /// Fill the contours when true, stroke them otherwise.
        fill: bool,
        /// Stroke width in logical pixels, ignored for fills.
        width: f32,
        /// Ink for the fill or stroke.
        color: Rgba,
    },
}

/// A borrowed formula path projected one command at a time.
#[derive(Debug, Clone, Copy)]
pub struct ProjectedMathPath<'a> {
    commands: &'a [MathPath],
    x: f64,
    y: f64,
    ascent: f32,
    size: f32,
}

impl ProjectedMathPath<'_> {
    /// Project endpoints and control points relative to the formula baseline.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = PathCmd> + '_ {
        let at = |x: f64, y: f64| {
            P::new(
                (self.x + x) as f32 * self.size,
                (self.ascent - (self.y + y) as f32) * self.size,
            )
        };
        self.commands.iter().map(move |cmd| match *cmd {
            MathPath::MoveTo { x, y } => PathCmd::Move(at(x, y)),
            MathPath::LineTo { x, y } => PathCmd::Line(at(x, y)),
            MathPath::QuadTo { x1, y1, x, y } => PathCmd::Quad(at(x1, y1), at(x, y)),
            MathPath::CubicTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => PathCmd::Cubic(at(x1, y1), at(x2, y2), at(x, y)),
            MathPath::Close => PathCmd::Close,
        })
    }
}

impl From<ProjectedMathPart<'_>> for MathPart {
    fn from(part: ProjectedMathPart<'_>) -> Self {
        match part {
            ProjectedMathPart::Glyph {
                at,
                size,
                font,
                slot,
                color,
                ..
            } => Self::Glyph {
                at,
                size,
                face: font.as_str().to_owned(),
                ch: slot,
                color,
            },
            ProjectedMathPart::Rule {
                at,
                width,
                thickness,
                dashed,
                color,
            } => Self::Rule {
                at,
                width,
                thickness,
                dashed,
                color,
            },
            ProjectedMathPart::Rect { at, size, color } => {
                Self::Rect { at, size, color }
            }
            ProjectedMathPart::Path {
                cmds,
                fill,
                width,
                color,
            } => Self::Path {
                cmds: cmds.iter().collect(),
                fill,
                width,
                color,
            },
        }
    }
}

impl ProjectedMathPart<'_> {
    pub(super) fn geometry_is_finite(&self) -> bool {
        match self {
            Self::Glyph { at, size, .. } => at.is_finite() && size.is_finite(),
            Self::Rule {
                at,
                width,
                thickness,
                ..
            } => at.is_finite() && width.is_finite() && thickness.is_finite(),
            Self::Rect { at, size, .. } => at.is_finite() && size.is_finite(),
            Self::Path { cmds, width, .. } => {
                width.is_finite()
                    && cmds.iter().all(|cmd| match cmd {
                        PathCmd::Move(p) | PathCmd::Line(p) => p.is_finite(),
                        PathCmd::Quad(a, b) => a.is_finite() && b.is_finite(),
                        PathCmd::Cubic(a, b, c) => {
                            a.is_finite() && b.is_finite() && c.is_finite()
                        }
                        PathCmd::Close => true,
                    })
            }
        }
    }
}

impl MathLayout {
    /// Check the measured box and every projected instruction at this pixel size.
    pub fn geometry_is_finite(&self, size: f32) -> bool {
        let metrics = self.metrics(size);
        size.is_finite()
            && self.baseline.is_finite()
            && self.axis.is_finite()
            && metrics.width.is_finite()
            && metrics.ascent.is_finite()
            && metrics.descent.is_finite()
            && self.projected(size).all(|part| part.geometry_is_finite())
    }

    /// Extra space on the left and right, in em, for embedded glyphs and rectangles
    /// extending beyond the advance. These margins do not move anchors.
    pub fn horizontal_overhang(&self) -> (f64, f64) {
        self.horizontal_overhang_with(&Faces::default())
    }

    /// Horizontal ink margins in em, including glyphs from the drawing font.
    pub fn horizontal_overhang_with(&self, faces: &Faces<'_>) -> (f64, f64) {
        let (mut left, mut right) = (0_f64, self.width);
        for item in &self.items {
            let (start, end) = match item {
                MathDraw::Rect { x, width, .. } => (*x, x + width),
                MathDraw::Glyph {
                    x,
                    scale,
                    font,
                    char_code,
                    ..
                } => {
                    let Some([min, _, max, _]) = faces.glyph_bounds(*font, *char_code)
                    else {
                        continue;
                    };
                    (x + min * scale, x + max * scale)
                }
                _ => continue,
            };
            left = left.min(start);
            right = right.max(end);
        }
        (-left, right - self.width)
    }

    /// Project without allocating font names or intermediate path buffers.
    pub fn projected(&self, size: f32) -> impl Iterator<Item = ProjectedMathPart<'_>> {
        // The engine works in em, y down, with the top of the box at y = 0. Our
        // frame is y up with the origin on the baseline.
        let asc = self.height as f32;
        let px = move |v: f64| v as f32 * size;
        let up = move |v: f64| (asc - v as f32) * size;
        self.items.iter().map(move |item| match item {
            MathDraw::Glyph {
                x,
                y,
                scale,
                font,
                char_code,
                color,
            } => ProjectedMathPart::Glyph {
                at: P::new(px(*x), up(*y)),
                size: px(*scale),
                font: *font,
                ch: char::from_u32(*char_code).unwrap_or(char::REPLACEMENT_CHARACTER),
                slot: glyph_slot(*font, *char_code),
                color: *color,
            },
            MathDraw::Line {
                x,
                y,
                width,
                thickness,
                color,
                dashed,
            } => ProjectedMathPart::Rule {
                dashed: *dashed,
                at: P::new(px(*x), up(*y)),
                width: px(*width),
                thickness: px(*thickness),
                color: *color,
            },
            MathDraw::Rect {
                x,
                y,
                width,
                height,
                color,
            } => ProjectedMathPart::Rect {
                // Bottom-left: `y` is the top edge, `height` grows downward.
                at: P::new(px(*x), up(*y + *height)),
                size: P::new(px(*width), px(*height)),
                color: *color,
            },
            MathDraw::Path {
                x,
                y,
                commands,
                fill,
                color,
            } => ProjectedMathPart::Path {
                cmds: ProjectedMathPath {
                    commands,
                    x: *x,
                    y: *y,
                    ascent: asc,
                    size,
                },
                fill: *fill,
                width: size * MathDraw::OUTLINE_WIDTH,
                color: *color,
            },
        })
    }

    /// Return owned parts with face names and font slots. Use
    /// [`projected`](Self::projected) to also access the original characters.
    pub fn pixels(&self, size: f32) -> impl Iterator<Item = MathPart> + '_ {
        self.projected(size).map(MathPart::from)
    }

    /// Convert the visible dimensions to logical pixels.
    pub fn metrics(&self, size: f32) -> MathBox {
        MathBox {
            width: self.width as f32 * size,
            ascent: self.height as f32 * size,
            descent: self.depth as f32 * size,
        }
    }

    /// Collect all parts for clients using baseline-relative pixels.
    pub fn typeset(&self, size: f32) -> Typeset {
        Typeset {
            metrics: self.metrics(size),
            parts: self.pixels(size).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn em_projection_accounts_for_path_origin_and_all_control_points() {
        use MathPath::*;
        let commands = [
            MoveTo { x: 0., y: 0. },
            LineTo { x: 1., y: 1. },
            QuadTo {
                x1: 0.5,
                y1: -1.,
                x: 2.,
                y: 1.,
            },
            CubicTo {
                x1: 1.,
                y1: 1.,
                x2: 0.,
                y2: 2.,
                x: 2.,
                y: 0.,
            },
            Close,
        ];
        let path = ProjectedMathPath {
            commands: &commands,
            x: 1.,
            y: 2.,
            ascent: 3.,
            size: 10.,
        };
        let mut it = path.iter();
        assert_eq!(it.len(), 5);
        assert!(matches!(it.next(),Some(PathCmd::Move(p)) if p==P::new(10.,10.)));
        assert!(matches!(it.next(),Some(PathCmd::Line(p)) if p==P::new(20.,0.)));
        assert!(
            matches!(it.next(),Some(PathCmd::Quad(a,b)) if (a,b)==(P::new(15.,20.),P::new(30.,0.)))
        );
        assert!(
            matches!(it.next(),Some(PathCmd::Cubic(a,b,c)) if (a,b,c)==(P::new(20.,0.),P::new(10.,-10.),P::new(30.,10.)))
        );
        assert!(matches!(it.next(), Some(PathCmd::Close)));
    }

    #[test]
    fn an_overflowing_control_point_invalidates_an_otherwise_finite_outline() {
        let cmds = [MathPath::QuadTo {
            x1: f64::MAX,
            y1: 0.,
            x: 0.,
            y: 0.,
        }];
        let path = ProjectedMathPath {
            commands: &cmds,
            x: 0.,
            y: 0.,
            ascent: 1.,
            size: 10.,
        };
        let part = ProjectedMathPart::Path {
            cmds: path,
            fill: false,
            width: 1.,
            color: Rgba::rgb(1., 0., 0.),
        };
        assert!(!part.geometry_is_finite());
    }

    #[test]
    fn projection_checks_coordinates_even_when_nominal_metrics_fit() {
        let color = Rgba::rgb(1., 0., 0.);
        let mut layout = MathLayout {
            width: 0.75,
            height: 0.5,
            depth: 0.25,
            axis: 0.25,
            baseline: 0.5,
            items: vec![],
        };
        assert!(layout.geometry_is_finite(f32::MAX));
        for draw in [
            MathDraw::Glyph {
                x: 2.,
                y: 0.,
                scale: 1.,
                font: FontId::MathItalic,
                char_code: 'x' as u32,
                color,
            },
            MathDraw::Line {
                x: 0.,
                y: 0.,
                width: 2.,
                thickness: 0.1,
                color,
                dashed: true,
            },
            MathDraw::Rect {
                x: 0.,
                y: 0.,
                width: 1.,
                height: 2.,
                color,
            },
            MathDraw::Path {
                x: 0.,
                y: 0.,
                color,
                fill: true,
                commands: vec![MathPath::CubicTo {
                    x1: 0.,
                    y1: 0.,
                    x2: 2.,
                    y2: 0.,
                    x: 1.,
                    y: 0.,
                }],
            },
        ] {
            layout.items = vec![draw];
            assert!(layout.geometry_is_finite(12.));
            assert!(!layout.geometry_is_finite(f32::MAX));
        }
        layout.items.clear();
        layout.width = 2.;
        assert!(!layout.geometry_is_finite(f32::MAX));
        layout.width = 0.;
        layout.baseline = f64::NAN;
        assert!(!layout.geometry_is_finite(0.));
    }

    #[test]
    fn owned_rules_use_centerlines_while_rectangles_use_the_lower_left() {
        let color = Rgba::rgb(0., 0., 1.);
        let layout = MathLayout {
            baseline: 0.5,
            height: 0.75,
            depth: 0.25,
            width: 1.,
            axis: 0.25,
            items: vec![
                MathDraw::Line {
                    x: 0.25,
                    y: 0.75,
                    width: 0.5,
                    thickness: 0.25,
                    dashed: true,
                    color,
                },
                MathDraw::Rect {
                    x: -0.5,
                    y: 0.75,
                    width: 1.75,
                    height: 0.25,
                    color,
                },
                MathDraw::Glyph {
                    x: 0.,
                    y: 0.75,
                    scale: 0.5,
                    font: FontId::MathItalic,
                    char_code: '𝑥' as u32,
                    color,
                },
            ],
        };
        assert_eq!(layout.horizontal_overhang(), (0.5, 0.25));
        let output = layout.typeset(8.);
        assert_eq!(
            (
                output.metrics.width,
                output.metrics.ascent,
                output.metrics.descent
            ),
            (8., 6., 2.)
        );
        let [
            MathPart::Rule {
                at: mid,
                width,
                thickness,
                dashed: true,
                ..
            },
            MathPart::Rect {
                at: corner,
                size: extent,
                ..
            },
            MathPart::Glyph {
                at, face, ch, size, ..
            },
        ] = output.parts.as_slice()
        else {
            panic!()
        };
        assert_eq!((*mid, *width, *thickness), (P::new(2., 0.), 4., 2.));
        assert_eq!((*corner, *extent), (P::new(-4., -2.), P::new(14., 2.)));
        assert_eq!(
            (*at, face.as_str(), *ch, *size),
            (P::new(0., 0.), "Math-Italic", 'x', 4.)
        );
    }

    #[test]
    fn reflecting_a_contour_twice_recovers_each_endpoint_and_control() {
        use MathPath::*;
        let commands = [
            MoveTo { x: 1., y: 2. },
            LineTo { x: 3., y: 4. },
            QuadTo {
                x1: 5.,
                y1: 6.,
                x: 7.,
                y: 8.,
            },
            CubicTo {
                x1: 9.,
                y1: 10.,
                x2: 11.,
                y2: 12.,
                x: 13.,
                y: 14.,
            },
            Close,
        ];
        let reflect = |x: f64, y: f64| (-y, -x);
        let mirrored = commands
            .iter()
            .map(|cmd| cmd.map_points(reflect))
            .collect::<Vec<_>>();
        for (original, flipped) in commands.iter().zip(&mirrored) {
            assert_eq!(flipped.map_points(reflect), *original);
            assert_eq!(original == flipped, *original == Close);
        }
        let part = ProjectedMathPart::Path {
            cmds: ProjectedMathPath {
                commands: &mirrored,
                x: 1.,
                y: 2.,
                ascent: 1.,
                size: 2.,
            },
            fill: true,
            width: 0.,
            color: Rgba::rgb(0., 0., 0.),
        };
        assert!(part.geometry_is_finite());
        let MathPart::Path { cmds, .. } = MathPart::from(part) else {
            panic!()
        };
        assert!(matches!(cmds[3], PathCmd::Cubic(a,b,c)
            if (a,b,c) == (P::new(-18.,16.),P::new(-22.,20.),P::new(-26.,24.))));
    }
}
