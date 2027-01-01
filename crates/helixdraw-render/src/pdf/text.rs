use super::Ctx;
use crate::ir::{Item, MathDraw, P, PathCmd, ProjectedMathPart};
use pdf_writer::Finish;
use pdf_writer::{Name, Str, TextStr};

impl Ctx<'_> {
    pub(super) fn text(&mut self, item: &Item) -> Result<(), String> {
        let Item::Text {
            ref text,
            size,
            color: colour,
            face,
            cut,
            rotate,
            text_length,
            ..
        } = *item
        else {
            unreachable!()
        };
        if size <= 0.0 || text.is_empty() {
            return Ok(());
        }
        if !size.is_finite() || !rotate.is_finite() {
            return Err(
                "PDF writer: font size or rotation angle is not finite".to_string()
            );
        }
        let index = self
            .fonts
            .index_of(face, cut)
            .ok_or_else(|| "PDF writer: no font for this text".to_string())?;
        let entry = &self.fonts.entries[index];
        let placed = item.text_placement(self.fonts.figure_font).unwrap();
        let (bx, by) = self.xy(placed.origin)?;
        let (px, py) = self.xy(placed.center)?;
        let matrix = if rotate == 0.0 {
            [1.0, 0.0, 0.0, 1.0, bx, by]
        } else {
            let (sin, cos) = rotate.to_radians().sin_cos();
            // The glyph origin, turned about the pivot: `p + R(b - p)`. Rotating
            // the text frame at the origin and then adding `b` would move the
            // run by `(I - R)b` as well.
            let (dx, dy) = (bx - px, by - py);
            [
                cos,
                sin,
                -sin,
                cos,
                px + cos * dx - sin * dy,
                py + sin * dx + cos * dy,
            ]
        };
        let (glyphs, replacement) = entry.encode_text(text)?;
        self.alpha(colour.a, 1.0)?;
        self.fill_colour(colour)?;
        if replacement {
            let mut mark = self
                .content
                .begin_marked_content_with_properties(Name(b"Span"));
            mark.properties().actual_text(TextStr(text));
            mark.finish();
        }
        self.content.begin_text();
        self.content.set_font(Name(entry.name.as_bytes()), size);
        self.content.set_text_matrix(matrix);
        if let Some(spacing) = placed.gap {
            self.content.set_char_spacing(spacing);
        }
        self.content.show(Str(&glyphs));
        if text_length.is_some() {
            self.content.set_char_spacing(0.0);
        }
        self.content.end_text();
        if replacement {
            self.content.end_marked_content();
        }
        Ok(())
    }

    pub(super) fn math(
        &mut self,
        pos: P,
        size: f32,
        parts: &crate::ir::MathLayout,
    ) -> Result<(), String> {
        if size <= 0.0 {
            return Ok(());
        }
        let left = pos.x;
        for part in parts.projected(size) {
            match &part {
                ProjectedMathPart::Glyph {
                    at,
                    size: glyph_size,
                    font,
                    ch,
                    color,
                    ..
                } => {
                    if *glyph_size <= 0.0 {
                        continue;
                    }
                    let Some(index) = self.fonts.math_index(*font) else {
                        return Err(format!("PDF writer: math font `{font}` not found"));
                    };
                    let entry = &self.fonts.entries[index];
                    let glyph = entry.encode(*ch).ok_or_else(|| {
                        format!("PDF writer: math font `{font}` has no glyph for `{ch}`")
                    })?;
                    let (x, y) = self.xy(P::new(left + at.x, pos.y + at.y))?;
                    self.alpha(color.a, 1.0)?;
                    self.fill_colour(*color)?;
                    if glyph.actual_text {
                        let mut mark = self
                            .content
                            .begin_marked_content_with_properties(Name(b"Span"));
                        mark.properties()
                            .actual_text(TextStr(ch.encode_utf8(&mut [0; 4])));
                        mark.finish();
                    }
                    self.content.begin_text();
                    self.content
                        .set_font(Name(entry.name.as_bytes()), *glyph_size);
                    self.content.set_text_matrix([1.0, 0.0, 0.0, 1.0, x, y]);
                    let cid_bytes = glyph.cid.to_be_bytes();
                    self.content.show(Str(&cid_bytes));
                    self.content.end_text();
                    if glyph.actual_text {
                        self.content.end_marked_content();
                    }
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
                        if dash <= 0. || !dash.is_finite() {
                            return Err("PDF writer: invalid formula dash length".into());
                        }
                        let (x, y) = self.xy(P::new(left + at.x, pos.y + at.y))?;
                        let (end, _) =
                            self.xy(P::new(left + at.x + width, pos.y + at.y))?;
                        self.content.save_state();
                        self.alpha(1., color.a)?;
                        self.stroke_colour(*color)?;
                        self.content.set_line_width(*thickness);
                        self.content
                            .set_line_cap(pdf_writer::types::LineCapStyle::ButtCap);
                        self.content.set_dash_pattern([dash, dash], 0.);
                        self.content.move_to(x, y);
                        self.content.line_to(end, y);
                        self.content.stroke();
                        self.content.restore_state();
                        self.current = None;
                        continue;
                    }
                    let min = P::new(left + at.x, pos.y + at.y - thickness * 0.5);
                    let max = P::new(min.x + width, min.y + thickness);
                    self.rectangle(min, max, *color)?;
                }
                ProjectedMathPart::Rect { at, size, color } => {
                    let min = P::new(left + at.x, pos.y + at.y);
                    let max = P::new(min.x + size.x, min.y + size.y);
                    self.rectangle(min, max, *color)?;
                }
                ProjectedMathPart::Path {
                    cmds,
                    fill,
                    width,
                    color,
                } => {
                    let mut current = P::new(0.0, 0.0);
                    let mut subpath_start = None;
                    for cmd in cmds.iter() {
                        match cmd {
                            PathCmd::Move(p) => {
                                let (x, y) = self.xy(P::new(left + p.x, pos.y + p.y))?;
                                self.content.move_to(x, y);
                                current = p;
                                subpath_start = Some(p);
                            }
                            PathCmd::Line(p) => {
                                let (x, y) = self.xy(P::new(left + p.x, pos.y + p.y))?;
                                self.content.line_to(x, y);
                                current = p;
                            }
                            PathCmd::Quad(c, p) => {
                                // A quadratic is the cubic whose two controls
                                // split the trip at a third and two thirds.
                                let c1 = P::new(
                                    current.x + 2.0 / 3.0 * (c.x - current.x),
                                    current.y + 2.0 / 3.0 * (c.y - current.y),
                                );
                                let c2 = P::new(
                                    p.x + 2.0 / 3.0 * (c.x - p.x),
                                    p.y + 2.0 / 3.0 * (c.y - p.y),
                                );
                                let (c1x, c1y) =
                                    self.xy(P::new(left + c1.x, pos.y + c1.y))?;
                                let (c2x, c2y) =
                                    self.xy(P::new(left + c2.x, pos.y + c2.y))?;
                                let (x, y) = self.xy(P::new(left + p.x, pos.y + p.y))?;
                                self.content.cubic_to(c1x, c1y, c2x, c2y, x, y);
                                current = p;
                            }
                            PathCmd::Cubic(c1, c2, p) => {
                                let (c1x, c1y) =
                                    self.xy(P::new(left + c1.x, pos.y + c1.y))?;
                                let (c2x, c2y) =
                                    self.xy(P::new(left + c2.x, pos.y + c2.y))?;
                                let (x, y) = self.xy(P::new(left + p.x, pos.y + p.y))?;
                                self.content.cubic_to(c1x, c1y, c2x, c2y, x, y);
                                current = p;
                            }
                            PathCmd::Close => {
                                self.content.close_path();
                                if let Some(start) = subpath_start {
                                    current = start;
                                }
                            }
                        }
                    }
                    if *fill {
                        self.alpha(color.a, 1.0)?;
                        self.fill_colour(*color)?;
                        self.content.fill_nonzero();
                    } else {
                        if !width.is_finite() || *width < 0.0 {
                            return Err("PDF writer: line width must be a finite positive number".to_string());
                        }
                        self.alpha(1.0, color.a)?;
                        self.stroke_colour(*color)?;
                        self.stroke_state(&MathDraw::outline_stroke(*color, *width));
                        self.content.stroke();
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ir::{
        Anchor, Bounds, Drawing, Rgba,
        font::{Cut, Face, Font},
    };

    #[test]
    fn character_spacing_is_reset_before_the_next_text_object() {
        let label = |text_length| Item::Text {
            pos: P::new(5., 10.),
            anchor: Anchor::West,
            text: "AB".into(),
            size: 10.,
            color: Rgba::rgb(0., 0., 0.),
            face: Face::Mono,
            cut: Cut::Plain,
            rotate: 0.,
            text_length,
        };
        let items = [label(Some(16.)), label(None)];
        let pdf = super::super::to_pdf(Drawing {
            items: &items,
            bounds: Bounds {
                min: P::new(0., 0.),
                max: P::new(24., 20.),
            },
            font: Font::builtin(),
        })
        .unwrap();
        let content = String::from_utf8_lossy(&pdf);
        let commands = content
            .lines()
            .filter(|line| line.ends_with(" Tc"))
            .collect::<Vec<_>>();
        assert_eq!(commands, ["4 Tc", "0 Tc"]);
        assert_eq!(content.matches("1 0 0 1 5 10 Tm").count(), 2);
    }

    use super::super::tests::stream;
    use crate::ir::{MathLayout, MathPath, MathStyle, font::math::FontId};

    #[test]
    fn turned_monospace_text_keeps_the_center_of_the_adjusted_run_fixed() {
        let label = Item::Text {
            pos: P::new(30., 20.),
            anchor: Anchor::East,
            text: "AB".into(),
            size: 10.,
            color: Rgba::rgb(0., 0., 0.),
            face: Face::Mono,
            cut: Cut::Plain,
            rotate: 90.,
            text_length: Some(16.),
        };
        let commands = stream(std::slice::from_ref(&label), |ctx| {
            ctx.text(&label).unwrap()
        });
        // The left baseline (14, 20) turns about the line center (22, 23.35).
        let matrix = commands
            .lines()
            .find_map(|l| l.strip_suffix(" Tm"))
            .unwrap();
        let numbers: Vec<f32> = matrix
            .split_whitespace()
            .map(|x| x.parse().unwrap())
            .collect();
        assert_eq!(numbers.len(), 6);
        for (actual, expected) in
            numbers.into_iter().zip([0., 1., -1., 0., 25.35, 15.35])
        {
            assert!((actual - expected).abs() < 1e-5, "{commands}");
        }
        assert!(commands.contains("4 Tc\n(AB) Tj\n0 Tc"));
    }

    fn layout(items: Vec<MathDraw>) -> MathLayout {
        MathLayout {
            width: 2.,
            height: 1.,
            depth: 0.25,
            baseline: 1.,
            axis: 0.25,
            items,
        }
    }

    #[test]
    fn math_characters_share_a_subset_and_scale_about_their_own_baselines() {
        let color = Rgba::rgb(0., 0., 0.);
        let glyph = |ch: char, x, y, scale| MathDraw::Glyph {
            x,
            y,
            scale,
            font: FontId::MathItalic,
            char_code: ch as u32,
            color,
        };
        let parts = layout(vec![glyph('x', 0., 1., 1.), glyph('𝑥', 0.75, 0.5, 0.5)]);
        let item = Item::Math {
            pos: P::new(0., 0.),
            anchor: Anchor::West,
            latex: String::new(),
            size: 12.,
            color,
            rotate: 0.,
            style: MathStyle::Inline,
            metrics: parts.metrics(12.),
            parts: parts.clone(),
        };
        let output = stream(&[item], |ctx| {
            ctx.math(P::new(2., 4.), 12., &parts).unwrap();
            let missing = layout(vec![glyph('y', 0., 1., 1.)]);
            assert!(
                ctx.math(P::new(0., 0.), 12., &missing)
                    .unwrap_err()
                    .contains("no glyph")
            );
        });
        assert!(output.contains("12 Tf\n1 0 0 1 2 4 Tm"));
        assert!(output.contains("6 Tf\n1 0 0 1 11 10 Tm"));
        let codes = output
            .lines()
            .filter(|line| line.ends_with(" Tj"))
            .collect::<Vec<_>>();
        assert_eq!(codes.len(), 2);
        assert_eq!(codes[0], codes[1]);
        assert_eq!(output.matches("/ActualText").count(), 1);
        assert_eq!(output.matches("EMC").count(), 1);
    }

    #[test]
    fn dashed_rules_do_not_change_solid_rule_or_rectangle_positions() {
        let color = Rgba::rgb(0., 1., 0.);
        let rule = |y, dashed| MathDraw::Line {
            x: 0.25,
            y,
            width: 1.,
            thickness: 0.125,
            color,
            dashed,
        };
        let parts = layout(vec![
            rule(0.25, true),
            rule(0.5, false),
            MathDraw::Rect {
                x: 0.25,
                y: 0.75,
                width: 1.,
                height: 0.125,
                color,
            },
        ]);
        let output = stream(&[], |ctx| ctx.math(P::new(2., 4.), 16., &parts).unwrap());
        assert!(output.contains("[6 6] 0 d\n6 16 m\n22 16 l\nS\nQ"));
        assert!(output.contains("6 11 m\n22 11 l\n22 13 l\n6 13 l\nh\nf"));
        assert!(output.contains("6 6 m\n22 6 l\n22 8 l\n6 8 l\nh\nf"));
        assert_eq!(output.matches(" d\n").count(), 1);
    }

    #[test]
    fn outlined_math_curves_follow_the_previous_segment_in_scaled_coordinates() {
        use MathPath::*;
        let parts = layout(vec![MathDraw::Path {
            x: 0.5,
            y: 0.,
            fill: false,
            color: Rgba::rgb(0., 0., 1.),
            commands: vec![
                MoveTo { x: 0., y: 1. },
                LineTo { x: 0.25, y: 1. },
                QuadTo {
                    x1: 0.5,
                    y1: 0.5,
                    x: 0.75,
                    y: 1.,
                },
                CubicTo {
                    x1: 1.,
                    y1: 1.,
                    x2: 1.25,
                    y2: 0.5,
                    x: 1.5,
                    y: 0.5,
                },
                Close,
            ],
        }]);
        let output = stream(&[], |ctx| ctx.math(P::new(2., 4.), 12., &parts).unwrap());
        assert!(
            output.contains("8 4 m\n11 4 l\n13 8 15 8 17 4 c\n20 4 23 10 26 10 c\nh")
        );
        assert!(output.trim_end().ends_with("[] 0 d\nS"));
    }
}
