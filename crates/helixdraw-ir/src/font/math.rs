//! Embedded math faces, glyph mappings and access to parsed TTF data.

use std::{cell::OnceCell, sync::OnceLock};

type Face = ttf_parser::Face<'static>;

struct Embedded {
    data: &'static [u8],
    face: OnceLock<Option<Face>>,
}

// The face name used by the IR is also the suffix of the bundled TTF file.
macro_rules! embedded_fonts {
    ($($id:ident => $name:literal),+ $(,)?) => {
        /// Font families used by math layout.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum FontId {
            $(
                #[doc = concat!("Bundled math face `KaTeX_", $name, ".ttf`.")]
                $id,
            )+
            /// Wide glyphs supplied by the drawing's regular text font.
            CjkRegular,
        }

        #[test]
        fn every_registered_face_has_a_readable_file() {
            for id in [$(FontId::$id,)+] {
                let name = id.as_str();
                assert_eq!(ttf_file(name).unwrap(), format!("KaTeX_{name}.ttf"));
                assert_eq!(font_data(name).unwrap(), font_bytes(name).unwrap());
                assert!(std::ptr::eq(font_face(name).unwrap(), id.face().unwrap()));
            }
        }

        impl FontId {
            /// Face name recorded in formula geometry, such as `Math-Italic`.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$id => $name,)+
                    Self::CjkRegular => "CJK-Regular",
                }
            }

            fn parse(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$id),)+
                    _ => None,
                }
            }

            fn embedded(self) -> Option<&'static Embedded> {
                match self {
                    $(Self::$id => {
                        static FONT: Embedded = Embedded {
                            data: include_bytes!(concat!("../../assets/fonts/math/KaTeX_", $name, ".ttf")),
                            face: OnceLock::new(),
                        };
                        Some(&FONT)
                    },)+
                    Self::CjkRegular => None,
                }
            }
        }
    };
}

embedded_fonts! {
    AmsRegular => "AMS-Regular",
    CaligraphicRegular => "Caligraphic-Regular",
    FrakturRegular => "Fraktur-Regular",
    // Bold Fraktur advances come from the bold hmtx table.
    FrakturBold => "Fraktur-Bold",
    MainBold => "Main-Bold",
    MainBoldItalic => "Main-BoldItalic",
    MainItalic => "Main-Italic",
    MainRegular => "Main-Regular",
    MathBoldItalic => "Math-BoldItalic",
    MathItalic => "Math-Italic",
    SansSerifBold => "SansSerif-Bold",
    SansSerifItalic => "SansSerif-Italic",
    SansSerifRegular => "SansSerif-Regular",
    ScriptRegular => "Script-Regular",
    Size1Regular => "Size1-Regular",
    Size2Regular => "Size2-Regular",
    Size3Regular => "Size3-Regular",
    Size4Regular => "Size4-Regular",
    TypewriterRegular => "Typewriter-Regular",
}

impl std::fmt::Display for FontId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Return the bundled file name for an embedded face.
pub fn ttf_file(face: &str) -> Option<String> {
    FontId::parse(face).map(|_| format!("KaTeX_{face}.ttf"))
}

/// Borrow the font bytes for a layout face without copying the file.
pub fn font_data(face: &str) -> Option<&'static [u8]> {
    Some(FontId::parse(face)?.embedded()?.data)
}

/// Borrow a parsed embedded face. The drawing font has no embedded file.
pub fn font_face(face: &str) -> Option<&'static Face> {
    FontId::parse(face)?.face()
}

/// Formula faces for one pass over a drawing. The default has only bundled faces.
#[derive(Default)]
pub struct Faces<'a> {
    drawing: Option<&'a super::Font>,
    regular: OnceCell<Option<Box<ttf_parser::Face<'a>>>>,
}

impl<'a> Faces<'a> {
    /// Use the drawing's regular font for `CJK-Regular`, parsing it on first use.
    pub fn new(font: &'a super::Font) -> Self {
        Self {
            drawing: Some(font),
            ..Self::default()
        }
    }

    /// Resolve a formula face. A drawing font must contain the requested slot.
    pub fn face(&self, font: FontId, slot: char) -> Option<&ttf_parser::Face<'a>> {
        if font != FontId::CjkRegular {
            return font.face();
        }
        let drawing = self.drawing?;
        let face = self
            .regular
            .get_or_init(|| super::face(drawing).map(Box::new))
            .as_deref()?;
        face.glyph_index(slot).filter(|glyph| glyph.0 != 0)?;
        Some(face)
    }

    /// Ink edges `[left, bottom, right, top]` in em from the glyph's baseline origin.
    pub fn glyph_bounds(&self, font: FontId, code: u32) -> Option<[f64; 4]> {
        let slot = glyph_slot(font, code);
        let face = self.face(font, slot)?;
        let id = face.glyph_index(slot)?;
        let r = face.glyph_bounding_box(id)?;
        let em = f64::from(face.units_per_em());
        Some([r.x_min, r.y_min, r.x_max, r.y_max].map(|v| f64::from(v) / em))
    }
}

impl FontId {
    /// Ink edges `[left, bottom, right, top]` in em for a bundled glyph.
    pub fn glyph_bounds(self, code: u32) -> Option<[f64; 4]> {
        Faces::default().glyph_bounds(self, code)
    }

    /// Borrow the cached face. Returns `None` for the CJK fallback or an
    /// unreadable font.
    pub fn face(self) -> Option<&'static Face> {
        let file = self.embedded()?;
        file.face
            .get_or_init(|| Face::parse(file.data, 0).ok())
            .as_ref()
    }
}

/// Copy the font for a consumer that needs owned bytes.
pub fn font_bytes(face: &str) -> Option<Vec<u8>> {
    font_data(face).map(<[u8]>::to_vec)
}

/// A face's own vertical metrics, in em: `(ascent, descent)`.
///
/// Read from the file's `head` and `hhea` tables, because those are the numbers
/// a text pipeline uses to put a baseline into a line box. They differ from face
/// to face: `Main-Regular` is 0.903 / 0.272, `Math-Italic` 0.717 / 0.218. One
/// number for all of them — which is what a renderer does by default — leaves
/// the italic variable of `\varphi + 1` a third of a glyph below the digit
/// beside it.
///
/// Plain `ttf` only: these files have no `ttcf` collection header.
pub fn vertical(face: &str) -> Option<(f32, f32)> {
    let face = font_face(face)?;
    let upm = f32::from(face.units_per_em());
    let hhea = face.tables().hhea;
    Some((
        f32::from(hhea.ascender) / upm,
        -f32::from(hhea.descender) / upm,
    ))
}

pub use super::math_alpha::{
    font_and_metric_for_mathematical_alphanumeric, glyph_slot,
    glyph_slot as katex_ttf_glyph_char,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formula_faces_are_local_to_the_drawing_and_reuse_the_parsed_file() {
        let font =
            super::super::Font::from_bytes(font_data("AMS-Regular").unwrap()).unwrap();
        let faces = Faces::new(&font);
        let wide = FontId::CjkRegular;
        assert!(Faces::default().face(wide, '✓').is_none());
        assert!(
            Faces::new(super::super::Font::builtin())
                .face(wide, '✓')
                .is_none()
        );
        assert!(faces.regular.get().is_none());
        assert_eq!(
            faces.glyph_bounds(FontId::MathItalic, '𝑥' as u32),
            FontId::MathItalic.glyph_bounds('x' as u32)
        );
        assert!(faces.regular.get().is_none());
        assert_eq!(
            faces.glyph_bounds(wide, '✓' as u32),
            FontId::AmsRegular.glyph_bounds('✓' as u32)
        );
        assert!(std::ptr::eq(
            faces.face(wide, '✓').unwrap(),
            faces.face(wide, '★').unwrap()
        ));
        assert!(faces.face(wide, '汉').is_none());
    }

    #[test]
    fn ink_extents_use_the_mapped_slot_and_exclude_blank_glyphs() {
        let f = FontId::MathItalic;
        assert_eq!(f.to_string(), "Math-Italic");
        let bounds = f.glyph_bounds('𝑥' as u32).unwrap();
        assert_eq!(Some(bounds), f.glyph_bounds('x' as u32));
        assert!(bounds[2] > bounds[0] && bounds[3] > bounds[1]);
        assert!(FontId::MainRegular.glyph_bounds(' ' as u32).is_none());
        assert!(FontId::CjkRegular.glyph_bounds('字' as u32).is_none());
    }
}
