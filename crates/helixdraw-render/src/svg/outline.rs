//! Shared glyph paths in font units, with SVG's downward y axis.
use crate::{
    Cut, Face, Font,
    ir::{Item, TextPlacement},
    svg::fmt,
};
use helixdraw_ir::font as fonts;
use std::{collections::HashMap, fmt::Write};
use ttf_parser::OutlineBuilder;

#[derive(Default)]
struct Path(String);
impl OutlineBuilder for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        write!(self.0, "M{x} {}", -y).unwrap();
    }
    fn line_to(&mut self, x: f32, y: f32) {
        write!(self.0, "L{x} {}", -y).unwrap();
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        write!(self.0, "Q{a} {} {x} {}", -b, -y).unwrap();
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        write!(self.0, "C{a} {} {c} {} {x} {}", -b, -d, -y).unwrap();
    }
    fn close(&mut self) {
        self.0.push('Z');
    }
}

#[derive(Default)]
pub(crate) struct Outlines {
    ids: HashMap<(Face, Cut, u16), usize>,
    pub(crate) defs: String,
}

impl Outlines {
    pub(crate) fn write(
        &mut self,
        out: &mut String,
        item: &Item,
        font: &Font,
        turn: &str,
        placed: &TextPlacement<'_>,
    ) -> Result<(), String> {
        let Item::Text {
            size,
            color,
            face,
            cut,
            ..
        } = item
        else {
            unreachable!()
        };
        let file = fonts::outline_font(*face, font, *cut)
            .map_err(|e| format!("SVG writer: {e}"))?;
        let scale = size / f32::from(file.units_per_em());
        writeln!(out, r#"<g fill="{}"{turn}>"#, color.hex()).unwrap();
        for (ch, pos) in placed.positions() {
            let glyph = crate::svg::glyph(&file, *face, *cut, ch)?;
            if file.glyph_hor_advance(glyph).is_none() {
                return Err(format!("SVG writer: missing advance for `{ch}`"));
            }
            if !ch.is_whitespace() {
                let key = (*face, *cut, glyph.0);
                let id = if let Some(&id) = self.ids.get(&key) {
                    id
                } else {
                    let mut path = Path::default();
                    file.outline_glyph(glyph, &mut path).ok_or_else(|| {
                        format!(
                            "SVG writer: no outline for `{ch}` (U+{:04X})",
                            ch as u32
                        )
                    })?;
                    let id = self.ids.len();
                    self.ids.insert(key, id);
                    writeln!(self.defs, r#"<path id="glyph{id}" d="{}"/>"#, path.0)
                        .unwrap();
                    id
                };
                writeln!(
                    out,
                    r##"<use xlink:href="#glyph{id}" transform="translate({} {}) scale({scale})"/>"##,
                    fmt(pos.x), fmt(-pos.y)
                ).unwrap();
            }
        }
        out.push_str("</g>\n");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_control_points_are_reflected_into_svg_coordinates() {
        let mut p = Path::default();
        p.move_to(1., 2.);
        p.line_to(3., -4.);
        p.quad_to(5., 6., 7., 8.);
        p.curve_to(1., 2., 3., 4., 5., 6.);
        p.close();
        assert_eq!(p.0, "M1 -2L3 4Q5 -6 7 -8C1 -2 3 -4 5 -6Z");
    }

    #[test]
    fn outlines_share_paths_across_sizes_but_not_faces_or_cuts() {
        let mut cache = Outlines::default();
        let font = Font::builtin();
        for (face, cut, size, id) in [
            (Face::Ui, Cut::Plain, 10., 0),
            (Face::Serif, Cut::Plain, 10., 1),
            (Face::Ui, Cut::Bold, 10., 2),
            (Face::Ui, Cut::Plain, 20., 0),
        ] {
            let mut item =
                super::super::tests::label("X", face, cut, crate::ir::Anchor::West);
            if let Item::Text {
                size: ref mut s, ..
            } = item
            {
                *s = size;
            }
            let placement = item.text_placement(font).unwrap();
            let mut s = String::new();
            cache.write(&mut s, &item, font, "", &placement).unwrap();
            assert!(s.contains(&format!(r##"xlink:href="#glyph{id}""##)));
            let units = fonts::outline_font(face, font, cut).unwrap().units_per_em();
            assert!(s.contains(&format!("scale({})", size / f32::from(units))));
        }
        assert_eq!(cache.ids.len(), 3);
        assert_eq!(cache.defs.matches("<path ").count(), 3);
    }
}
