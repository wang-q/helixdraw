//! TeX character metrics and style-dependent layout constants.

mod constants;
mod data;

pub(crate) use constants::{MathConstants, get_global_metrics};
use data::MetricsEntry;
use helixdraw_ir::font::math::{FontId, glyph_slot};

/// Per-character font metrics, all values in em units.
#[derive(Debug, Clone, Copy)]
pub struct CharMetrics {
    pub depth: f64,
    pub height: f64,
    pub italic: f64,
    pub skew: f64,
    pub width: f64,
}

fn get_metrics_table(font_id: FontId) -> &'static [MetricsEntry] {
    match font_id {
        FontId::AmsRegular => data::AMS_REGULAR,
        FontId::CaligraphicRegular => data::CALIGRAPHIC_REGULAR,
        FontId::FrakturRegular => data::FRAKTUR_REGULAR,
        FontId::FrakturBold => data::FRAKTUR_BOLD,
        FontId::MainBold => data::MAIN_BOLD,
        FontId::MainBoldItalic => data::MAIN_BOLDITALIC,
        FontId::MainItalic => data::MAIN_ITALIC,
        FontId::MainRegular => data::MAIN_REGULAR,
        FontId::MathBoldItalic => data::MATH_BOLDITALIC,
        FontId::MathItalic => data::MATH_ITALIC,
        FontId::SansSerifBold => data::SANSSERIF_BOLD,
        FontId::SansSerifItalic => data::SANSSERIF_ITALIC,
        FontId::SansSerifRegular => data::SANSSERIF_REGULAR,
        FontId::ScriptRegular => data::SCRIPT_REGULAR,
        FontId::Size1Regular => data::SIZE1_REGULAR,
        FontId::Size2Regular => data::SIZE2_REGULAR,
        FontId::Size3Regular => data::SIZE3_REGULAR,
        FontId::Size4Regular => data::SIZE4_REGULAR,
        FontId::TypewriterRegular => data::TYPEWRITER_REGULAR,
        FontId::CjkRegular => &[],
    }
}

/// Look up character metrics for a given font and character code.
///
/// Uses binary search on the sorted metrics table for O(log n) lookup.
pub fn get_char_metrics(font_id: FontId, char_code: u32) -> Option<CharMetrics> {
    let slot = glyph_slot(font_id, char_code) as u32;
    let table = get_metrics_table(font_id);
    table
        .binary_search_by_key(&slot, |entry| entry.0)
        .ok()
        .map(|idx| {
            let (_, depth, height, italic, skew, width) = table[idx];
            CharMetrics {
                depth,
                height,
                italic,
                skew,
                width,
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_embedded_table_has_unique_sorted_slots_and_finite_measurements() {
        use FontId::*;
        for id in [
            AmsRegular,
            CaligraphicRegular,
            FrakturRegular,
            FrakturBold,
            MainBold,
            MainBoldItalic,
            MainItalic,
            MainRegular,
            MathBoldItalic,
            MathItalic,
            SansSerifBold,
            SansSerifItalic,
            SansSerifRegular,
            ScriptRegular,
            Size1Regular,
            Size2Regular,
            Size3Regular,
            Size4Regular,
            TypewriterRegular,
        ] {
            let table = get_metrics_table(id);
            assert!(!table.is_empty());
            assert!(table.windows(2).all(|pair| pair[0].0 < pair[1].0), "{id}");
            for &(code, depth, height, italic, skew, width) in table {
                let m = get_char_metrics(id, code).unwrap();
                let values = [m.depth, m.height, m.italic, m.skew, m.width];
                assert!(values.into_iter().all(f64::is_finite), "{id} U+{code:X}");
                assert_eq!(
                    values,
                    [depth, height, italic, skew, width],
                    "{id} U+{code:X}"
                );
            }
        }
        assert!(get_char_metrics(CjkRegular, '中' as u32).is_none());
    }

    #[test]
    fn italic_x_resolves_to_the_same_metrics_in_both_alphabets() {
        let metrics =
            |ch: char| get_char_metrics(FontId::MathItalic, ch as u32).unwrap();
        let (a, b) = (metrics('x'), metrics('𝑥'));
        assert_eq!((a.width, a.italic, a.skew), (b.width, b.italic, b.skew));
        assert!((a.width - 0.57153).abs() < 1e-6);
    }
}
