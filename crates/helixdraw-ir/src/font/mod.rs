//! Text faces and [formula font resources](math) shared by layout and drawing.
//!
//! # Text measurements
//! A face's own numbers: how wide each character is, and how far the ascent and
//! descent reach.
//!
//! The numbers come from the font bytes the caller hands in — `head` for the
//! units per em, `hhea` for the vertical metrics, `cmap`/`hmtx` for advances —
//! so a figure and the renderer that draws it are measured from the same file.
//! Before this the crate carried a generated table for one face, which only
//! answered for that face and only for the characters someone had remembered
//! to list.
//!
//! Nothing is summarised up front: a lookup parses the face and asks it. Parsing
//! is a zero-copy walk over the tables and the questions are binary searches, so
//! a compile that measures a few thousand characters is still cheaper than a
//! shaper. Widths are the sum of advances, without kerning. The native PDF
//! writer uses those advances too; SVG text is shaped by the viewer, so its
//! natural width can differ. Multi-run labels carry `textLength` to preserve
//! the widths used to position subsequent runs.
//!
//! A character the face has no glyph for is not an error. ASCII falls back to
//! `ASCII_ADVANCE`, everything else to one em — the rule that holds for the
//! ideographs and full-width punctuation a CJK face is set with. [`Font::measured`]
//! says which of the two happened.

pub mod math;
mod math_alpha;
mod text;

pub use text::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_math_font_used_as_a_text_face_reports_the_same_advances() {
        let name = math::FontId::MainRegular.as_str();
        let font = Font::from_bytes(math::font_data(name).unwrap()).unwrap();
        let ttf = math::font_face(name).unwrap();
        for ch in ['x', 'g', '+', '2'] {
            let id = ttf.glyph_index(ch).unwrap();
            assert_eq!(font.advance(ch), glyph_width(ttf, id, ch));
        }
        let (up, down) = math::vertical(name).unwrap();
        assert_eq!((font.ascent(), font.descent()), (up, down));
        assert_eq!(font.half(), (up - down) / 2.);
    }

    #[test]
    fn face_measurements_match_the_selected_files_and_fixed_pitch_metrics() {
        let ui = Font::builtin();
        for (face, file) in [(Face::Ui, ui), (Face::Serif, Font::builtin_serif())] {
            assert_eq!(face.x_height(ui), file.x_height());
            assert_eq!(face.advance(ui, 'W'), file.advance('W'));
            assert_eq!(face.half(ui), file.half());
        }
        assert_eq!(Face::Mono.advance(ui, 'i'), Face::Mono.advance(ui, 'W'));
        assert_eq!(Face::Mono.x_height(ui), 0.5 * Face::Mono.ascent(ui));
    }
}
