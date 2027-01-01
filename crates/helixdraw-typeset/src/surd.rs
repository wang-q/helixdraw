use helixdraw_ir::font::math::FontId;

/// Map surd `inner_height` from `layout_radical` (1.0 … 3.0) to the KaTeX font for U+221A.
pub fn surd_font_for_inner_height(h: f64) -> FontId {
    // Matches `select_surd_height` in engine.rs: 1.0, 1.2, 1.8, 2.4, 3.0+
    if h < 1.1 {
        FontId::MainRegular
    } else if h < 1.5 {
        FontId::Size1Regular
    } else if h < 2.1 {
        FontId::Size2Regular
    } else if h < 2.7 {
        FontId::Size3Regular
    } else {
        FontId::Size4Regular
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_five_radical_sizes_increase_and_use_real_surd_glyphs() {
        use FontId::*;
        let mut previous = 0.;
        for (size, id) in [
            (1., MainRegular),
            (1.1, Size1Regular),
            (1.5, Size2Regular),
            (2.1, Size3Regular),
            (2.7, Size4Regular),
        ] {
            assert_eq!(surd_font_for_inner_height(size), id);
            let [_, bottom, _, top] = id.glyph_bounds('√' as u32).unwrap();
            assert!(top - bottom > previous);
            previous = top - bottom;
        }
        assert_eq!(surd_font_for_inner_height(10.), Size4Regular);
    }
}
