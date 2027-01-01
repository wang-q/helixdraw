//! Drawing instructions and their geometry checks.

use super::{Anchor, MathBox, MathLayout, MathStyle, P, Rgba, Seg, Style, Subpath};
use crate::font::{Cut, Face};

/// A scatter series with ordered world-space centers.
#[derive(Clone, Debug)]
pub struct Markers {
    centers: Vec<P>,
    mark: MarkerKind,
    raster: Option<MarkerRaster>,
}

/// Sampling request and its source location for the figure's pixel budget.
#[derive(Clone, Copy, Debug)]
pub struct MarkerRaster {
    /// Requested image pixels per logical pixel.
    pub scale: u32,
    /// Source line supplied by the caller for diagnostics.
    pub line: u32,
    /// Source column supplied by the caller for diagnostics.
    pub col: u32,
}

/// Geometry shared by a batch of [`Markers`].
#[derive(Clone, Debug)]
pub enum MarkerKind {
    /// Place the same local path at every center.
    Outline(Box<crate::MarkerOutline>),
    /// Place disks whose size and fill can vary between centers.
    Circles(Box<Disks>),
}

/// Only varying channels allocate storage per painted point.
#[derive(Clone, Debug)]
pub struct Disks {
    /// Common radius in logical pixels when `radii` is absent.
    pub radius: f32,
    /// One radius per center, in input order. Overrides `radius`.
    pub radii: Option<Vec<f32>>,
    /// One solid fill per center, overriding the fill from `style`.
    pub colors: Option<Vec<Rgba>>,
    /// Base fill and stroke for every disk.
    pub style: Style,
}

impl Disks {
    /// Resolve the radius for zero-based index `i`.
    ///
    /// # Panics
    /// Panics if a radius array is present and `i` is out of bounds.
    pub fn radius_at(&self, i: usize) -> f32 {
        self.radii.as_ref().map_or(self.radius, |rs| rs[i])
    }
    /// Build a circle at `center` using the channels at index `i`.
    ///
    /// # Panics
    /// Panics if `i` falls outside either supplied channel.
    pub fn at(&self, center: P, i: usize) -> Item {
        let mut style = self.style.clone();
        if let Some(colors) = &self.colors {
            style.fill = Some(super::Paint::Solid(colors[i]));
        }
        Item::Circle {
            center,
            r: self.radius_at(i),
            style,
        }
    }
}

impl Markers {
    /// Build a batch using a single outline or matching per-center channels.
    ///
    /// # Panics
    /// If a per-center channel has a different length than the center list.
    pub fn new(centers: Vec<P>, mark: MarkerKind, raster: Option<MarkerRaster>) -> Self {
        if let MarkerKind::Circles(disks) = &mark {
            if let Some(radii) = &disks.radii {
                assert_eq!(radii.len(), centers.len(), "expected one radius per center");
            }
            if let Some(colors) = &disks.colors {
                assert_eq!(colors.len(), centers.len(), "expected one color per center");
            }
        }
        Self {
            centers,
            mark,
            raster,
        }
    }

    /// Borrow the path or disk data without expanding the batch.
    pub fn kind(&self) -> &MarkerKind {
        &self.mark
    }

    /// Sampling request with its source location, if the caller supplied one.
    pub fn request(&self) -> Option<MarkerRaster> {
        self.raster
    }

    /// Move every center by the same delta, preserving marker size and order.
    pub fn translate(&mut self, delta: P) {
        for center in &mut self.centers {
            *center = center.shifted(delta.x, delta.y);
        }
    }

    /// Requested pixels per logical unit for vector export, if selected.
    pub fn raster_scale(&self) -> Option<u32> {
        self.raster.as_ref().map(|r| r.scale)
    }

    /// Painted positions in input order, including duplicates.
    pub fn centers(&self) -> &[P] {
        &self.centers
    }

    /// Expand one path or circle at a time, retaining the original rounding order.
    pub fn paths(&self) -> impl ExactSizeIterator<Item = Item> + '_ {
        (0..self.centers.len()).map(|i| self.at(i))
    }

    /// Expand the marker at the zero-based center index `i`.
    ///
    /// # Panics
    /// Panics if `i` is outside [`Self::centers`].
    pub fn at(&self, i: usize) -> Item {
        let p = self.centers[i];
        match &self.mark {
            MarkerKind::Outline(mark) => mark.at(p),
            MarkerKind::Circles(disks) => disks.at(p, i),
        }
    }

    // Shared outlines reach their extrema at the extreme centers.
    // Variable radii instead require the edges of every circle.
    /// Return two items for measuring the bounds, or `None` for an empty batch.
    /// The pair may be synthetic. Use [`Self::paths`] to paint actual markers.
    pub fn extremes(&self) -> Option<[Item; 2]> {
        let mut bounds = super::Bounds::point(*self.centers.first()?);
        match &self.mark {
            MarkerKind::Outline(mark) => {
                for &p in &self.centers {
                    bounds.include(p);
                }
                Some([mark.at(bounds.min), mark.at(bounds.max)])
            }
            MarkerKind::Circles(disks) => {
                for (i, &p) in self.centers.iter().enumerate() {
                    let r = disks.radius_at(i);
                    bounds.include(P::new(p.x - r, p.y - r));
                    bounds.include(P::new(p.x + r, p.y + r));
                }
                let mut style = disks.style.clone();
                if let Some(colors) = &disks.colors {
                    style.fill = Some(super::Paint::Solid(colors[0]));
                }
                Some([bounds.min, bounds.max].map(|center| Item::Circle {
                    center,
                    r: 0.,
                    style: style.clone(),
                }))
            }
        }
    }
}

/// One drawing instruction.
#[derive(Clone, Debug)]
pub enum Item {
    /// Built-in scatter marks painted individually in input order.
    Markers(Box<Markers>),
    /// Isolated transparency group. Excluded child indices affect only measurement.
    Opacity {
        /// Alpha multiplier applied once to the composited children.
        opacity: f32,
        /// Children in paint order, including those excluded from measurement.
        items: Vec<Item>,
        /// Zero-based child indices to omit when computing bounds.
        excluded: Vec<usize>,
    },
    /// Open or closed polyline.
    Line {
        /// Vertices in order.
        pts: Vec<P>,
        /// Whether the last point joins the first.
        closed: bool,
        /// Stroke and fill.
        style: Style,
    },
    /// Cubic Bézier from `p0` to `p3`.
    Curve {
        /// Start point.
        p0: P,
        /// First control point.
        c1: P,
        /// Second control point.
        c2: P,
        /// End point.
        p3: P,
        /// Stroke and fill.
        style: Style,
    },
    /// Circular arc, from `from` to `to`, turning the way the sign of
    /// `to - from` says: counter-clockwise when it is positive.
    Arc {
        /// Centre.
        center: P,
        /// Radius.
        r: f32,
        /// Start angle in degrees.
        from: f32,
        /// End angle in degrees, folded to `from + span` with `span` signed in
        /// `-360..360` — an arc never turns a full circle (see the compiler's
        /// `arc_span`), so one span describes it for every backend.
        to: f32,
        /// Stroke and fill.
        style: Style,
    },
    /// Annular sector: the ring between two radii, one arc to the other.
    ///
    /// Its own item rather than a closed `Line`, because the shape is **not**
    /// convex: a fan from one vertex fills the space between the two arcs,
    /// which is exactly the part that must stay empty. A wheel, a donut chart
    /// and a progress ring are all this shape.
    Wedge {
        /// Centre of both arcs.
        center: P,
        /// Inner radius.
        inner: f32,
        /// Outer radius.
        outer: f32,
        /// Start angle in degrees.
        from: f32,
        /// End angle in degrees, turning the way the sign of `to - from` says
        /// (the same reading `arc` has), folded to `from + span` with `span`
        /// signed in `-360..360`.
        to: f32,
        /// Stroke and fill. `fill` paints the ring, `stroke` its outline.
        style: Style,
    },
    /// Axis-aligned rectangle with an optional corner radius.
    Rect {
        /// Lower-left corner.
        min: P,
        /// Upper-right corner.
        max: P,
        /// Corner radius, `0.0` for square corners.
        radius: f32,
        /// Stroke and fill.
        style: Style,
    },
    /// A path built out of segments: what a rounded corner needs.
    ///
    /// The three simple variants stay for the shapes that are one thing —
    /// a polyline, one cubic, one arc. This one is "several of those joined",
    /// which is the only form a corner can be drawn in: four sides and four
    /// arcs is not four statements, it is one stroke with eight pieces.
    ///
    /// More than one subpath is what `paths` asks for: TikZ's one path with a
    /// move-to in the middle. It is the only way to fill a union of pieces
    /// once — two fills of two touching shapes leave a second layer of ink
    /// where they overlap.
    Path {
        /// The subpaths, in the order they are travelled.
        subpaths: Vec<Subpath>,
        /// Stroke and fill.
        style: Style,
    },
    /// Circle.
    Circle {
        /// Centre.
        center: P,
        /// Radius.
        r: f32,
        /// Stroke and fill.
        style: Style,
    },
    /// Ellipse, with its own two half axes.
    ///
    /// Its own variant rather than a `Circle` with two radii: a circle has one
    /// number, and every consumer that asks for it (`meet`, the radius in a
    /// diagnostic) would have to decide which of the two it meant.
    Ellipse {
        /// Centre.
        center: P,
        /// Half the width.
        rx: f32,
        /// Half the height.
        ry: f32,
        /// Stroke and fill.
        style: Style,
    },
    /// Run of text, set on its baseline.
    Text {
        /// Baseline point, on the anchor edge.
        pos: P,
        /// Which horizontal edge `pos` refers to.
        anchor: Anchor,
        /// The string.
        text: String,
        /// Font size in logical pixels.
        size: f32,
        /// Colour.
        color: Rgba,
        /// Which face the run is set in: prose, or the monospaced one for
        /// numbers and residues.
        face: Face,
        /// Which cut of that face: upright, bold, leaning, or both.
        ///
        /// This is what the words were *measured* in, not only what they look
        /// like: a bold run is wider, and a viewer that draws it in a face of
        /// its own still gets the positions the layout gave it.
        cut: Cut,
        /// How far the run is turned, in degrees counter-clockwise, about the
        /// middle of its own box. `0.0` for an upright run, which is almost
        /// every run: this is for labels that read along a radius.
        rotate: f32,
        /// The width this run was measured at, when another colour follows it
        /// on the same line.
        ///
        /// A line of several inks is laid out by adding up measured widths, so
        /// the position of the second colour is a claim about how wide the
        /// first one is. A viewer whose font is not the one those numbers came
        /// from draws the second word inside the first; SVG can be told the
        /// width instead (`textLength`), so the number travels with the run.
        /// `None` for a run that stands alone: its own width is nobody's move.
        text_length: Option<f32>,
    },
    /// Formula set by the math engine.
    ///
    /// Writers use the resolved drawing commands in `parts`. Source, input
    /// colour and style are metadata and never trigger layout during export.
    Math {
        /// Baseline point, on the anchor edge.
        pos: P,
        /// Which horizontal edge `pos` refers to.
        anchor: Anchor,
        /// Degrees counter-clockwise about the measured box center.
        rotate: f32,
        /// Original formula text (TeX or chemical notation). The historical
        /// field name is retained for callers that construct items directly.
        latex: String,
        /// Font size in logical pixels.
        size: f32,
        /// Colour.
        color: Rgba,
        /// Display or inline.
        style: MathStyle,
        /// Measured box.
        metrics: MathBox,
        /// Drawable pieces, in the formula's own frame.
        parts: MathLayout,
    },
    /// Named position. Draws nothing unless `dot` is set.
    Point {
        /// Location.
        pos: P,
        /// Name, for later references.
        name: String,
        /// Draw a small disc at the point.
        dot: bool,
        /// Stroke and fill, used only when `dot` is set.
        style: Style,
    },
    /// Items in a `group(clip="window")`. Only the geometry of the
    /// named shape or path contributes to the mask and the page bounds.
    Clip {
        /// The region. Only its geometry is used.
        region: Box<Item>,
        /// What is shown through it.
        items: Vec<Item>,
    },
}

impl Item {
    /// Whether every geometric number in this item is finite.
    pub fn geometry_is_finite(&self) -> bool {
        let finite = match self {
            Item::Markers(batch) => {
                // Min/max can discard a NaN radius between two finite circles.
                batch.centers.iter().enumerate().all(|(i, p)| {
                    p.is_finite()
                        && match &batch.mark {
                            MarkerKind::Circles(disks) => disks.radius_at(i).is_finite(),
                            MarkerKind::Outline(_) => true,
                        }
                }) && batch
                    .extremes()
                    .is_none_or(|items| items.iter().all(Item::geometry_is_finite))
            }
            Item::Line { pts, .. } => pts.iter().all(|p| p.is_finite()),
            Item::Curve { p0, c1, c2, p3, .. } => {
                p0.is_finite() && c1.is_finite() && c2.is_finite() && p3.is_finite()
            }
            Item::Arc {
                center,
                r,
                from,
                to,
                ..
            } => {
                center.is_finite() && r.is_finite() && from.is_finite() && to.is_finite()
            }
            Item::Wedge {
                center,
                inner,
                outer,
                from,
                to,
                ..
            } => {
                center.is_finite()
                    && inner.is_finite()
                    && outer.is_finite()
                    && from.is_finite()
                    && to.is_finite()
            }
            Item::Rect {
                min, max, radius, ..
            } => min.is_finite() && max.is_finite() && radius.is_finite(),
            Item::Path { subpaths, .. } => subpaths.iter().all(|subpath| {
                subpath.start.is_finite()
                    && subpath.segs.iter().all(|seg| match seg {
                        Seg::Line(to) => to.is_finite(),
                        Seg::Curve { c1, c2, to } => {
                            c1.is_finite() && c2.is_finite() && to.is_finite()
                        }
                    })
            }),
            Item::Circle { center, r, .. } => center.is_finite() && r.is_finite(),
            Item::Ellipse { center, rx, ry, .. } => {
                center.is_finite() && rx.is_finite() && ry.is_finite()
            }
            Item::Text {
                pos,
                size,
                rotate,
                text_length,
                ..
            } => {
                pos.is_finite()
                    && size.is_finite()
                    && rotate.is_finite()
                    && text_length.is_none_or(f32::is_finite)
            }
            Item::Math {
                pos,
                rotate,
                size,
                metrics,
                parts,
                ..
            } => {
                pos.is_finite()
                    && rotate.is_finite()
                    && metrics.width.is_finite()
                    && metrics.ascent.is_finite()
                    && metrics.descent.is_finite()
                    && parts.geometry_is_finite(*size)
            }
            Item::Point { pos, .. } => pos.is_finite(),
            Item::Opacity { opacity, items, .. } => {
                (0.0..=1.0).contains(opacity)
                    && items.iter().all(Item::geometry_is_finite)
            }
            Item::Clip { region, items } => {
                region.geometry_is_finite() && items.iter().all(Item::geometry_is_finite)
            }
        };
        finite && self.style().is_none_or(Style::geometry_is_finite)
    }
}

impl Item {
    /// A path of one subpath, which is what every statement but `paths` draws.
    pub fn path(start: P, segs: Vec<Seg>, closed: bool, style: Style) -> Self {
        Item::Path {
            subpaths: vec![Subpath::new(start, segs, closed)],
            style,
        }
    }

    /// Radius of a named point's dot in logical pixels.
    pub const DOT_RADIUS: f32 = 2.;

    /// Center and ink of a visible named point. A dot has one colour, with
    /// the fill taking precedence over the stroke.
    pub fn dot(&self) -> Option<(P, Rgba)> {
        let Item::Point {
            pos,
            dot: true,
            style,
            ..
        } = self
        else {
            return None;
        };
        let ink = style.fill.map(|paint| paint.at(1.)).or(style.stroke)?;
        Some((*pos, ink))
    }

    /// The style this item is drawn with, for the items that have one.
    ///
    /// Includes paths with arrowheads or fading masks, even when the path
    /// itself has no visible stroke.
    pub fn style(&self) -> Option<&Style> {
        match self {
            Item::Line { style, .. }
            | Item::Curve { style, .. }
            | Item::Arc { style, .. }
            | Item::Wedge { style, .. }
            | Item::Rect { style, .. }
            | Item::Path { style, .. }
            | Item::Circle { style, .. }
            | Item::Ellipse { style, .. } => Some(style),
            _ => None,
        }
    }

    /// [`Item::style`], to write through.
    pub fn style_mut(&mut self) -> Option<&mut Style> {
        match self {
            Item::Line { style, .. }
            | Item::Curve { style, .. }
            | Item::Arc { style, .. }
            | Item::Wedge { style, .. }
            | Item::Rect { style, .. }
            | Item::Path { style, .. }
            | Item::Circle { style, .. }
            | Item::Ellipse { style, .. } => Some(style),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_require_a_visible_dot_and_prefer_the_fill_to_the_stroke() {
        let pos = P::new(1., 2.);
        let a = Rgba::rgb(1., 0., 0.);
        let b = Rgba::rgb(0., 0., 1.);
        let point = |dot, fill| Item::Point {
            pos,
            name: "p".into(),
            dot,
            style: Style {
                stroke: Some(a),
                fill,
                ..Style::default()
            },
        };
        assert_eq!(point(false, None).dot(), None);
        assert_eq!(point(true, None).dot(), Some((pos, a)));
        assert_eq!(
            point(true, Some(crate::Paint::Solid(b))).dot(),
            Some((pos, b))
        );
    }

    #[test]
    fn invalid_clip_and_opacity_are_checked_even_for_empty_groups() {
        let p = P::new(0., 0.);
        let clip = Item::Clip {
            region: Box::new(Item::Ellipse {
                center: p,
                rx: 1.,
                ry: f32::NAN,
                style: Style::default(),
            }),
            items: vec![],
        };
        assert!(!clip.geometry_is_finite());
        for opacity in [-0.1, 0., 1., 1.1, f32::NAN] {
            let group = Item::Opacity {
                opacity,
                items: vec![],
                excluded: vec![],
            };
            assert_eq!(group.geometry_is_finite(), opacity == 0. || opacity == 1.);
        }
    }

    #[test]
    fn every_control_and_subpath_participates_in_finiteness_checks() {
        let p = P::new(1., 2.);
        let mut path = Item::path(
            p,
            vec![Seg::Curve {
                c1: p,
                c2: p,
                to: p,
            }],
            false,
            Style::default(),
        );
        assert!(path.geometry_is_finite());
        path.style_mut().unwrap().dashphase = f32::INFINITY;
        assert!(!path.geometry_is_finite());
        path.style_mut().unwrap().dashphase = 0.;
        let Item::Path { subpaths, .. } = &mut path else {
            unreachable!()
        };
        subpaths.push(Subpath::new(
            p,
            vec![Seg::Curve {
                c1: p,
                c2: P::new(f32::NAN, 0.),
                to: p,
            }],
            true,
        ));
        assert!(!path.geometry_is_finite());
    }

    #[test]
    fn marker_extrema_use_every_disk_edge_and_follow_translation() {
        let red = Rgba::rgb(1., 0., 0.);
        let blue = Rgba::rgb(0., 0., 1.);
        let disks = Disks {
            radius: 0.5,
            radii: Some(vec![1., 6., 2.]),
            colors: Some(vec![blue, red, blue]),
            style: Style {
                stroke: Some(blue),
                ..Style::default()
            },
        };
        let request = MarkerRaster {
            scale: 2,
            line: 5,
            col: 7,
        };
        let mut batch = Markers::new(
            vec![P::new(-4., 1.), P::new(0., 0.), P::new(3., 6.)],
            MarkerKind::Circles(Box::new(disks)),
            Some(request),
        );
        batch.translate(P::new(2., -1.));
        let circle = |item| {
            let Item::Circle { center, r, style } = item else {
                panic!()
            };
            assert_eq!(style.stroke, Some(blue));
            (center, r, style.fill)
        };
        assert_eq!(
            batch
                .extremes()
                .unwrap()
                .map(circle)
                .map(|(p, r, _)| (p, r)),
            [(P::new(-4., -7.), 0.), (P::new(8., 7.), 0.)]
        );
        assert_eq!(
            batch.paths().nth(1).map(circle),
            Some((P::new(2., -1.), 6., Some(crate::Paint::Solid(red))))
        );
        assert_eq!(batch.request().unwrap().line, 5);
        assert_eq!(batch.raster_scale(), Some(2));
        assert_eq!(batch.centers().len(), 3);
        let MarkerKind::Circles(mut disks) = batch.kind().clone() else {
            panic!()
        };
        disks.radii.as_mut().unwrap()[1] = f32::NAN;
        let bad =
            Markers::new(batch.centers().to_vec(), MarkerKind::Circles(disks), None);
        assert!(!Item::Markers(Box::new(bad)).geometry_is_finite());
        assert!(Item::Markers(Box::new(batch)).geometry_is_finite());
    }

    #[test]
    fn shared_outline_extrema_combine_coordinates_from_different_markers() {
        use crate::{MarkerOutline, OutlineCommand::*};
        let mark = MarkerKind::Outline(Box::new(MarkerOutline {
            cmds: vec![Move(P::new(-1., 0.)), Line(P::new(1., 0.))],
            style: Style::default(),
            lx: 1.,
            ax: 0.,
            slant: 0.,
            ex: (0., -1.),
            ey: (1., 0.),
        }));
        let mut batch = Markers::new(vec![], mark, None);
        assert!(batch.extremes().is_none());
        batch.centers = vec![P::new(2., 9.), P::new(5., 1.)];
        let start = |item| {
            let Item::Path { subpaths, .. } = item else {
                panic!()
            };
            subpaths[0].start
        };
        assert_eq!(
            batch.extremes().unwrap().map(start),
            [P::new(2., 2.), P::new(5., 10.)]
        );
        assert_eq!(
            batch.paths().map(start).collect::<Vec<_>>(),
            [P::new(2., 10.), P::new(5., 2.)]
        );
        assert!(Item::Markers(Box::new(batch)).geometry_is_finite());
    }

    #[test]
    fn each_styled_primitive_checks_its_own_dimensions_and_the_shared_pen() {
        let p = P::new(1., 2.);
        let style = Style::default;
        let shapes = |n| {
            [
                Item::Line {
                    pts: vec![p, P::new(n, 1.)],
                    closed: false,
                    style: style(),
                },
                Item::Curve {
                    p0: p,
                    c1: p,
                    c2: P::new(1., n),
                    p3: p,
                    style: style(),
                },
                Item::Arc {
                    center: p,
                    r: 4.,
                    from: n,
                    to: 90.,
                    style: style(),
                },
                Item::Wedge {
                    center: p,
                    inner: n,
                    outer: 5.,
                    from: 1.,
                    to: 90.,
                    style: style(),
                },
                Item::Circle {
                    center: p,
                    r: n,
                    style: style(),
                },
                Item::Ellipse {
                    center: p,
                    rx: n,
                    ry: 2.,
                    style: style(),
                },
                Item::Rect {
                    min: p,
                    max: P::new(8., 9.),
                    radius: n,
                    style: style(),
                },
            ]
        };
        for (mut good, bad) in shapes(2.).into_iter().zip(shapes(f32::INFINITY)) {
            assert!(good.geometry_is_finite());
            assert!(!bad.geometry_is_finite(), "{bad:?}");
            good.style_mut().unwrap().width = f32::NAN;
            assert!(!good.geometry_is_finite(), "{good:?}");
        }
    }

    #[test]
    fn nested_text_and_math_validate_both_metrics_and_placement() {
        let color = Rgba::rgb(1., 0., 0.);
        let pos = P::new(0., 0.);
        let parts = MathLayout {
            width: 2.,
            height: 1.,
            depth: 0.,
            baseline: 1.,
            axis: 0.25,
            items: vec![],
        };
        let mut math = Item::Math {
            pos,
            metrics: parts.metrics(10.),
            parts,
            anchor: Anchor::West,
            latex: String::new(),
            color,
            size: 10.,
            rotate: 0.,
            style: MathStyle::Inline,
        };
        let mut text = Item::Text {
            pos,
            text: "ab".into(),
            anchor: Anchor::Center,
            size: 10.,
            color,
            face: Face::Mono,
            cut: Cut::Plain,
            rotate: 10.,
            text_length: Some(8.),
        };
        let finite = |a, b| {
            Item::Clip {
                region: Box::new(Item::Circle {
                    center: pos,
                    r: 4.,
                    style: Style::default(),
                }),
                items: vec![Item::Opacity {
                    items: vec![a, b],
                    opacity: 0.5,
                    excluded: vec![1],
                }],
            }
            .geometry_is_finite()
        };
        assert!(finite(math.clone(), text.clone()));
        assert!(text.style_mut().is_none());
        let Item::Text {
            ref mut text_length,
            ..
        } = text
        else {
            unreachable!()
        };
        *text_length = Some(f32::INFINITY);
        assert!(!finite(math.clone(), text));
        let Item::Math {
            ref mut metrics, ..
        } = math
        else {
            unreachable!()
        };
        metrics.descent = f32::NAN;
        assert!(!math.geometry_is_finite());
    }
}
