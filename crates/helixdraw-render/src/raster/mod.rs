//! Shared pixel drawing for bitmap layers, vector exports and terminal previews.
use super::{FADE_SOLID, ball_stops};
use crate::{Font, geom, ir::*, tips, tips::Placed};
use helixdraw_ir::font as fonts;
use tiny_skia::{self as sk, PathBuilder, Transform};

mod effects;
mod layers;
pub(super) use layers::paint;
mod scatter;
pub use layers::{Layer, Raster, rasterize};
pub(super) use scatter::paint as paint_scatter;

use helixdraw_geometry::scatter::MAX_PIXELS;

fn ink(c: Rgba) -> sk::Paint<'static> {
    let mut paint = sk::Paint::default();
    let byte = |x: f32| (x.clamp(0., 1.) * 255.).round() as u8;
    paint.set_color_rgba8(byte(c.r), byte(c.g), byte(c.b), byte(c.a));
    paint
}
fn rule(rule: FillRule) -> sk::FillRule {
    match rule {
        FillRule::EvenOdd => sk::FillRule::EvenOdd,
        FillRule::NonZero => sk::FillRule::Winding,
    }
}

fn path(item: &Item) -> Result<sk::Path, String> {
    let mut b = PathBuilder::new();
    if let Item::Path { subpaths, .. } = item {
        for sub in subpaths {
            b.move_to(sub.start.x, sub.start.y);
            for seg in &sub.segs {
                match *seg {
                    Seg::Line(p) => b.line_to(p.x, p.y),
                    Seg::Curve { c1, c2, to } => {
                        b.cubic_to(c1.x, c1.y, c2.x, c2.y, to.x, to.y)
                    }
                }
            }
            if sub.closed {
                b.close()
            }
        }
    } else {
        return trace(&geom::resolve(item).ok_or("PNG writer: missing geometry")?);
    }
    b.finish().ok_or_else(|| "PNG writer: empty path".into())
}

fn trace(g: &geom::Path) -> Result<sk::Path, String> {
    let mut b = PathBuilder::new();
    for (i, seg) in g.segs.iter().enumerate() {
        match *seg {
            geom::Seg::Line { a, b: p } => {
                if i == 0 {
                    b.move_to(a.x, a.y)
                }
                b.line_to(p.x, p.y)
            }
            geom::Seg::Cubic { p0, c1, c2, p3 } => {
                if i == 0 {
                    b.move_to(p0.x, p0.y)
                }
                b.cubic_to(c1.x, c1.y, c2.x, c2.y, p3.x, p3.y)
            }
            geom::Seg::Arc {
                center,
                r,
                from,
                sweep,
            } => {
                for (j, (a, c, d, p)) in geom::arc_cubics(center, r, from, sweep)
                    .into_iter()
                    .enumerate()
                {
                    if i == 0 && j == 0 {
                        b.move_to(a.x, a.y)
                    }
                    b.cubic_to(c.x, c.y, d.x, d.y, p.x, p.y)
                }
            }
        }
    }
    if g.closed {
        b.close()
    }
    b.finish().ok_or_else(|| "PNG writer: empty path".into())
}

struct Canvas<'a> {
    pixels: &'a mut sk::Pixmap,
    transform: Transform,
    mask: Option<&'a sk::Mask>,
}
impl Canvas<'_> {
    fn markers(
        &mut self,
        batch: &crate::ir::Markers,
        font: &Font,
        clip: super::ClipBounds,
    ) -> Result<(), String> {
        for path in clip.paths(batch, font) {
            self.draw(&[path], font, clip)?;
        }
        Ok(())
    }

    fn draw(
        &mut self,
        items: &[Item],
        font: &Font,
        clip: super::ClipBounds,
    ) -> Result<(), String> {
        let t = self.transform;
        for item in items {
            match item {
                Item::Markers(batch) => self.markers(batch, font, clip)?,
                Item::Opacity { items, opacity, .. } => {
                    let mut buffer =
                        sk::Pixmap::new(self.pixels.width(), self.pixels.height())
                            .ok_or("Invalid group dimensions")?;
                    Canvas {
                        pixels: &mut buffer,
                        transform: t,
                        mask: None,
                    }
                    .draw(items, font, clip)?;
                    self.pixels.draw_pixmap(
                        0,
                        0,
                        buffer.as_ref(),
                        &sk::PixmapPaint {
                            opacity: *opacity,
                            ..Default::default()
                        },
                        Transform::identity(),
                        self.mask,
                    );
                }
                Item::Clip { region, items } => {
                    let p = path(region)?;
                    let r =
                        rule(region.style().ok_or("PNG writer: invalid clip")?.fillrule);
                    let mask = if let Some(parent) = self.mask {
                        let mut mask = parent.clone();
                        mask.intersect_path(&p, r, true, t);
                        mask
                    } else {
                        let mut mask =
                            sk::Mask::new(self.pixels.width(), self.pixels.height())
                                .ok_or("PNG writer: invalid mask")?;
                        mask.fill_path(&p, r, true, t);
                        mask
                    };
                    Canvas {
                        pixels: self.pixels,
                        transform: t,
                        mask: Some(&mask),
                    }
                    .draw(
                        items,
                        font,
                        clip.within(item, font, 1. / t.sx.abs().min(t.sy.abs())),
                    )?;
                }
                Item::Point { .. } => {
                    if let Some((pos, c)) = item.dot() {
                        let p = PathBuilder::from_circle(pos.x, pos.y, Item::DOT_RADIUS)
                            .ok_or("PNG writer: invalid dot")?;
                        self.fill(&p, c, t)
                    }
                }
                Item::Text {
                    size,
                    color,
                    face,
                    cut,
                    rotate,
                    ..
                } => {
                    if *size <= 0. || color.a == 0. {
                        continue;
                    }
                    let file = fonts::outline_font(*face, font, *cut)
                        .map_err(|e| format!("PNG writer: {e}"))?;
                    let placed = item.text_placement(font).unwrap();
                    let turn =
                        t.pre_rotate_at(*rotate, placed.center.x, placed.center.y);
                    for (ch, pos) in placed.positions() {
                        self.glyph(
                            &file,
                            ch,
                            *size,
                            *color,
                            turn.pre_translate(pos.x, pos.y),
                        )?;
                    }
                }
                Item::Math {
                    pos,
                    anchor,
                    rotate,
                    metrics,
                    parts,
                    size,
                    ..
                } => {
                    if *size <= 0. {
                        continue;
                    }
                    let placed = metrics.place(*pos, *anchor);
                    let turn = t
                        .pre_rotate_at(*rotate, placed.center.x, placed.center.y)
                        .pre_translate(placed.origin.x, placed.origin.y);
                    let faces = fonts::math::Faces::new(font);
                    for part in parts.projected(*size) {
                        self.math_part(&part, turn, &faces)?
                    }
                }
                _ => {
                    let style = item.style().ok_or("PNG writer: unknown item")?;
                    let geometry = if style.arrow == Arrow::No {
                        None
                    } else {
                        Some(
                            geom::resolve(item)
                                .ok_or("PNG writer: invalid arrow path")?,
                        )
                    };
                    let shaft = match &geometry {
                        Some(g) if !matches!(item, Item::Path { .. }) => trace(g)?,
                        _ => path(item)?,
                    };
                    if let Some(fade) = style.fading {
                        let (bounds, heads) =
                            crate::faded_ink(item, font, geometry.as_ref());
                        if let Some(bounds) = bounds {
                            self.faded(&shaft, style, fade, bounds, heads)?;
                        } else {
                            self.paint_item(&shaft, style, heads)?;
                        }
                    } else {
                        let heads =
                            geometry.iter().flat_map(|g| tips::arrowheads(g, style));
                        self.paint_item(&shaft, style, heads)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn paint_item(
        &mut self,
        shaft: &sk::Path,
        style: &Style,
        heads: impl IntoIterator<Item = tips::Arrowhead>,
    ) -> Result<(), String> {
        self.shape(shaft, style)?;
        for head in heads {
            self.arrowhead(head)?;
        }
        Ok(())
    }

    fn arrowhead(&mut self, tip: tips::Arrowhead) -> Result<(), String> {
        let mut b = PathBuilder::new();
        for cmd in tip.commands {
            match cmd {
                Placed::Move(p) => b.move_to(p.x, p.y),
                Placed::Line(p) => b.line_to(p.x, p.y),
                Placed::Curve(a, d, p) => b.cubic_to(a.x, a.y, d.x, d.y, p.x, p.y),
                Placed::Close => b.close(),
            }
        }
        let path = b.finish().ok_or("PNG writer: invalid arrow")?;
        if let Some(fill) = tip.fill {
            self.fill(&path, fill, self.transform);
        }
        if let Some(pen) = tip.stroke {
            self.stroke(&path, &pen, self.transform)?;
        }
        Ok(())
    }

    fn shape(&mut self, p: &sk::Path, style: &Style) -> Result<(), String> {
        for pass in style.paint_passes() {
            if let Some(Paint::Pattern { tile, color }) = pass.fill {
                self.pattern(p, rule(pass.fillrule), tile, color)?;
            } else if let Some(fill) = pass.fill {
                self.pixels.fill_path(
                    p,
                    &fill_paint(fill, p)?,
                    rule(pass.fillrule),
                    self.transform,
                    self.mask,
                );
            }
            if let Some(pen) = pass.stroke {
                self.stroke(p, &pen, self.transform)?;
            }
        }
        Ok(())
    }

    fn stroke(&mut self, p: &sk::Path, s: &Stroke, t: Transform) -> Result<(), String> {
        let pen = sk::Stroke {
            width: s.width,
            line_cap: match s.cap {
                Cap::Butt => sk::LineCap::Butt,
                Cap::Round => sk::LineCap::Round,
                Cap::Rect => sk::LineCap::Square,
            },
            line_join: match s.join {
                Join::Miter => sk::LineJoin::Miter,
                Join::Round => sk::LineJoin::Round,
                Join::Bevel => sk::LineJoin::Bevel,
            },
            miter_limit: s.miterlimit,
            dash: s
                .dash
                .map(|d| {
                    sk::StrokeDash::new(d.parts().to_vec(), s.dashphase)
                        .ok_or("PNG writer: invalid dash")
                })
                .transpose()?,
        };
        if pen.width > 0. {
            self.pixels
                .stroke_path(p, &ink(s.color), &pen, t, self.mask);
        }
        Ok(())
    }

    fn fill(&mut self, p: &sk::Path, c: Rgba, t: Transform) {
        self.pixels
            .fill_path(p, &ink(c), sk::FillRule::Winding, t, self.mask)
    }
    fn glyph(
        &mut self,
        file: &ttf_parser::Face<'_>,
        ch: char,
        size: f32,
        c: Rgba,
        t: Transform,
    ) -> Result<(), String> {
        let id = file
            .glyph_index(ch)
            .filter(|id| id.0 != 0)
            .ok_or_else(|| format!("PNG writer: missing glyph for {ch}"))?;
        if file.glyph_hor_advance(id).is_none() {
            return Err("PNG writer: missing advance".into());
        }
        if !ch.is_whitespace() {
            let mut outline = Outline(PathBuilder::new());
            file.outline_glyph(id, &mut outline)
                .ok_or_else(|| format!("PNG writer: missing outline for {ch}"))?;
            let scale = size / f32::from(file.units_per_em());
            self.fill(
                &outline.0.finish().ok_or("PNG writer: empty glyph")?,
                c,
                t.pre_scale(scale, scale),
            );
        }
        Ok(())
    }
    fn math_part(
        &mut self,
        part: &ProjectedMathPart<'_>,
        t: Transform,
        faces: &fonts::math::Faces<'_>,
    ) -> Result<(), String> {
        match part {
            ProjectedMathPart::Glyph {
                at,
                size,
                font,
                slot,
                color,
                ..
            } => {
                if *size <= 0. {
                    return Ok(());
                }
                let face = faces
                    .face(*font, *slot)
                    .ok_or_else(|| format!("PNG writer: missing math font {font}"))?;
                self.glyph(face, *slot, *size, *color, t.pre_translate(at.x, at.y))?;
            }
            ProjectedMathPart::Rule {
                at,
                width,
                thickness,
                color,
                dashed,
            } => {
                if *dashed {
                    let dash = MathDraw::DASH_FACTOR * thickness;
                    let pattern = sk::StrokeDash::new(vec![dash, dash], 0.)
                        .ok_or("PNG writer: invalid formula dash length")?;
                    let mut path = PathBuilder::new();
                    path.move_to(at.x, at.y);
                    path.line_to(at.x + width, at.y);
                    self.pixels.stroke_path(
                        &path.finish().ok_or("PNG writer: invalid rule")?,
                        &ink(*color),
                        &sk::Stroke {
                            width: *thickness,
                            dash: Some(pattern),
                            ..Default::default()
                        },
                        t,
                        self.mask,
                    );
                    return Ok(());
                }
                let rect = sk::Rect::from_xywh(
                    at.x,
                    at.y - thickness * 0.5,
                    *width,
                    *thickness,
                )
                .ok_or("PNG writer: invalid rule")?;
                self.pixels.fill_rect(rect, &ink(*color), t, self.mask);
            }
            ProjectedMathPart::Rect { at, size, color } => {
                let rect = sk::Rect::from_xywh(at.x, at.y, size.x, size.y)
                    .ok_or("PNG writer: invalid rectangle")?;
                self.pixels.fill_rect(rect, &ink(*color), t, self.mask);
            }
            ProjectedMathPart::Path {
                cmds,
                fill,
                width,
                color,
            } => {
                let mut b = PathBuilder::new();
                for cmd in cmds.iter() {
                    match cmd {
                        PathCmd::Move(p) => b.move_to(p.x, p.y),
                        PathCmd::Line(p) => b.line_to(p.x, p.y),
                        PathCmd::Quad(a, p) => b.quad_to(a.x, a.y, p.x, p.y),
                        PathCmd::Cubic(a, d, p) => {
                            b.cubic_to(a.x, a.y, d.x, d.y, p.x, p.y)
                        }
                        PathCmd::Close => b.close(),
                    }
                }
                let p = b.finish().ok_or("PNG writer: empty formula path")?;
                if *fill {
                    self.fill(&p, *color, t)
                } else {
                    self.stroke(&p, &MathDraw::outline_stroke(*color, *width), t)?;
                }
            }
        }
        Ok(())
    }
}
struct Outline(PathBuilder);
impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y)
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(a, b, x, y)
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.cubic_to(a, b, c, d, x, y)
    }
    fn close(&mut self) {
        self.0.close()
    }
}

fn fill_paint(fill: Paint, path: &sk::Path) -> Result<sk::Paint<'static>, String> {
    use sk::{GradientStop, Point, SpreadMode};
    let bounds = path
        .compute_tight_bounds()
        .ok_or("PNG writer: invalid fill bounds")?;
    let t = Transform::from_row(
        bounds.width(),
        0.,
        0.,
        bounds.height(),
        bounds.left(),
        bounds.top(),
    );
    let stops = |a: Rgba, b: Rgba| -> Result<Vec<GradientStop>, String> {
        let color = |c: Rgba| {
            sk::Color::from_rgba(c.r, c.g, c.b, c.a)
                .ok_or("PNG writer: invalid gradient color")
        };
        Ok(vec![
            GradientStop::new(0., color(a)?),
            GradientStop::new(1., color(b)?),
        ])
    };
    let shader = match fill {
        Paint::Solid(c) => return Ok(ink(c)),
        Paint::Shade { top, bottom, angle } => {
            let (sin, cos) = angle.to_radians().sin_cos();
            let r = 0.5 * (sin.abs() + cos.abs());
            sk::LinearGradient::new(
                Point::from_xy(0.5 - r * sin, 0.5 + r * cos),
                Point::from_xy(0.5 + r * sin, 0.5 - r * cos),
                stops(top, bottom)?,
                SpreadMode::Pad,
                t,
            )
        }
        Paint::Radial { center, edge } => {
            let mid = Point::from_xy(0.5, 0.5);
            sk::RadialGradient::new(
                mid,
                0.,
                mid,
                0.5,
                stops(center, edge)?,
                SpreadMode::Pad,
                t,
            )
        }
        Paint::Ball(c) | Paint::Fade(c) => {
            let mid = Point::from_xy(0.5, 0.5);
            let (focus, radius, colors) = if matches!(fill, Paint::Ball(_)) {
                (Point::from_xy(0.3, 0.7), 1., ball_stops(c).to_vec())
            } else {
                (
                    mid,
                    0.5,
                    vec![(0., c), (FADE_SOLID, c), (1., Rgba { a: 0., ..c })],
                )
            };
            let stops = colors
                .into_iter()
                .map(|(at, c)| {
                    sk::Color::from_rgba(c.r, c.g, c.b, c.a)
                        .map(|v| GradientStop::new(at, v))
                        .ok_or("PNG writer: invalid gradient")
                })
                .collect::<Result<Vec<_>, _>>()?;
            sk::RadialGradient::new(focus, 0., mid, radius, stops, SpreadMode::Pad, t)
        }
        Paint::Pattern { .. } => unreachable!(),
    }
    .ok_or("PNG writer: invalid gradient")?;
    Ok(sk::Paint {
        shader,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_subpaths_keep_their_own_moves_and_closures() {
        let a = P::new(0., 1.);
        let b = P::new(2., 3.);
        let empty = Item::Path {
            subpaths: vec![],
            style: Style::default(),
        };
        assert!(path(&empty).unwrap_err().contains("empty path"));
        let shape = Item::Path {
            subpaths: vec![
                Subpath::new(a, vec![Seg::Line(b)], true),
                Subpath::new(
                    b,
                    vec![Seg::Curve {
                        c1: b,
                        c2: a,
                        to: a,
                    }],
                    false,
                ),
            ],
            style: Style::default(),
        };
        use sk::PathSegment::*;
        let segments = path(&shape).unwrap().segments().collect::<Vec<_>>();
        let a = sk::Point::from_xy(0., 1.);
        let b = sk::Point::from_xy(2., 3.);
        assert_eq!(
            segments,
            [MoveTo(a), LineTo(b), Close, MoveTo(b), CubicTo(b, a, a)]
        );
    }

    #[test]
    fn a_gradient_rejects_nonfinite_stops() {
        let p = PathBuilder::from_circle(3., 3., 2.).unwrap();
        let bad = Rgba::rgb(f32::NAN, 0., 0.);
        for paint in [
            Paint::Radial {
                center: bad,
                edge: Rgba::rgb(1., 1., 1.),
            },
            Paint::Fade(bad),
        ] {
            assert!(
                fill_paint(paint, &p)
                    .err()
                    .unwrap()
                    .contains("invalid gradient")
            );
        }
    }

    const RED: Rgba = Rgba::rgb(1., 0., 0.);
    const BLUE: Rgba = Rgba::rgb(0., 0., 1.);

    fn pixels(items: &[Item]) -> Result<sk::Pixmap, String> {
        let mut pixels = sk::Pixmap::new(64, 32).unwrap();
        Canvas {
            pixels: &mut pixels,
            transform: Transform::from_row(1., 0., 0., -1., 0., 32.),
            mask: None,
        }
        .draw(items, Font::builtin(), Default::default())?;
        Ok(pixels)
    }

    fn block(min: P, max: P, fill: Paint) -> Item {
        Item::Rect {
            min,
            max,
            radius: 0.,
            style: Style {
                fill: Some(fill),
                ..Default::default()
            },
        }
    }

    #[test]
    fn an_isolated_group_intersects_both_clips_without_clipping_the_next_dot() {
        let o = P::new(0., 0.);
        let far = P::new(64., 32.);
        let group = Item::Opacity {
            opacity: 0.5,
            excluded: vec![1],
            items: vec![
                block(o, far, Paint::Solid(RED)),
                block(P::new(16., 0.), far, Paint::Solid(BLUE)),
            ],
        };
        let clipped = Item::Clip {
            region: Box::new(block(o, P::new(32., 32.), Paint::Solid(RED))),
            items: vec![Item::Clip {
                region: Box::new(block(o, P::new(64., 16.), Paint::Solid(RED))),
                items: vec![group],
            }],
        };
        let dot = |on| Item::Point {
            pos: P::new(48.5, 24.5),
            dot: on,
            name: String::new(),
            style: Style {
                stroke: Some(if on { BLUE } else { RED }),
                ..Default::default()
            },
        };
        let pix = pixels(&[clipped, dot(true), dot(false)]).unwrap();
        for (x, y, r, b, a) in [
            (8, 24, 128, 0, 128),
            (24, 24, 0, 128, 128),
            (24, 8, 0, 0, 0),
            (48, 24, 0, 0, 0),
            (48, 7, 0, 255, 255),
        ] {
            let p = pix.pixel(x, y).unwrap();
            assert_eq!((p.red(), p.blue(), p.alpha()), (r, b, a), "{x} {y}");
        }
    }

    #[test]
    fn raster_shading_uses_the_shape_box_in_y_up_drawing_coordinates() {
        let render =
            |fill| pixels(&[block(P::new(8., 4.), P::new(56., 28.), fill)]).unwrap();
        let linear = render(Paint::Shade {
            top: RED,
            bottom: BLUE,
            angle: 90.,
        });
        assert!(linear.pixel(9, 16).unwrap().red() > 240);
        assert!(linear.pixel(54, 16).unwrap().blue() > 240);
        let radial = render(Paint::Radial {
            center: RED,
            edge: BLUE,
        });
        assert!(radial.pixel(32, 16).unwrap().red() > 240);
        for (x, y) in [(8, 16), (32, 27)] {
            assert!(radial.pixel(x, y).unwrap().blue() > 240);
        }
        let ball = render(Paint::Ball(RED));
        assert!(ball.pixel(22, 11).unwrap().blue() > ball.pixel(41, 20).unwrap().blue());
        let fade = render(Paint::Fade(BLUE));
        assert_eq!(fade.pixel(48, 16).unwrap().alpha(), 255);
        assert_eq!(fade.pixel(9, 5).unwrap().alpha(), 0);
    }

    fn formula(items: Vec<MathDraw>) -> Item {
        let parts = MathLayout {
            items,
            width: 4.,
            height: 1.,
            depth: 1.,
            baseline: 1.,
            axis: 0.25,
        };
        Item::Math {
            pos: P::new(0., 16.),
            anchor: Anchor::West,
            rotate: 0.,
            latex: String::new(),
            size: 16.,
            metrics: parts.metrics(16.),
            parts,
            color: RED,
            style: MathStyle::Inline,
        }
    }

    #[test]
    fn raster_formula_rules_are_centered_while_rectangles_start_at_the_upper_edge() {
        let line = |y, dashed| MathDraw::Line {
            x: 0.,
            y,
            width: 3.,
            thickness: 0.125,
            color: BLUE,
            dashed,
        };
        let items = [formula(vec![
            line(0.5, false),
            line(1., true),
            MathDraw::Rect {
                x: 0.,
                y: 1.5,
                width: 3.,
                height: 0.125,
                color: RED,
            },
        ])];
        let pix = pixels(&items).unwrap();
        let at = |x, y| pix.pixel(x, y).unwrap();
        for x in [2, 9, 14] {
            assert_eq!(at(x, 7).blue(), 255);
            assert_eq!(at(x, 8).blue(), 255);
            assert_eq!(at(x, 9).alpha(), 0);
            assert_eq!(at(x, 15).blue(), if x == 9 { 0 } else { 255 });
            assert_eq!(at(x, 23).alpha(), 0);
            assert_eq!(at(x, 24).red(), 255);
            assert_eq!(at(x, 25).red(), 255);
        }
    }

    #[test]
    fn mathematical_outlines_preserve_fill_state_and_local_curve_coordinates() {
        use MathPath::*;
        let contour = |x, fill| MathDraw::Path {
            x,
            y: 0.5,
            fill,
            color: BLUE,
            commands: vec![
                MoveTo { x: 0., y: 0. },
                LineTo { x: 1., y: 0. },
                QuadTo {
                    x1: 1.5,
                    y1: 0.5,
                    x: 1.,
                    y: 1.,
                },
                CubicTo {
                    x1: 0.75,
                    y1: 1.5,
                    x2: 0.25,
                    y2: 1.5,
                    x: 0.,
                    y: 1.,
                },
                Close,
            ],
        };
        let pix =
            pixels(&[formula(vec![contour(0.5, true), contour(2.5, false)])]).unwrap();
        assert_eq!(pix.pixel(16, 16).unwrap().blue(), 255);
        assert_eq!(pix.pixel(48, 16).unwrap().alpha(), 0);
        for (x, y) in [(40, 16), (48, 8), (59, 16), (48, 29)] {
            assert!(pix.pixel(x, y).unwrap().blue() > 0, "{x} {y}");
        }
    }

    #[test]
    fn invisible_math_glyphs_skip_lookup_while_visible_missing_slots_report_the_character()
     {
        use crate::ir::math_font::FontId;
        let glyph = |ch: char, scale| MathDraw::Glyph {
            x: 0.5,
            y: 1.,
            font: FontId::MainRegular,
            char_code: ch as u32,
            scale,
            color: RED,
        };
        let visible = pixels(&[formula(vec![glyph('A', 1.), glyph('🙂', 0.)])]).unwrap();
        assert!(visible.pixels().iter().any(|p| p.red() > 200));
        assert!(visible.pixels()[64 * 16..].iter().all(|p| p.alpha() == 0));
        let err = pixels(&[formula(vec![glyph('🙂', 1.)])]).unwrap_err();
        assert!(err.contains("missing glyph") && err.contains('🙂'), "{err}");
    }

    #[test]
    fn a_fitted_space_advances_without_adding_any_pixels() {
        use fonts::{Cut, Face};
        let label = |text: &str, rotate, color| Item::Text {
            text: text.into(),
            pos: P::new(12., 11.),
            anchor: Anchor::West,
            face: Face::Mono,
            cut: Cut::Plain,
            size: 12.,
            rotate,
            color,
            text_length: Some(40.),
        };
        for angle in [0., 180.] {
            let normal = pixels(&[label("WW", angle, RED)]).unwrap();
            let spaced = pixels(&[label("W W", angle, RED)]).unwrap();
            assert!(normal.data() == spaced.data());
            let visible = |from: usize, to: usize| {
                spaced
                    .pixels()
                    .as_chunks::<64>()
                    .0
                    .iter()
                    .any(|row| row[from..to].iter().any(|px| px.red() > 128))
            };
            assert!(visible(12, 20) && visible(44, 52));
            assert!(!visible(20, 44));
        }
        let missing = label("🙂", 0., RED);
        assert!(
            pixels(&[missing])
                .unwrap_err()
                .contains("missing glyph for 🙂")
        );
        let transparent = label("🙂", 0., Rgba { a: 0., ..RED });
        assert!(
            pixels(&[transparent])
                .unwrap()
                .pixels()
                .iter()
                .all(|p| p.alpha() == 0)
        );
    }

    #[test]
    fn butt_round_and_square_caps_cover_different_parts_of_the_endpoint() {
        let render = |cap| {
            pixels(&[Item::Line {
                pts: vec![P::new(16., 16.), P::new(48., 16.)],
                closed: false,
                style: Style {
                    stroke: Some(RED),
                    width: 12.,
                    cap,
                    ..Style::default()
                },
            }])
            .unwrap()
        };
        for (cap, edge, corner) in [
            (Cap::Butt, 0, 0),
            (Cap::Round, 255, 0),
            (Cap::Rect, 255, 255),
        ] {
            let pix = render(cap);
            for x in [11, 52] {
                assert_eq!(pix.pixel(x, 16).unwrap().alpha(), edge, "{cap:?}");
                assert_eq!(pix.pixel(x, 10).unwrap().alpha(), corner, "{cap:?}");
            }
        }
    }

    #[test]
    fn a_side_fade_covers_the_curve_and_both_arrowheads_once() {
        let mut style = Style {
            stroke: Some(RED),
            width: 2.,
            arrow: Arrow::Both,
            ..Style::default()
        };
        let head = Tip {
            kind: TipKind::Latex,
            fill: TipFill::Colour(BLUE),
            ink: Some(BLUE),
            line: 1.,
            ..Tip::head(2.)
        };
        style.heads.start[0] = head;
        style.heads.end[0] = head;
        style.heads.nstart = 1;
        style.heads.nend = 1;
        style.heads.quick_start = true;
        style.heads.quick_end = true;
        let mut arch = Item::Curve {
            p0: P::new(6., 4.),
            c1: P::new(6., 28.),
            c2: P::new(58., 28.),
            p3: P::new(58., 4.),
            style,
        };
        let plain = pixels(std::slice::from_ref(&arch)).unwrap();
        assert!(plain.pixel(32, 10).unwrap().red() > 248);
        for x in [6, 57] {
            assert_eq!(plain.pixel(x, 23).unwrap().blue(), 255);
        }
        arch.style_mut().unwrap().fading = Some(Fading::Side {
            side: Side::East,
            angle: 0.,
        });
        let faded = pixels(&[arch]).unwrap();
        let left = faded.pixel(6, 23).unwrap();
        let right = faded.pixel(57, 23).unwrap();
        assert!(left.blue() > 215 && right.blue() < 40);
        let total = u16::from(left.blue()) + u16::from(right.blue());
        assert!(total.abs_diff(255) <= 1);
        assert!(faded.pixel(32, 10).unwrap().red().abs_diff(128) < 5);
    }
}
