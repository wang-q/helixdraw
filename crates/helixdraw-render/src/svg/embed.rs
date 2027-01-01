//! Web fonts are stored in first-use order, including runs inside clips.
use super::base64::base64;
use crate::{Cut, Face, Font};
use helixdraw_ir::font as fonts;
use std::fmt::Write;

#[derive(Default)]
pub(super) struct Fonts {
    files: Vec<(Face, Cut)>,
    pub(super) subsets: Option<Vec<std::collections::BTreeMap<char, u16>>>,
}

impl Fonts {
    pub(super) fn register(
        &mut self,
        font: &Font,
        face: Face,
        cut: Cut,
        text: &str,
    ) -> Result<String, String> {
        let file = fonts::metrics_font(face, font, cut)
            .map_err(|e| format!("SVG writer: {e}"))?;

        let bytes = fonts::outline_bytes(face, font, cut);
        if !bytes.starts_with(&[0, 1, 0, 0]) && !bytes.starts_with(b"OTTO") {
            return Err(
                "SVG writer: embedding requires a standalone TTF or OTF file".into(),
            );
        }
        let id = if let Some(i) = self.files.iter().position(|&(f, c)| {
            (f, c) == (face, cut) || fonts::outline_bytes(f, font, c) == bytes
        }) {
            i
        } else {
            self.files.push((face, cut));
            self.files.len() - 1
        };
        if let Some(ref mut maps) = self.subsets {
            maps.resize_with(self.files.len(), Default::default);
        }
        for ch in text.chars() {
            let gid = super::glyph(&file, face, cut, ch)?;
            if let Some(ref mut maps) = self.subsets {
                maps[id].insert(ch, gid.0);
            }
        }
        Ok(format!("HxsFont{id}"))
    }

    pub(super) fn write(self, font: &Font, defs: &mut String) -> Result<(), String> {
        if self.files.is_empty() {
            return Ok(());
        }
        defs.push_str("<style>\n");
        for (id, (face, cut)) in self.files.into_iter().enumerate() {
            let bytes = fonts::outline_bytes(face, font, cut);
            let mime = if bytes.starts_with(b"OTTO") {
                "otf"
            } else {
                "ttf"
            };
            let (weight, italic) = match fonts::file(face, font, cut) {
                Some(f) if !fonts::is_builtin(f) => {
                    (fonts::weight(f), fonts::is_italic(f))
                }
                _ => (if cut.bold() { 700 } else { 400 }, cut.italic()),
            };
            let style = if italic { "italic" } else { "normal" };
            write!(
                defs,
                "@font-face{{font-family:HxsFont{id};font-weight:{weight};\
                 font-style:{style};src:url(data:font/{mime};base64,"
            )
            .unwrap();
            if let Some(ref maps) = self.subsets {
                base64(&super::subset::subset(bytes, &maps[id], weight)?, defs);
            } else {
                base64(bytes, defs);
            }
            defs.push_str(")}\n");
        }
        defs.push_str("</style>\n");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subset_maps_coalesce_repeated_cuts_and_keep_first_use_order() {
        let mut fonts = Fonts {
            subsets: Some(vec![]),
            ..Fonts::default()
        };
        let f = Font::builtin();
        for (cut, text, name) in [
            (Cut::Bold, "BA", "HxsFont0"),
            (Cut::Italic, "I", "HxsFont1"),
            (Cut::Bold, "AC", "HxsFont0"),
        ] {
            assert_eq!(fonts.register(f, Face::Serif, cut, text).unwrap(), name);
        }
        let maps = fonts.subsets.as_ref().unwrap();
        assert_eq!(maps.len(), 2);
        assert_eq!(maps[0].keys().collect::<String>(), "ABC");
        let mut css = String::new();
        fonts.write(f, &mut css).unwrap();
        assert_eq!(css.matches("@font-face").count(), 2);
        assert!(css.contains("font-family:HxsFont0;font-weight:700;font-style:normal"));
        assert!(css.contains("font-family:HxsFont1;font-weight:400;font-style:italic"));
    }

    #[test]
    fn attached_faces_with_identical_files_share_the_actual_weight() {
        let mut fonts = Fonts::default();
        let f = Font::from_bytes(fonts::bytes(Font::builtin_serif_bold())).unwrap();
        let f = f.clone().with_bold(f);
        assert_eq!(
            fonts.register(&f, Face::Ui, Cut::Plain, "A").unwrap(),
            fonts.register(&f, Face::Ui, Cut::Bold, "B").unwrap()
        );
        let mut css = String::new();
        fonts.write(&f, &mut css).unwrap();
        assert_eq!(css.matches("data:font/ttf;base64,").count(), 1);
        assert!(css.contains("font-weight:700"));
    }
}
