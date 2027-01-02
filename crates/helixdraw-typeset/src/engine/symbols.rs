use super::*;

// ============================================================================
// Symbol layout
// ============================================================================

/// Advance width for glyphs missing from bundled KaTeX fonts (e.g. CJK characters).
///
/// The placeholder width must match what system font fallback draws at ~1em: using 0.5em
/// collapses.advance and Core Text / platform rasterizers still paint a full-width ideograph,
/// so neighbors overlap and the row looks "too large" / clipped.
fn missing_glyph_width_em(ch: char) -> f64 {
    match ch as u32 {
        // CJK punctuation, Hiragana and Katakana
        0x3001..=0x30FF | 0x31F0..=0x31FF => 1.0,
        // CJK Unified + extension / compatibility ideographs
        0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xF900..=0xFAFF
        | 0x20000..=0x2FA1F
        | 0x30000..=0x323AF => 1.0,
        // Hangul syllables
        0xAC00..=0xD7AF => 1.0,
        // Fullwidth ASCII, punctuation, currency
        0xFF01..=0xFF60 | 0xFFE0..=0xFFEE => 1.0,
        // Emoji / pictographs in supplementary planes (e.g. U+1F60A 😊) and related blocks:
        // system fallback draws ~one em, same rationale as CJK above (issue #49).
        0x1F000..=0x1FAFF => 1.0,
        // Dingbats (many BMP emoji / ornaments lack bundled TeX metrics)
        0x2700..=0x27BF => 1.0,
        // Miscellaneous Symbols (★ ☆ ☎ ☑ ☒ etc.)
        0x2600..=0x26FF => 1.0,
        // Miscellaneous Symbols and Arrows (⭐ ⬛ ⬜ etc.)
        0x2B00..=0x2BFF => 1.0,
        _ => 0.5,
    }
}

fn missing_glyph_height_em(ch: char, m: &crate::metrics::MathConstants) -> f64 {
    let ru = ch as u32;
    if (0x1F000..=0x1FAFF).contains(&ru) {
        // Supplementary-plane emoji: `missing_glyph_width_em` uses ~1em width for raster
        // parity (#49), but a 0.92·quad tall box inflates `\sqrt` `min_delim_height` past KaTeX’s
        // threshold so we pick Size1 surd (1em advance) instead of the small surd (0.833em),
        // visibly widening the gap before the radicand (golden 0955).
        (m.quad * 0.74).max(m.x_height)
    } else {
        (m.quad * 0.92).max(m.x_height)
    }
}

fn missing_glyph_metrics_fallback(ch: char, options: &LayoutOptions) -> (f64, f64, f64) {
    let m = get_global_metrics(options.style.size_index());
    let w = missing_glyph_width_em(ch);
    if w >= 0.99 {
        let h = missing_glyph_height_em(ch, m);
        (w, h, 0.0)
    } else {
        (w, m.x_height, 0.0)
    }
}

/// KaTeX `SymbolNode.toNode`: math symbols use `margin-right: italic` (advance = width + italic).
#[inline]
pub(super) fn math_glyph_advance_em(m: &crate::metrics::CharMetrics, mode: Mode) -> f64 {
    if mode == Mode::Math {
        m.width + m.italic
    } else {
        m.width
    }
}

pub(super) fn layout_symbol(
    glyph: Glyph,
    mode: Mode,
    options: &LayoutOptions,
) -> LayoutBox {
    let ch = glyph.ch;

    if let Some(fitted) = layout_symbol_from_render_spec(glyph, mode, options, None) {
        return fitted;
    }

    // Synthetic symbols not present in any KaTeX font; built from contours.
    match ch as u32 {
        0x2258 | 0xE258 => return make_corresponds_symbol(options),
        0x225E | 0xE25E => return make_measured_by_symbol(options),
        0x22B7 => return layout_imageof_origof(true, options), // \imageof  •—○
        0x22B6 => return layout_imageof_origof(false, options), // \origof   ○—•
        _ => {}
    }

    let char_code = ch as u32;

    if let Some((font_id, metric_cp)) =
        font_and_metric_for_mathematical_alphanumeric(char_code)
    {
        let m = get_char_metrics(font_id, metric_cp);
        let (width, height, depth) = match m {
            Some(m) => (math_glyph_advance_em(&m, mode), m.height, m.depth),
            None => missing_glyph_metrics_fallback(ch, options),
        };
        return LayoutBox {
            width,
            height,
            depth,
            content: BoxContent::Glyph { font_id, char_code },
            color: options.color,
        };
    }

    let mut font_id = select_font(glyph, mode);
    let mut metrics = get_char_metrics(font_id, char_code);

    if metrics.is_none()
        && mode == Mode::Math
        && font_id != FontId::MathItalic
        && let Some(m) = get_char_metrics(FontId::MathItalic, char_code)
    {
        font_id = FontId::MathItalic;
        metrics = Some(m);
    }

    // KaTeX `Main-Regular` has no metrics/cmap for some codepoints (e.g. U+2211) that only exist
    // in `Size1`/`Size2`. `\@char` yields `textord`, so we still rasterize via the normal lookup
    // chain (unicode fallback when Main has no glyph). Using `missing_glyph_metrics_fallback`
    // (0.5em wide) then clips the real fallback outline — borrow Size-font TeX metrics
    // for the box only, without switching `font_id`.
    let (width, height, depth) = if let Some(m) = metrics {
        // Text in a box needs room for ascenders and descenders beyond
        // the idealized math metrics. Keep the original advance.
        if mode == Mode::Text
            && let Some([_, bottom, _, top]) = font_id.glyph_bounds(char_code)
        {
            (m.width, m.height.max(top), m.depth.max(-bottom))
        } else {
            (math_glyph_advance_em(&m, mode), m.height, m.depth)
        }
    } else if missing_glyph_width_em(ch) >= 0.99 {
        font_id = FontId::CjkRegular;
        if let Some(drawing) = options.drawing {
            drawing.measure(ch).unwrap_or_else(|| {
                // A speculative layout can visit the same node more than once.
                drawing.missing.get_or_init(|| ch);
                (0., 0., 0.)
            })
        } else {
            missing_glyph_metrics_fallback(ch, options)
        }
    } else if mode == Mode::Math {
        let size_font = if options.style.is_display() {
            FontId::Size2Regular
        } else {
            FontId::Size1Regular
        };
        match get_char_metrics(size_font, char_code)
            .or_else(|| get_char_metrics(FontId::Size1Regular, char_code))
        {
            Some(m) => (math_glyph_advance_em(&m, mode), m.height, m.depth),
            None => missing_glyph_metrics_fallback(ch, options),
        }
    } else {
        missing_glyph_metrics_fallback(ch, options)
    };

    LayoutBox {
        width,
        height,
        depth,
        content: BoxContent::Glyph { font_id, char_code },
        color: options.color,
    }
}

/// Resolve a short relation or a fitted circle before ordinary font selection.
///
/// This keeps the input symbol's TeX atom class independent from presentation:
/// U+25CB WHITE CIRCLE remains an ordinary atom, while its bundled U+25EF glyph
/// is uniformly scaled and centered in U+25A1 WHITE SQUARE's metric box.
pub(super) fn layout_symbol_from_render_spec(
    glyph: Glyph,
    mode: Mode,
    options: &LayoutOptions,
    preferred_source_font: Option<FontId>,
) -> Option<LayoutBox> {
    match glyph.variant {
        Variant::ShortMid => return Some(make_shortmid_box(options)),
        Variant::WhiteCircle => {}
        Variant::Normal | Variant::Ams => return None,
    }
    let source_codepoint = glyph.ch as u32;
    let default_source_font = FontId::MainRegular;
    let target_font = FontId::AmsRegular;

    let (source_font, source) = preferred_source_font
        .and_then(|font_id| {
            get_char_metrics(font_id, source_codepoint).map(|metrics| (font_id, metrics))
        })
        .or_else(|| {
            get_char_metrics(default_source_font, source_codepoint)
                .map(|metrics| (default_source_font, metrics))
        })?;
    let target = get_char_metrics(target_font, '□' as u32)?;

    let source_width = math_glyph_advance_em(&source, mode);
    let source_total = source.height + source.depth;
    let target_width = math_glyph_advance_em(&target, mode);
    let target_total = target.height + target.depth;
    if source_width <= 0.0
        || source_total <= 0.0
        || target_width <= 0.0
        || target_total <= 0.0
    {
        return None;
    }

    // Preserve the replacement glyph's aspect ratio and contain it in the
    // target box. Any spare space is divided equally on the corresponding axis.
    let glyph_scale = (target_width / source_width).min(target_total / source_total);
    let scaled_width = source_width * glyph_scale;
    let side_padding = ((target_width - scaled_width) / 2.0).max(0.0);
    let source_center = (source.height - source.depth) * glyph_scale / 2.0;
    let target_center = (target.height - target.depth) / 2.0;
    let raise = target_center - source_center;

    let glyph = LayoutBox {
        width: source_width,
        height: source.height,
        depth: source.depth,
        content: BoxContent::Glyph {
            font_id: source_font,
            char_code: source_codepoint,
        },
        color: options.color,
    };
    let scaled = LayoutBox {
        width: scaled_width,
        height: source.height * glyph_scale,
        depth: source.depth * glyph_scale,
        content: BoxContent::Scaled {
            body: Box::new(glyph),
            child_scale: glyph_scale,
        },
        color: options.color,
    };
    let centered = LayoutBox {
        width: scaled_width,
        height: target.height,
        depth: target.depth,
        content: BoxContent::RaiseBox {
            body: Box::new(scaled),
            shift: raise,
        },
        color: options.color,
    };

    let mut result = make_hbox(vec![
        LayoutBox::new_kern(side_padding),
        centered,
        LayoutBox::new_kern(side_padding),
    ]);
    result.color = options.color;
    Some(result)
}

fn select_font(glyph: Glyph, mode: Mode) -> FontId {
    let resolved_char = glyph.ch;
    if glyph.variant == Variant::Ams {
        return FontId::AmsRegular;
    }

    match mode {
        Mode::Math => {
            if resolved_char.is_ascii_lowercase()
                || resolved_char.is_ascii_uppercase()
                || is_math_italic_greek(resolved_char)
            {
                FontId::MathItalic
            } else {
                FontId::MainRegular
            }
        }
        Mode::Text => FontId::MainRegular,
    }
}

/// Lowercase Greek letters and variant forms use Math-Italic in math mode.
/// Uppercase Greek (U+0391–U+03A9) stays upright in Main-Regular per TeX convention.
fn is_math_italic_greek(ch: char) -> bool {
    matches!(
        ch,
        '\u{03B1}'
            ..='\u{03C9}'
                | '\u{03D1}'
                | '\u{03D5}'
                | '\u{03D6}'
                | '\u{03F1}'
                | '\u{03F5}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn math_letters_and_variants_choose_their_own_fonts() {
        for ch in ['f', 'Z', 'α', 'ϑ', 'ϕ', 'ϖ', 'ϱ', 'ϵ'] {
            assert_eq!(select_font(Glyph::new(ch), Mode::Math), FontId::MathItalic);
            assert_eq!(select_font(Glyph::new(ch), Mode::Text), FontId::MainRegular);
        }
        for ch in ['7', 'Γ', '+'] {
            assert_eq!(select_font(Glyph::new(ch), Mode::Math), FontId::MainRegular);
        }
        let glyph = Glyph {
            ch: '∅',
            variant: Variant::Ams,
        };
        assert_eq!(select_font(glyph, Mode::Math), FontId::AmsRegular);
    }

    #[test]
    fn missing_wide_glyphs_and_narrow_symbols_get_distinct_fallback_metrics() {
        let opts = LayoutOptions::default();
        for ch in ['あ', 'ㇷ', '漢', '한', '！', '🧭', '✓', '☀', '⭐'] {
            let fallback = layout_symbol(Glyph::new(ch), Mode::Text, &opts);
            assert_eq!((fallback.width, fallback.depth), (1., 0.), "{ch}");
            assert!(fallback.height > opts.metrics().x_height);
            assert!(matches!(
                fallback.content,
                BoxContent::Glyph {
                    font_id: FontId::CjkRegular,
                    ..
                }
            ));
        }
        let narrow = layout_symbol(Glyph::new('א'), Mode::Text, &opts);
        assert_eq!(
            (narrow.width, narrow.height),
            (0.5, opts.metrics().x_height)
        );
    }

    #[test]
    fn the_white_circle_is_fitted_to_the_ams_square_without_distortion() {
        let opts = LayoutOptions::default();
        let circle = Glyph {
            ch: '◯',
            variant: Variant::WhiteCircle,
        };
        let result = layout_symbol(circle, Mode::Math, &opts);
        let square = get_char_metrics(FontId::AmsRegular, '□' as u32).unwrap();
        assert!((result.width - square.width).abs() < 1e-9);
        assert_eq!((result.height, result.depth), (square.height, square.depth));
        let BoxContent::HBox(parts) = result.content else {
            panic!()
        };
        assert_eq!(parts[0].width, parts[2].width);
        let BoxContent::RaiseBox { body, shift } = &parts[1].content else {
            panic!()
        };
        assert!(
            (body.height - body.depth + 2. * shift - square.height + square.depth).abs()
                < 1e-9
        );
        assert!(body.height + body.depth <= square.height + square.depth + 1e-9);
    }

    #[test]
    fn short_mid_is_a_filled_rule_centered_on_the_axis() {
        let opts = LayoutOptions::default();
        let b = layout_symbol(
            Glyph {
                ch: '∣',
                variant: Variant::ShortMid,
            },
            Mode::Math,
            &opts,
        );
        assert!((b.height + b.depth - 0.675).abs() < 1e-9);
        assert!((b.height - b.depth - 2. * opts.metrics().axis_height).abs() < 1e-9);
        assert!(matches!(b.content, BoxContent::Outline { fill: true, .. }));
    }
}
