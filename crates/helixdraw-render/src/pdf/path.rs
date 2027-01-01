use super::paint::{fading_box, gradient_alpha, has_own_alpha};
use super::{Ctx, PaintPath, Resources};
use crate::geom::Seg;
use crate::ir::{FillRule, Item, P, Paint, PaintPass, Rgba, Stroke, Style};
use crate::tips::Placed;
use crate::{geom, tips};
use pdf_writer::Finish;
use pdf_writer::types::{ColorSpaceOperand, LineCapStyle, LineJoinStyle};
use pdf_writer::{Content, Name, Rect, Ref};

impl Ctx<'_> {
    /// Draws one shape, wearing its `fading` mask if it has one.
    ///
    /// The mask is a second form XObject: the item is drawn as usual with the
    /// mask named in the graphics state, and the form's grey ramp decides how
    /// much of that ink survives. The mask uses the same ink box as SVG,
    /// tips and half-pens included, so the two writers fit the same ramp.
    ///
    /// A fill that brings a ramp of its own (`Fade`, or a gradient whose endpoint
    /// alphas differ) would need a second mask. One graphics state names one soft
    /// mask, so that item is painted into an isolated group wearing the fill's
    /// ramp, and the group is drawn wearing `fading`: the two alphas multiply.
    pub(super) fn shape(
        &mut self,
        item: &Item,
        path: &geom::Path,
        style: &Style,
    ) -> Result<(), String> {
        let path = &PaintPath {
            geometry: path,
            subpaths: match item {
                Item::Path { subpaths, .. } if subpaths.len() > 1 => Some(subpaths),
                _ => None,
            },
        };
        let Some(fade) = style.fading else {
            return self.shape_paint(
                path,
                style,
                tips::arrowheads(path.geometry, style),
            );
        };
        let (bounds, heads) =
            crate::faded_ink(item, self.fonts.figure_font, Some(path.geometry));
        let Some(bounds) = bounds else {
            return self.shape_paint(path, style, heads);
        };
        let mask = self.fading_mask(fade, bounds)?;
        let outer = self.mask;
        if has_own_alpha(style) {
            // A graphics state names one soft mask, so the fill's own ramp and
            // `fading` cannot both sit in it. The item goes into an isolated
            // group wearing the fill's ramp, and the group is drawn wearing
            // `fading`: the two alphas multiply, the same way an SVG `mask` on
            // a `<g>` multiplies with the alpha of the shape inside it.
            let group = self.shape_layer(path, style, fading_box(bounds), heads)?;
            self.content.save_state();
            self.mask = Some(mask);
            self.current = None;
            self.alpha(1.0, 1.0)?;
            let name = format!("Fm{}", self.resources.xobjects.len() + 1);
            self.content.x_object(Name(name.as_bytes()));
            self.content.restore_state();
            self.mask = outer;
            self.current = None;
            self.resources.xobjects.push((name, group));
            return Ok(());
        }
        self.content.save_state();
        self.mask = Some(mask);
        self.current = None;
        let result = self.shape_paint(path, style, heads);
        self.content.restore_state();
        self.mask = outer;
        self.current = None;
        result
    }

    /// Paints one shape into a form XObject of its own.
    ///
    /// The form is a transparency group, isolated so that what it paints does
    /// not mix with the page behind it before the group's own mask is applied.
    /// Its content is written in IR units with no matrix of its own; `Do` runs
    /// under the page's `cm`, which is what puts the ink where the page's other
    /// items are. Everything the shape's operators name (shadings, states,
    /// patterns) belongs to the form and is written into its resource table.
    fn shape_layer(
        &mut self,
        path: &PaintPath<'_>,
        style: &Style,
        box_: Rect,
        heads: Vec<tips::Arrowhead>,
    ) -> Result<Ref, String> {
        let mut content = Content::new();
        let mut resources = Resources::default();
        {
            let mut inner = Ctx {
                page: self.page,
                content: &mut content,
                pdf: &mut *self.pdf,
                refs: &mut *self.refs,
                fonts: self.fonts,
                resources: &mut resources,
                mask: None,
                matrix: self.matrix,
                current: None,
            };
            inner.shape_paint(path, style, heads)?;
        }
        let data = content.finish();
        let form = self.refs.alloc();
        let mut xobject = self.pdf.form_xobject(form, &data);
        xobject.bbox(box_);
        {
            let mut dict = xobject.resources();
            if !resources.shadings.is_empty() {
                let mut names = dict.shadings();
                for (name, reference) in &resources.shadings {
                    names.pair(Name(name.as_bytes()), *reference);
                }
            }
            if !resources.states.is_empty() {
                let mut names = dict.ext_g_states();
                for (name, reference) in &resources.states {
                    names.pair(Name(name.as_bytes()), *reference);
                }
            }
            if !resources.patterns.is_empty() {
                let mut names = dict.patterns();
                for (name, reference) in &resources.patterns {
                    names.pair(Name(name.as_bytes()), *reference);
                }
            }
        }
        {
            let mut group = xobject.group();
            group.transparency();
            group.color_space().device_rgb();
            group.isolated(true);
        }
        xobject.finish();
        Ok(form)
    }

    fn shape_paint(
        &mut self,
        path: &PaintPath<'_>,
        style: &Style,
        heads: impl IntoIterator<Item = tips::Arrowhead>,
    ) -> Result<(), String> {
        for pass in style.paint_passes() {
            self.paint(path, &pass)?;
        }
        for head in heads {
            self.arrowhead(head)?;
        }
        Ok(())
    }

    fn paint(&mut self, path: &PaintPath<'_>, pass: &PaintPass) -> Result<(), String> {
        let width = pass.stroke.map_or(0., |pen| pen.width);
        if !width.is_finite() || width < 0.0 {
            return Err(
                "PDF writer: line width must be a finite positive number".to_string()
            );
        }
        let bounds = bounds_of(path.geometry)?;
        let mut fill_colour = None;
        let mut shading = None;
        let mut pattern = None;
        let mut fill_alpha = 1.0;
        let mut fill_mask = None;
        match pass.fill.as_ref() {
            Some(Paint::Solid(colour)) => {
                fill_colour = Some(*colour);
                fill_alpha = colour.a;
            }
            // `fade` is a flat colour under a radial ramp, not a gradient with
            // its own alpha: the colour is solid and the mask decides how much
            // of it shows. The last stop is zero, so the mask carries the paint
            // colour's own alpha at the middle.
            Some(Paint::Fade(colour)) => {
                fill_mask = Some(self.fade_mask(*colour, bounds)?);
                fill_colour = Some(Rgba::with_alpha(colour.r, colour.g, colour.b, 1.0));
            }
            Some(paint @ (Paint::Shade { .. } | Paint::Radial { .. })) => {
                let (first, last) = gradient_alpha(paint);
                if (first - last).abs() > 1e-6 {
                    fill_mask = Some(self.gradient_mask(bounds, paint, first, last)?);
                } else {
                    fill_alpha = first;
                }
                shading = Some(self.shading(path.geometry, paint)?);
            }
            Some(paint @ Paint::Ball(colour)) => {
                fill_alpha = colour.a;
                shading = Some(self.shading(path.geometry, paint)?);
            }
            Some(Paint::Pattern { tile, color }) => {
                fill_alpha = color.a;
                pattern = Some(self.tiling(*tile, *color)?);
            }
            None => {}
        }
        let stroke_alpha = pass.stroke.map_or(1., |pen| pen.color.a);

        // A mask belongs to the fill. Stroking the same path under the same
        // mask would fade the outline by the fill's ramp, so the two are
        // painted in turn: the fill wearing the mask, then the stroke without.
        if let Some(mask) = fill_mask {
            let outer = self.mask;
            self.mask = Some(mask);
            self.current = None;
            self.alpha(fill_alpha, 1.0)?;
            self.paint_fill(path, pass.fillrule, fill_colour, shading.as_ref())?;
            self.mask = outer;
            self.current = None;
            if let Some(pen) = pass.stroke {
                self.alpha(1.0, stroke_alpha)?;
                self.stroke_state(&pen);
                self.stroke_colour(pen.color)?;
                self.emit_paint_path(path)?;
                self.content.stroke();
            }
            return Ok(());
        }

        self.alpha(fill_alpha, stroke_alpha)?;
        if let Some(pen) = pass.stroke {
            self.stroke_state(&pen);
        }

        if let Some((name, matrix)) = &shading {
            self.paint_shading(path, pass.fillrule, name, *matrix)?;
            if let Some(pen) = pass.stroke {
                self.stroke_colour(pen.color)?;
                self.emit_paint_path(path)?;
                self.content.stroke();
            }
        } else if let Some(name) = &pattern {
            self.pattern_fill(path, pass.fillrule, name)?;
            if let Some(pen) = pass.stroke {
                self.stroke_colour(pen.color)?;
                self.emit_paint_path(path)?;
                self.content.stroke();
            }
        } else if let Some(colour) = fill_colour {
            self.fill_colour(colour)?;
            if let Some(pen) = pass.stroke {
                self.stroke_colour(pen.color)?;
                self.emit_paint_path(path)?;
                match pass.fillrule {
                    FillRule::EvenOdd => self.content.fill_even_odd_and_stroke(),
                    FillRule::NonZero => self.content.fill_nonzero_and_stroke(),
                };
            } else {
                self.emit_paint_path(path)?;
                match pass.fillrule {
                    FillRule::EvenOdd => self.content.fill_even_odd(),
                    FillRule::NonZero => self.content.fill_nonzero(),
                };
            }
        } else if let Some(pen) = pass.stroke {
            self.stroke_colour(pen.color)?;
            self.emit_paint_path(path)?;
            self.content.stroke();
        }
        Ok(())
    }

    fn pattern_fill(
        &mut self,
        path: &PaintPath<'_>,
        rule: FillRule,
        name: &str,
    ) -> Result<(), String> {
        self.content
            .set_fill_color_space(ColorSpaceOperand::Pattern);
        self.content.set_fill_pattern([], Name(name.as_bytes()));
        self.emit_paint_path(path)?;
        match rule {
            FillRule::EvenOdd => self.content.fill_even_odd(),
            FillRule::NonZero => self.content.fill_nonzero(),
        };
        Ok(())
    }

    fn paint_fill(
        &mut self,
        path: &PaintPath<'_>,
        rule: FillRule,
        colour: Option<Rgba>,
        shading: Option<&(String, Option<[f32; 6]>)>,
    ) -> Result<(), String> {
        if let Some((name, matrix)) = shading {
            return self.paint_shading(path, rule, name, *matrix);
        }
        if let Some(colour) = colour {
            self.fill_colour(colour)?;
            self.emit_paint_path(path)?;
            match rule {
                FillRule::EvenOdd => self.content.fill_even_odd(),
                FillRule::NonZero => self.content.fill_nonzero(),
            };
        }
        Ok(())
    }

    fn paint_shading(
        &mut self,
        path: &PaintPath<'_>,
        rule: FillRule,
        name: &str,
        matrix: Option<[f32; 6]>,
    ) -> Result<(), String> {
        self.content.save_state();
        self.emit_paint_path(path)?;
        match rule {
            FillRule::EvenOdd => self.content.clip_even_odd(),
            FillRule::NonZero => self.content.clip_nonzero(),
        };
        self.content.end_path();
        if let Some(matrix) = matrix {
            self.content.transform(matrix);
        }
        self.content.shading(Name(name.as_bytes()));
        self.content.restore_state();
        Ok(())
    }

    pub(super) fn stroke_state(&mut self, pen: &Stroke) {
        self.content.set_line_width(pen.width);
        self.line_ends(pen);
        self.content.set_miter_limit(pen.miterlimit);
        if let Some(dash) = &pen.dash {
            self.content
                .set_dash_pattern(dash.parts().iter().copied(), pen.dashphase);
        } else {
            self.content.set_dash_pattern([], 0.0);
        }
    }

    fn line_ends(&mut self, style: &Stroke) {
        match style.cap {
            crate::ir::Cap::Butt => self.content.set_line_cap(LineCapStyle::ButtCap),
            crate::ir::Cap::Round => self.content.set_line_cap(LineCapStyle::RoundCap),
            crate::ir::Cap::Rect => {
                self.content.set_line_cap(LineCapStyle::ProjectingSquareCap)
            }
        };
        match style.join {
            crate::ir::Join::Miter => {
                self.content.set_line_join(LineJoinStyle::MiterJoin)
            }
            crate::ir::Join::Round => {
                self.content.set_line_join(LineJoinStyle::RoundJoin)
            }
            crate::ir::Join::Bevel => {
                self.content.set_line_join(LineJoinStyle::BevelJoin)
            }
        };
    }

    pub(super) fn emit_paint_path(
        &mut self,
        path: &PaintPath<'_>,
    ) -> Result<(), String> {
        if let Some(subpaths) = path.subpaths {
            for subpath in subpaths {
                let item = Item::Path {
                    subpaths: vec![subpath.clone()],
                    style: Style::default(),
                };
                let single = geom::resolve(&item).expect("IR path has geometry");
                self.emit(&single)?;
            }
            Ok(())
        } else {
            self.emit(path.geometry)
        }
    }

    pub(super) fn emit(&mut self, path: &geom::Path) -> Result<(), String> {
        let mut first = true;
        for segment in &path.segs {
            match *segment {
                Seg::Line { a, b } => {
                    if first {
                        let (x, y) = self.xy(a)?;
                        self.content.move_to(x, y);
                        first = false;
                    }
                    let (x, y) = self.xy(b)?;
                    self.content.line_to(x, y);
                }
                Seg::Cubic { p0, c1, c2, p3 } => {
                    if first {
                        let (x, y) = self.xy(p0)?;
                        self.content.move_to(x, y);
                        first = false;
                    }
                    let (x1, y1) = self.xy(c1)?;
                    let (x2, y2) = self.xy(c2)?;
                    let (x, y) = self.xy(p3)?;
                    self.content.cubic_to(x1, y1, x2, y2, x, y);
                }
                Seg::Arc {
                    center,
                    r,
                    from,
                    sweep,
                } => {
                    for (p0, c1, c2, p3) in geom::arc_cubics(center, r, from, sweep) {
                        if first {
                            let (x, y) = self.xy(p0)?;
                            self.content.move_to(x, y);
                            first = false;
                        }
                        let (x1, y1) = self.xy(c1)?;
                        let (x2, y2) = self.xy(c2)?;
                        let (x, y) = self.xy(p3)?;
                        self.content.cubic_to(x1, y1, x2, y2, x, y);
                    }
                }
            }
        }
        if path.closed {
            self.content.close_path();
        }
        Ok(())
    }

    pub(super) fn xy(&self, point: P) -> Result<(f32, f32), String> {
        if !point.x.is_finite() || !point.y.is_finite() {
            return Err("PDF writer: coordinate is not finite".to_string());
        }
        Ok((point.x, point.y))
    }

    pub(super) fn rectangle(
        &mut self,
        min: P,
        max: P,
        colour: Rgba,
    ) -> Result<(), String> {
        let path = geom::Path {
            segs: vec![
                Seg::Line {
                    a: min,
                    b: P::new(max.x, min.y),
                },
                Seg::Line {
                    a: P::new(max.x, min.y),
                    b: max,
                },
                Seg::Line {
                    a: max,
                    b: P::new(min.x, max.y),
                },
            ],
            closed: true,
        };
        self.alpha(colour.a, 1.0)?;
        self.fill_colour(colour)?;
        self.emit(&path)?;
        self.content.fill_nonzero();
        Ok(())
    }

    fn arrowhead(&mut self, tip: tips::Arrowhead) -> Result<(), String> {
        self.alpha(
            tip.fill.map_or(1., |c| c.a),
            tip.stroke.map_or(1., |s| s.color.a),
        )?;
        if let Some(colour) = tip.fill {
            self.fill_colour(colour)?;
        }
        if let Some(pen) = tip.stroke {
            self.stroke_colour(pen.color)?;
        }
        for cmd in tip.commands {
            match cmd {
                Placed::Move(p) => {
                    let (x, y) = self.xy(p)?;
                    self.content.move_to(x, y);
                }
                Placed::Line(p) => {
                    let (x, y) = self.xy(p)?;
                    self.content.line_to(x, y);
                }
                Placed::Curve(a, b, p) => {
                    let (ax, ay) = self.xy(a)?;
                    let (bx, by) = self.xy(b)?;
                    let (x, y) = self.xy(p)?;
                    self.content.cubic_to(ax, ay, bx, by, x, y);
                }
                Placed::Close => {
                    self.content.close_path();
                }
            }
        }
        if let Some(pen) = tip.stroke {
            let line = pen.width;
            if !line.is_finite() || line < 0.0 {
                return Err(
                    "PDF writer: arrow line width must be a finite positive number"
                        .to_string(),
                );
            }
            self.content.set_line_width(line);
            self.content.set_dash_pattern([], 0.0);
            self.line_ends(&pen);
            if pen.join == crate::ir::Join::Miter {
                self.content.set_miter_limit(pen.miterlimit);
            }
            if tip.fill.is_some() {
                self.content.fill_nonzero_and_stroke();
            } else {
                self.content.stroke();
            }
        } else if tip.fill.is_some() {
            self.content.fill_nonzero();
        }
        Ok(())
    }
}
pub(super) struct Bounds {
    pub(super) min: P,
    pub(super) max: P,
}

pub(super) fn bounds_of(path: &geom::Path) -> Result<Bounds, String> {
    let mut min = P::new(f32::INFINITY, f32::INFINITY);
    let mut max = P::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
    let mut add = |point: P| {
        min.x = min.x.min(point.x);
        min.y = min.y.min(point.y);
        max.x = max.x.max(point.x);
        max.y = max.y.max(point.y);
    };
    for segment in &path.segs {
        crate::geom::visit_extrema(*segment, &mut add);
    }
    if !min.x.is_finite() || !max.x.is_finite() {
        return Err("PDF writer: an empty path has no area to fill".to_string());
    }
    Ok(Bounds { min, max })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_bounds_follow_the_cubic_extremum_instead_of_the_control_polygon() {
        let mut path = geom::Path {
            segs: vec![],
            closed: false,
        };
        assert!(bounds_of(&path).is_err());
        path.segs.push(Seg::Cubic {
            p0: P::new(0., 0.),
            c1: P::new(0., 8.),
            c2: P::new(10., 8.),
            p3: P::new(10., 0.),
        });
        let bounds = bounds_of(&path).unwrap();
        assert_eq!(bounds.min, P::new(0., 0.));
        assert_eq!(bounds.max, P::new(10., 6.));
    }

    #[test]
    fn a_reversed_arc_includes_the_crossed_cardinal_extrema() {
        let path = geom::Path {
            closed: false,
            segs: vec![Seg::Arc {
                center: P::new(3., 4.),
                r: 2.,
                from: 45.,
                sweep: -270.,
            }],
        };
        let bounds = bounds_of(&path).unwrap();
        assert_eq!(bounds.min, P::new(1., 2.));
        assert_eq!(bounds.max.x, 5.);
        assert!((bounds.max.y - 4. - 2_f32.sqrt()).abs() < 1e-5);
    }

    use super::super::tests::stream;
    use crate::ir::{Cap, Dash, Join, Seg as Step, Subpath};

    #[test]
    fn compound_paint_lifts_the_pen_and_applies_the_rule_once() {
        let contours = vec![
            Subpath::new(
                P::new(1., 2.),
                vec![Step::Line(P::new(9., 2.)), Step::Line(P::new(4., 8.))],
                true,
            ),
            Subpath::new(
                P::new(3., 3.),
                vec![Step::Curve {
                    c1: P::new(3., 5.),
                    c2: P::new(6., 5.),
                    to: P::new(6., 3.),
                }],
                false,
            ),
        ];
        let ink = Rgba::rgb(1., 0., 0.);
        for (fillrule, stroke, op) in [
            (FillRule::EvenOdd, Some(ink), "B*"),
            (FillRule::EvenOdd, None, "f*"),
            (FillRule::NonZero, Some(ink), "B"),
            (FillRule::NonZero, None, "f"),
        ] {
            let style = Style {
                stroke,
                fill: Some(Paint::Solid(ink)),
                fillrule,
                ..Style::default()
            };
            let item = Item::Path {
                subpaths: contours.clone(),
                style: style.clone(),
            };
            let path = geom::resolve(&item).unwrap();
            let output = stream(&[], |ctx| ctx.shape(&item, &path, &style).unwrap());
            assert!(
                output.trim_end().ends_with(&format!(
                    "1 2 m\n9 2 l\n4 8 l\nh\n3 3 m\n3 5 6 5 6 3 c\n{op}"
                )),
                "{output}"
            );
        }
    }

    #[test]
    fn a_reverse_semicircle_moves_once_then_emits_two_tangent_cubics() {
        let path = geom::Path {
            closed: false,
            segs: vec![Seg::Arc {
                center: P::new(10., 10.),
                r: 5.,
                from: 0.,
                sweep: -180.,
            }],
        };
        let output = stream(&[], |ctx| ctx.emit(&path).unwrap());
        let mut lines = output.lines();
        assert_eq!(lines.next(), Some("15 10 m"));
        for expected in [
            [15., 7.238576, 12.761424, 5., 10., 5.],
            [7.238576, 5., 5., 7.238576, 5., 10.],
        ] {
            let cubic = lines.next().unwrap().strip_suffix(" c").unwrap();
            let coords: Vec<f32> = cubic
                .split_whitespace()
                .map(|n| n.parse().unwrap())
                .collect();
            assert_eq!(coords.len(), 6);
            for (actual, target) in coords.into_iter().zip(expected) {
                assert!((actual - target).abs() < 1e-4, "{output}");
            }
        }
        assert_eq!(lines.next(), None);
    }

    #[test]
    fn a_solid_pen_resets_the_dashed_pens_phase_caps_and_joins() {
        let mut pen = Stroke {
            color: Rgba::rgb(0., 0., 0.),
            width: 2.5,
            cap: Cap::Rect,
            join: Join::Bevel,
            miterlimit: 7.,
            dash: Dash::of(&[6., 2.]),
            dashphase: 1.5,
        };
        let output = stream(&[], |ctx| {
            ctx.stroke_state(&pen);
            pen.cap = Cap::Round;
            pen.join = Join::Round;
            pen.dash = None;
            ctx.stroke_state(&pen);
        });
        assert_eq!(
            output.trim(),
            "2.5 w\n2 J\n2 j\n7 M\n[6 2] 1.5 d\n2.5 w\n1 J\n1 j\n7 M\n[] 0 d"
        );
    }

    #[test]
    fn masked_fills_restore_the_enclosing_mask_before_the_outline() {
        let faint = Rgba::with_alpha(0., 0., 1., 0.25);
        let red = Rgba::rgb(1., 0., 0.);
        for fill in [
            Paint::Fade(red),
            Paint::Shade {
                top: faint,
                bottom: red,
                angle: 30.,
            },
            Paint::Radial {
                center: red,
                edge: faint,
            },
        ] {
            let style = Style {
                fill: Some(fill),
                stroke: Some(faint),
                fillrule: FillRule::EvenOdd,
                ..Style::default()
            };
            let item = Item::Line {
                pts: vec![P::new(2., 3.), P::new(8., 3.), P::new(5., 7.)],
                closed: true,
                style: style.clone(),
            };
            let path = geom::resolve(&item).unwrap();
            let output = stream(&[], |ctx| {
                let outer = Some(ctx.refs.alloc());
                ctx.mask = outer;
                ctx.shape(&item, &path, &style).unwrap();
                assert_eq!(ctx.mask, outer);
                let active = ctx.current.unwrap();
                assert_eq!(active.mask, outer);
                assert_eq!((active.fill, active.stroke), (1., 0.25));
                assert_eq!(ctx.resources.states.len(), 2);
            });
            let (paint, outline) = output.split_once("/GS2 gs").unwrap();
            if matches!(fill, Paint::Fade(_)) {
                assert!(paint.ends_with("f*\n"));
            } else {
                assert!(paint.contains("W*\nn\n"));
                assert!(paint.ends_with("/Sh1 sh\nQ\n"));
            }
            assert!(outline.trim_end().ends_with("h\nS"));
        }
    }

    #[test]
    fn a_shape_mask_is_local_even_when_the_fill_needs_a_second_mask() {
        use crate::ir::{Fading, Side};
        let ink = Rgba::rgb(1., 0., 0.);
        for (fade, fill, isolated) in [
            (Fading::Circle { solid: 0.6 }, Paint::Solid(ink), false),
            (Fading::Ring { solid: 0.7 }, Paint::Fade(ink), true),
            (
                Fading::Side {
                    side: Side::West,
                    angle: 30.,
                },
                Paint::Radial {
                    center: ink,
                    edge: Rgba::with_alpha(1., 1., 1., 0.),
                },
                true,
            ),
        ] {
            let style = Style {
                fill: Some(fill),
                fading: Some(fade),
                ..Style::default()
            };
            let item = Item::Ellipse {
                center: P::new(4., 3.),
                rx: 4.,
                ry: 3.,
                style: style.clone(),
            };
            let path = geom::resolve(&item).unwrap();
            let output = stream(&[], |ctx| {
                ctx.shape(&item, &path, &style).unwrap();
                assert!(ctx.mask.is_none());
                assert!(ctx.current.is_none());
                assert_eq!(ctx.resources.xobjects.len(), usize::from(isolated));
                assert!(ctx.resources.shadings.is_empty());
                ctx.alpha(1., 1.).unwrap();
            });
            assert!(output.starts_with("q\n/GS1 gs\n"));
            assert_eq!(output.contains("/Fm1 Do"), isolated);
            assert!(output.trim_end().ends_with("Q\n/GS2 gs"));
        }
    }

    #[test]
    fn an_arrowhead_resets_the_shaft_dash_and_uses_its_own_fill_and_pen() {
        use Placed::*;
        let red = Rgba::with_alpha(1., 0., 0., 0.25);
        let blue = Rgba::rgb(0., 0., 1.);
        let pen = Style {
            stroke: Some(blue),
            width: 2.,
            miterlimit: 4.,
            ..Default::default()
        }
        .outer_stroke()
        .unwrap();
        let head = |fill, stroke| tips::Arrowhead {
            fill,
            stroke,
            commands: vec![
                Move(P::new(1., 2.)),
                Line(P::new(5., 6.)),
                Curve(P::new(4., 3.), P::new(2., 1.), P::new(1., 2.)),
                Close,
            ],
        };
        for (fill, stroke, op) in [
            (Some(red), None, "f"),
            (None, Some(pen), "S"),
            (Some(red), Some(pen), "B"),
        ] {
            let out = stream(&[], |ctx| {
                ctx.content.set_dash_pattern([2., 3.], 1.);
                ctx.arrowhead(head(fill, stroke)).unwrap();
                assert_eq!(
                    ctx.current.unwrap().fill,
                    if fill.is_some() { 0.25 } else { 1. }
                );
            });
            assert!(out.contains("1 2 m\n5 6 l\n4 3 2 1 1 2 c\nh\n"));
            assert_eq!(out.contains("[] 0 d"), stroke.is_some());
            assert_eq!(out.contains("4 M"), stroke.is_some());
            assert_eq!(out.lines().last(), Some(op));
        }
        stream(&[], |ctx| {
            let bad = Stroke { width: -1., ..pen };
            assert!(
                ctx.arrowhead(head(None, Some(bad)))
                    .unwrap_err()
                    .contains("width")
            );
        });
    }
}
