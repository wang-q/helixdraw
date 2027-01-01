//! Text and formula resources are both available without a layout engine.
use helixdraw_ir::{
    font::{self, math},
    math_font,
};

#[test]
fn formula_font_paths_share_the_mapped_face() {
    let code = u32::from('𝐀');
    let (id, metric) =
        math_font::font_and_metric_for_mathematical_alphanumeric(code).unwrap();
    assert_eq!(id, font::math::FontId::MainBold);
    assert_eq!(metric, u32::from('A'));
    let face = math_font::font_face(id.as_str()).unwrap();
    assert!(std::ptr::eq(face, id.face().unwrap()));
    assert!(
        face.glyph_index(font::math::katex_ttf_glyph_char(id, code))
            .is_some()
    );
    assert!(font::Font::builtin().measured('A'));
}

#[test]
fn fallback_and_unknown_names_have_no_embedded_resources() {
    assert!(math::FontId::CjkRegular.face().is_none());
    for name in [math::FontId::CjkRegular.as_str(), "unknown"] {
        assert!(math::ttf_file(name).is_none());
        assert!(math::font_data(name).is_none());
        assert!(math::font_face(name).is_none());
        assert!(math::vertical(name).is_none());
    }
}

#[test]
fn each_face_states_its_own_baseline() {
    // `hhea`, in em. Two faces, two different numbers — which is the whole
    // reason one `BASELINE_EM` for the family was wrong: an italic variable and
    // a roman digit do not sit on the same line when they share it.
    let (ascent, descent) = math::vertical("Main-Regular").expect("Main-Regular");
    assert!((ascent - 0.903).abs() < 1e-4, "{ascent}");
    assert!((descent - 0.272).abs() < 1e-4, "{descent}");
    let (ascent, descent) = math::vertical("Math-Italic").expect("Math-Italic");
    assert!((ascent - 0.717).abs() < 1e-4, "{ascent}");
    assert!((descent - 0.218).abs() < 1e-4, "{descent}");
}

#[test]
fn double_struck_capitals_outside_the_alphanumeric_block_use_ams_slots() {
    let ams = math::FontId::AmsRegular;
    for (source, slot) in "ℂℍℕℙℚℝℤ".chars().zip("CHNPQRZ".chars()) {
        let code = u32::from(source);
        assert_eq!(
            math::font_and_metric_for_mathematical_alphanumeric(code),
            Some((ams, u32::from(slot)))
        );
        assert_eq!(math::katex_ttf_glyph_char(ams, code), slot);
        assert!(ams.face().unwrap().glyph_index(slot).is_some());
        assert_eq!(
            math::katex_ttf_glyph_char(math::FontId::MainRegular, code),
            source
        );
    }
}

#[test]
fn attached_faces_supply_their_own_advances() -> Result<(), String> {
    use font::{Cut, Face, Font};
    let plain = Font::from_bytes(font::bytes(Font::builtin()))?;
    let bold = Font::builtin_serif_bold();
    let italic = Font::builtin_serif_italic();
    let family = plain
        .clone()
        .with_bold(bold.clone())
        .with_italic(italic.clone());
    for (cut, expected) in [
        (Cut::Plain, &plain),
        (Cut::Bold, bold),
        (Cut::Italic, italic),
    ] {
        assert_eq!(
            Face::Ui.width(&family, cut, "Figure", 16.),
            expected.width("Figure", 16.)
        );
        assert_eq!(
            font::outline_bytes(Face::Ui, &family, cut),
            font::bytes(expected)
        );
    }
    Ok(())
}

#[test]
fn named_cuts_measure_the_advance_in_the_selected_font_file() -> Result<(), String> {
    use font::{Cut, Face, Font};
    let ui = Font::builtin();
    for (word, family) in [
        ("sans", Face::Ui),
        ("serif", Face::Serif),
        ("mono", Face::Mono),
    ] {
        assert_eq!(Face::from_word(word), Some(family));
        assert_eq!(family.word(), word);
        for (cut_name, bold, italic) in [
            ("plain", false, false),
            ("bold", true, false),
            ("italic", false, true),
            ("bold-italic", true, true),
        ] {
            let cut = Cut::from_word(cut_name).unwrap();
            assert_eq!(cut, Cut::new(bold, italic));
            let face = font::metrics_font(family, ui, cut)?;
            let outline = font::outline_font(family, ui, cut)?;
            let mut em = 0.;
            for ch in "Wi2.".chars() {
                let id = face.glyph_index(ch).unwrap();
                assert_eq!(outline.glyph_index(ch), Some(id));
                let width = font::glyph_width(&face, id, ch);
                assert_eq!(
                    width,
                    f32::from(face.glyph_hor_advance(id).unwrap())
                        / f32::from(face.units_per_em())
                );
                if family == Face::Mono {
                    // The outline's advance is rounded to a whole font unit.
                    assert!((width - 0.6).abs() * f32::from(face.units_per_em()) <= 0.5);
                    assert_eq!(family.advance(ui, ch), 0.6);
                    em += 0.6;
                } else {
                    if cut == Cut::Plain {
                        assert_eq!(family.advance(ui, ch), width);
                    }
                    em += width;
                }
            }
            assert!(
                (family.width(ui, cut, "Wi2.", 18.) - em * 18.).abs() < 1e-5,
                "{word} {cut_name}"
            );
        }
        assert!(family.ascent(ui) > family.x_height(ui) && family.x_height(ui) > 0.);
        assert_eq!(
            family.half(ui),
            (family.ascent(ui) - family.descent(ui)) * 0.5
        );
    }
    assert!(Cut::from_word("semibold").is_none());
    assert!(Face::from_word("unknown").is_none());
    Ok(())
}

#[test]
fn default_measurements_survive_reloading_a_family_from_bytes() -> Result<(), String> {
    use font::Font;
    let original = Font::builtin_arc();
    assert!(font::same_faces(&original, Font::builtin()));
    assert!(font::is_builtin(&original));
    let restore = |file: &Font| Font::from_bytes(font::bytes(file));
    let plain = restore(&original)?;
    assert!(!font::is_builtin(&plain));
    assert!(!font::same_faces(&original, &plain));
    assert_eq!(font::family(&plain), font::family(&original));
    assert_eq!(font::weight(&plain), font::weight(&original));
    assert_eq!(plain.ascent(), font::ascent());
    assert_eq!(plain.descent(), font::descent());
    assert_eq!(plain.x_height(), font::x_height());
    assert_eq!(plain.half(), (font::ascent() - font::descent()) / 2.);
    let sample = "A9\u{10ffff}";
    for ch in sample.chars() {
        assert_eq!(plain.advance(ch), font::advance(ch));
        assert_eq!(plain.measured(ch), font::measured(ch));
    }
    assert_eq!(plain.width(sample, 16.), font::text_width(sample, 16.));
    let from_files = || -> Result<Font, String> {
        let italic = restore(Font::builtin_italic())?;
        assert!(font::is_italic(&italic));
        Ok(restore(&original)?
            .with_bold(restore(Font::builtin_bold())?)
            .with_italic(italic))
    };
    let family = from_files()?;
    assert!(font::same_faces(&family, &from_files()?));
    assert!(!font::same_faces(&family, &plain));
    assert!(!font::same_faces(
        &family,
        &family.clone().with_italic(plain)
    ));
    assert!(Font::from_bytes(&font::bytes(&original)[..8]).is_err());
    Ok(())
}

#[test]
fn math_letters_and_digits_resolve_to_ink_in_the_expected_face() {
    use math::FontId::*;
    for (source, face, slots) in [
        ("𝔸𝕐𝕜", AmsRegular, "AYk"),
        ("𝒜𝒵", ScriptRegular, "AZ"),
        ("𝔄𝔷", FrakturRegular, "Az"),
        ("𝕬𝖟", FrakturBold, "Az"),
        ("𝙰𝚣", TypewriterRegular, "Az"),
        ("𝟎𝟏𝟐𝟑𝟒𝟓𝟔𝟕𝟖𝟗", MainBold, "0123456789"),
        ("𝟢𝟫", SansSerifRegular, "09"),
        ("𝟬𝟵", SansSerifBold, "09"),
        ("𝟶𝟿", TypewriterRegular, "09"),
    ] {
        assert_eq!(source.chars().count(), slots.len());
        for (ch, slot) in source.chars().zip(slots.chars()) {
            let code = ch as u32;
            assert_eq!(
                math::font_and_metric_for_mathematical_alphanumeric(code),
                Some((face, slot as u32)),
                "{ch}"
            );
            let ink = face
                .glyph_bounds(code)
                .unwrap_or_else(|| panic!("missing {ch}"));
            assert_eq!(Some(ink), face.glyph_bounds(slot as u32));
            assert!(ink[0] < ink[2] && ink[1] < ink[3]);
            assert_eq!(math::glyph_slot(MainRegular, code), ch);
        }
    }
    assert_eq!(math::glyph_slot(MainBold, '𝟙' as u32), '𝟙');
}

#[test]
fn builtin_advances_distinguish_measured_ascii_and_full_width_fallbacks() {
    for (ch, width) in [('A', 5.74), (' ', 2.2), ('法', 10.), ('龘', 10.)] {
        assert_eq!(font::measured(ch), ch.is_ascii(), "{ch:?}");
        assert!(
            (font::text_width(&ch.to_string(), 10.) - width).abs() < 1e-3,
            "{ch:?}"
        );
    }
    assert_eq!(font::text_width("龘", 12.), 12.);
}

#[test]
fn a_run_scales_with_its_size_and_adds_up() {
    let small = font::text_width("Homo sapiens", 10.);
    assert!((font::text_width("Homo sapiens", 20.) - small * 2.).abs() < 1e-3);
    let halves = font::text_width("Homo", 10.) + font::text_width(" sapiens", 10.);
    assert!((small - halves).abs() < 1e-3, "{small} vs {halves}");
}

#[test]
fn bold_italic_prefers_the_attached_italic_then_the_attached_bold() -> Result<(), String>
{
    use font::{Cut, Face, Font};

    // Distinct advances reveal which file supplies each cut, regardless of its name.
    let reload = |face: &Font| Font::from_bytes(font::bytes(face));
    let plain = reload(Font::builtin())?;
    let bold = reload(Font::builtin_italic())?;
    let italic = reload(Font::builtin_serif_italic())?;
    let width = |family: &Font, cut| Face::Ui.width(family, cut, "abc", 10.);
    let bold_only = plain.clone().with_bold(bold.clone());
    assert_ne!(width(&plain, Cut::Bold), width(&bold_only, Cut::Bold));
    assert_ne!(bold.width("abc", 10.), italic.width("abc", 10.));
    for cut in [Cut::Bold, Cut::BoldItalic] {
        assert_eq!(width(&bold_only, cut), bold.width("abc", 10.));
    }
    let both = bold_only.with_italic(italic.clone());
    for cut in [Cut::Italic, Cut::BoldItalic] {
        assert_eq!(width(&both, cut), italic.width("abc", 10.));
        assert_eq!(
            font::outline_bytes(Face::Ui, &both, cut),
            font::bytes(&italic)
        );
    }
    Ok(())
}
