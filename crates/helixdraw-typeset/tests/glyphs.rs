//! Preserve source characters and advances across font and fallback boundaries.
use helixdraw_ir::{MathDraw, MathStyle, ProjectedMathPart, Rgba};
use helixdraw_typeset::{
    node::{FontId, Glyph, Measurement, Mode, Node},
    prepare,
};

const INK: Rgba = Rgba::rgb(0.2, 0.3, 0.5);

fn letter(ch: char, mode: Mode) -> Node {
    Node::Ord {
        glyph: Glyph::new(ch),
        mode,
    }
}

#[test]
fn a_font_run_keeps_mathematical_unicode_and_the_gap_around_fallback_ink() {
    use FontId::*;
    let mut body: Vec<_> = "a𝐀𝑥汉".chars().map(|ch| letter(ch, Mode::Math)).collect();
    body.push(Node::Kern {
        dimension: Measurement::Em(0.25),
    });
    body.push(letter('z', Mode::Math));
    let run = Node::Font {
        font: Some(MainItalic),
        body: Box::new(Node::OrdGroup { body }),
    };
    let list = prepare(&[run], INK, MathStyle::Display).unwrap();
    let expected = [
        ('a', 'a', MainItalic),
        ('𝐀', 'A', MainBold),
        ('𝑥', 'x', MathItalic),
        ('汉', '汉', CjkRegular),
        ('z', 'z', MainItalic),
    ];
    let mut origins = Vec::new();
    let mut glyphs = list.projected(20.);
    for wanted in expected {
        let Some(ProjectedMathPart::Glyph {
            ch,
            slot,
            font,
            at,
            color,
            ..
        }) = glyphs.next()
        else {
            panic!()
        };
        assert_eq!((ch, slot, font), wanted);
        assert_eq!(color, INK);
        origins.push(at);
    }
    assert!(glyphs.next().is_none());
    assert!(
        origins
            .windows(2)
            .all(|w| w[0].x < w[1].x && w[0].y == w[1].y)
    );
    assert!((origins[4].x - origins[3].x - 25.).abs() < 1e-5);
}

#[test]
fn fallback_runs_keep_full_cells_for_wide_characters_in_both_modes() {
    let wide = "漢あㇷ한！🧭✓☀⭐";
    for mode in [Mode::Math, Mode::Text] {
        let mut nodes: Vec<_> = wide.chars().map(|ch| letter(ch, mode)).collect();
        // A private-use glyph takes the narrow fallback cell.
        nodes.push(letter('\u{f0000}', mode));
        let list = prepare(&nodes, INK, MathStyle::Display).unwrap();
        let n = wide.chars().count();
        assert_eq!(list.items.len(), n + 1);
        assert_eq!(list.width, n as f64 + 0.5);
        for (i, ch) in wide.chars().enumerate() {
            let MathDraw::Glyph {
                font, char_code, x, ..
            } = list.items[i]
            else {
                panic!()
            };
            assert_eq!(
                (font, char_code, x),
                (FontId::CjkRegular, ch as u32, i as f64)
            );
        }
    }
}

#[test]
fn an_unspecified_font_keeps_math_and_text_letters_distinct() {
    let group = Node::Font {
        font: None,
        body: Box::new(Node::OrdGroup {
            body: vec![
                letter('x', Mode::Text),
                Node::Space,
                letter('x', Mode::Math),
            ],
        }),
    };
    let list = prepare(&[group], INK, MathStyle::Inline).unwrap();
    let [
        MathDraw::Glyph {
            font: FontId::MainRegular,
            ..
        },
        MathDraw::Glyph {
            font: FontId::MathItalic,
            x,
            ..
        },
    ] = list.items[..]
    else {
        panic!("unexpected faces")
    };
    let text = prepare(&[letter('x', Mode::Text)], INK, MathStyle::Inline).unwrap();
    assert!((x - text.width - 0.25).abs() < 1e-6);
}

#[test]
fn selecting_a_font_does_not_turn_a_short_relation_into_a_full_height_bar() {
    use helixdraw_typeset::node::{AtomFamily, Variant};
    let bar = Node::Atom {
        mode: Mode::Math,
        family: AtomFamily::Rel,
        glyph: Glyph {
            ch: '∣',
            variant: Variant::ShortMid,
        },
    };
    let plain = prepare(std::slice::from_ref(&bar), INK, MathStyle::Display).unwrap();
    for font in [Some(FontId::MainRegular), Some(FontId::MainBold)] {
        let relation = Node::Font {
            font,
            body: Box::new(bar.clone()),
        };
        let result = prepare(&[relation], INK, MathStyle::Display).unwrap();
        assert!(
            matches!(result.items.as_slice(), [MathDraw::Path { fill: true, .. }]),
            "{font:?}"
        );
        assert_eq!(
            (result.width, result.height, result.depth),
            (plain.width, plain.height, plain.depth)
        );
    }
}

#[test]
fn a_fitted_circle_and_an_ams_square_reserve_the_same_cell() {
    use helixdraw_typeset::node::Variant;
    let mark = |ch, variant| Node::Ord {
        mode: Mode::Math,
        glyph: Glyph { ch, variant },
    };
    let square = prepare(&[mark('□', Variant::Ams)], INK, MathStyle::Inline).unwrap();
    let [
        MathDraw::Glyph {
            font: FontId::AmsRegular,
            ..
        },
    ] = square.items.as_slice()
    else {
        panic!()
    };
    for font in [None, Some(FontId::MainRegular), Some(FontId::MathItalic)] {
        let circle = Node::Font {
            font,
            body: Box::new(mark('◯', Variant::WhiteCircle)),
        };
        let result = prepare(&[circle], INK, MathStyle::Inline).unwrap();
        assert_eq!(result.baseline, square.baseline);
        assert!((result.width - square.width).abs() < 1e-9);
        let [
            MathDraw::Glyph {
                x,
                scale,
                char_code,
                font: FontId::MainRegular,
                ..
            },
        ] = result.items[..]
        else {
            panic!()
        };
        assert_eq!(char_code, '◯' as u32);
        let raw = prepare(&[letter('◯', Mode::Math)], INK, MathStyle::Inline).unwrap();
        assert!(scale > 0. && scale < 1.);
        assert!((2. * x + scale * raw.width - square.width).abs() < 1e-8);
    }
}

#[test]
fn styled_text_advances_follow_the_embedded_faces_without_italic_correction() {
    use FontId::*;
    for id in [
        AmsRegular,
        CaligraphicRegular,
        FrakturRegular,
        FrakturBold,
        MainRegular,
        MainItalic,
        MainBold,
        MainBoldItalic,
        MathItalic,
        MathBoldItalic,
        SansSerifBold,
        SansSerifItalic,
        SansSerifRegular,
        ScriptRegular,
        TypewriterRegular,
    ] {
        let face = id.face().unwrap();
        let em = f64::from(face.units_per_em());
        let advance = f64::from(
            face.glyph_hor_advance(face.glyph_index('V').unwrap())
                .unwrap(),
        );
        let pair = Node::Font {
            font: Some(id),
            body: Box::new(Node::OrdGroup {
                body: vec![letter('V', Mode::Text), letter('V', Mode::Text)],
            }),
        };
        let list = prepare(&[pair], INK, MathStyle::Inline).unwrap();
        // TeX widths are fractional ems, while TrueType advances are rounded to font units.
        assert!((list.width * em / 2. - advance).abs() <= 1., "{id:?}");
        let mut parts = list.projected(em as f32);
        for expected in [0., advance] {
            let Some(ProjectedMathPart::Glyph { font, slot, at, .. }) = parts.next()
            else {
                panic!("missing glyph in {id:?}");
            };
            assert_eq!((font, slot), (id, 'V'));
            assert!((f64::from(at.x) - expected).abs() <= 1., "{id:?}");
        }
        assert!(parts.next().is_none());
    }
}
