//! Compositing and pen state for formula instructions in a drawing.
use helixdraw_render::{
    ir::{
        Anchor, Bounds, Cap, Dash, Drawing, Item, Join, MathDraw, MathLayout, MathPath,
        MathStyle, P, Paint, Rgba, Style,
        font::{Font, math::FontId},
    },
    pdf, svg,
};

const BLACK: Rgba = Rgba::rgb(0., 0., 0.);

fn page(items: &[Item]) -> Drawing<'_> {
    Drawing {
        items,
        bounds: Bounds {
            min: P::new(0., 0.),
            max: P::new(100., 100.),
        },
        font: Font::builtin(),
    }
}

fn formula(items: Vec<MathDraw>, rotate: f32) -> Item {
    let parts = MathLayout {
        width: 1.,
        height: 1.,
        depth: 0.,
        baseline: 1.,
        axis: 0.25,
        items,
    };
    Item::Math {
        pos: P::new(0., 0.),
        anchor: Anchor::West,
        rotate,
        size: 100.,
        metrics: parts.metrics(100.),
        parts,
        color: BLACK,
        style: MathStyle::Inline,
        latex: String::new(),
    }
}

#[test]
fn a_single_fill_preserves_an_oppositely_wound_hole() {
    use MathPath::{Close, LineTo, MoveTo};
    let items = [formula(
        vec![MathDraw::Path {
            x: 0.,
            y: 0.,
            fill: true,
            color: BLACK,
            commands: vec![
                MoveTo { x: 0., y: 0. },
                LineTo { x: 1., y: 0. },
                LineTo { x: 1., y: 1. },
                LineTo { x: 0., y: 1. },
                Close,
                MoveTo { x: 0.25, y: 0.25 },
                LineTo { x: 0.25, y: 0.75 },
                LineTo { x: 0.75, y: 0.75 },
                LineTo { x: 0.75, y: 0.25 },
                Close,
            ],
        }],
        0.,
    )];
    let xml = svg::to_svg(page(&items));
    assert_eq!(xml.matches("<path ").count(), 1, "{xml}");
    assert!(xml.contains("Z M25 25") && xml.contains("fill-rule=\"nonzero\""));
    let bytes = pdf::to_pdf(page(&items)).unwrap();
    let pdf = String::from_utf8_lossy(&bytes);
    assert_eq!(pdf.matches("\nh\n").count(), 2);
    assert_eq!(pdf.matches("\nf\n").count(), 1);
    #[cfg(feature = "png")]
    {
        let pix = pixels(&items);
        assert_eq!(pix.pixel(50, 50).unwrap().alpha(), 0);
        assert_eq!(pix.pixel(15, 50).unwrap().alpha(), 255);
    }
}

#[test]
fn rotating_translucent_math_moves_only_the_formula_and_restores_pdf_alpha() {
    let ink = Rgba::with_alpha(0., 0., 1., 0.5);
    let items = [
        formula(
            vec![MathDraw::Rect {
                x: 0.1,
                y: 0.1,
                width: 0.2,
                height: 0.2,
                color: ink,
            }],
            90.,
        ),
        Item::Rect {
            min: P::new(60., 10.),
            max: P::new(90., 40.),
            radius: 0.,
            style: Style {
                fill: Some(Paint::Solid(ink)),
                ..Style::default()
            },
        },
    ];
    let xml = svg::to_svg(page(&items));
    let (_, group) = xml
        .split_once(r#"<g transform="rotate(-90 50 -50) translate(0 -100)">"#)
        .unwrap();
    let (formula, next) = group.split_once("</g>").unwrap();
    assert!(formula.contains(r#"<rect x="10" y="10" width="20" height="20""#));
    assert!(next.contains(r#"<rect x="60" y="-40""#));
    #[cfg(feature = "png")]
    {
        let pix = pixels(&items);
        for (x, y) in [(20, 80), (75, 75)] {
            assert!(pix.pixel(x, y).unwrap().blue().abs_diff(128) <= 1);
        }
        assert_eq!(pix.pixel(20, 20).unwrap().alpha(), 0);
    }
    let bytes = pdf::to_pdf(page(&items)).unwrap();
    let pdf = String::from_utf8_lossy(&bytes);
    let (before, after) = pdf.split_once("\nQ\n").unwrap();
    assert!(before.contains(" gs\n") && after.contains(" gs\n"), "{pdf}");
}

fn after_dashes() -> [Item; 2] {
    [
        Item::Line {
            pts: vec![P::new(0., 10.), P::new(100., 10.)],
            closed: false,
            style: Style {
                stroke: Some(BLACK),
                dash: Dash::of(&[5., 5.]),
                cap: Cap::Rect,
                join: Join::Bevel,
                ..Style::default()
            },
        },
        formula(
            vec![
                MathDraw::Line {
                    x: 0.25,
                    y: 0.2,
                    width: 0.5,
                    thickness: 0.02,
                    dashed: true,
                    color: BLACK,
                },
                MathDraw::Path {
                    x: 0.25,
                    y: 0.5,
                    commands: vec![
                        MathPath::MoveTo { x: 0., y: 0. },
                        MathPath::LineTo { x: 0.5, y: 0. },
                    ],
                    fill: false,
                    color: BLACK,
                },
            ],
            0.,
        ),
    ]
}

#[test]
fn a_zero_fragment_baseline_keeps_the_placed_ink_and_measured_ascent() {
    let items = after_dashes();
    let xml = svg::to_svg(page(&items));
    let bytes = pdf::to_pdf(page(&items)).unwrap();
    // Moving only the stored baseline cannot move already placed ink.
    let mut expanded = items;
    let Item::Math { parts, .. } = &mut expanded[1] else {
        unreachable!()
    };
    parts.baseline = 0.;
    let fragment = svg::formula_fragment(parts, 16.);
    assert_eq!(fragment.ascent, 0.);
    assert!(fragment.view_box[3] > 0.);
    assert!(parts.typeset(16.).metrics.ascent > 0.);
    assert_eq!(svg::to_svg(page(&expanded)), xml);
    assert_eq!(pdf::to_pdf(page(&expanded)).unwrap(), bytes);
}

#[test]
fn rule_dashes_and_round_outlines_ignore_the_previous_pen() {
    let items = after_dashes();
    let xml = svg::to_svg(page(&items));
    assert!(xml.contains("stroke-dasharray=\"6 6\""));
    assert!(xml.contains("stroke-linecap=\"round\" stroke-linejoin=\"round\""));
    let bytes = pdf::to_pdf(page(&items)).unwrap();
    let pdf = String::from_utf8_lossy(&bytes);
    let (_, math) = pdf.split_once("[5 5] 0 d").unwrap();
    let (rule, outline) = math.split_once("[6 6] 0 d").unwrap();
    assert!(rule.contains("0 J"), "{math}");
    for op in ["[] 0 d", "1 J", "1 j", "4 w"] {
        assert!(outline.contains(op), "missing {op} in {outline}");
    }
}

#[cfg(feature = "png")]
fn pixels(items: &[Item]) -> tiny_skia::Pixmap {
    let png = helixdraw_render::png::to_png(page(items), 1).unwrap();
    tiny_skia::Pixmap::decode_png(&png).unwrap()
}

#[cfg(feature = "png")]
#[test]
fn the_rasterized_pen_rounds_only_the_outline() {
    let pix = pixels(&after_dashes());
    assert_eq!(pix.pixel(24, 20).unwrap().alpha(), 0);
    assert_eq!(pix.pixel(25, 20).unwrap().alpha(), 255);
    assert_eq!(pix.pixel(28, 20).unwrap().alpha(), 255);
    assert_eq!(pix.pixel(34, 20).unwrap().alpha(), 0);
    assert!(pix.pixel(24, 50).unwrap().alpha() > 200);
    assert_eq!(pix.pixel(22, 50).unwrap().alpha(), 0);
}

#[test]
fn a_nested_bezier_control_must_still_fit_after_conversion_to_pixels() {
    // The em coordinate fits in f32. Scaling it by the formula size overflows.
    let curve = MathDraw::Path {
        x: 0.,
        y: 0.,
        fill: false,
        color: BLACK,
        commands: vec![
            MathPath::MoveTo { x: 0., y: 0. },
            MathPath::CubicTo {
                x1: 0.3,
                y1: 0.,
                x2: 0.6,
                y2: f64::from(f32::MAX) / 2.,
                x: 1.,
                y: 1.,
            },
        ],
    };
    let items = [Item::Opacity {
        items: vec![formula(vec![curve], 0.)],
        opacity: 0.7,
        excluded: vec![],
    }];
    let page = page(&items);
    assert!(!items[0].geometry_is_finite());
    let err = svg::to_svg_with_options(page, Default::default()).unwrap_err();
    assert!(err.contains("finite"));
    assert_eq!(
        svg::to_html_with_options(page, "Curve", Default::default()).unwrap_err(),
        err
    );
    assert!(pdf::to_pdf(page).unwrap_err().contains("finite"));
    #[cfg(feature = "png")]
    assert!(
        helixdraw_render::png::to_png(page, 1)
            .unwrap_err()
            .contains("finite")
    );
}

#[test]
fn standalone_fragments_scale_rules_overhangs_and_contours_with_their_viewport() {
    use helixdraw_render::ir::math_font::FontId;
    let line = |y, dashed| MathDraw::Line {
        x: 0.,
        y,
        width: 1.,
        thickness: 0.125,
        color: BLACK,
        dashed,
    };
    let layout = MathLayout {
        baseline: 0.5,
        axis: 0.25,
        height: 0.75,
        depth: 0.25,
        width: 2.,
        items: vec![
            MathDraw::Rect {
                x: -0.25,
                y: 0.,
                width: 2.5,
                height: 0.125,
                color: BLACK,
            },
            line(0.5, false),
            line(0.75, true),
            MathDraw::Glyph {
                x: 1.,
                y: 0.75,
                scale: 0.5,
                font: FontId::MainRegular,
                char_code: '8' as u32,
                color: BLACK,
            },
            MathDraw::Path {
                x: 1.,
                y: 0.5,
                commands: vec![
                    MathPath::MoveTo { x: 0., y: 0. },
                    MathPath::QuadTo {
                        x1: 0.25,
                        y1: -0.25,
                        x: 0.5,
                        y: 0.,
                    },
                ],
                fill: false,
                color: BLACK,
            },
        ],
    };
    for size in [16., 32.] {
        let out = svg::formula_fragment(&layout, size);
        assert_eq!(out.view_box, [-size / 4., 0., size * 2.5, size]);
        assert_eq!(out.ascent, size / 2.);
        assert_eq!(layout.metrics(size).width, 2. * size);
        let d = size * 3. / 8.;
        let body = out.body;
        assert!(body.contains(&format!(r#"stroke-dasharray="{d} {d}""#)));
        assert!(body.contains(&format!(r#"<rect x="0" y="{}""#, 7. * size / 16.)));
        assert!(
            body.contains(&format!(
                "Q{} {} {} {}",
                1.25 * size,
                0.25 * size,
                1.5 * size,
                0.5 * size
            )),
            "{body}"
        );
        assert_eq!(body.matches("<path ").count(), 2);
        assert_eq!(body.matches("<rect ").count(), 2);
        assert!(!body.contains("<svg") && !body.contains("<text"));
    }
}

fn glyph(font: FontId, ch: char, scale: f64) -> MathDraw {
    MathDraw::Glyph {
        font,
        char_code: ch as u32,
        color: BLACK,
        x: 0.,
        y: 0.75,
        scale,
    }
}

#[test]
fn the_drawing_font_supplies_formula_outlines_and_pdf_text() {
    let font = Font::from_bytes(
        helixdraw_render::ir::font::math::font_data("AMS-Regular").unwrap(),
    )
    .unwrap();
    let items = [formula(vec![glyph(FontId::CjkRegular, '✓', 1.)], 0.)];
    let drawing = Drawing {
        font: &font,
        ..page(&items)
    };
    let expected = [formula(vec![glyph(FontId::AmsRegular, '✓', 1.)], 0.)];
    let bytes = pdf::to_pdf(drawing).unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("> <2713>"));
    assert_eq!(svg::to_svg(drawing), svg::to_svg(page(&expected)));
    #[cfg(feature = "png")]
    assert_eq!(
        helixdraw_render::png::to_png(drawing, 1).unwrap(),
        helixdraw_render::png::to_png(page(&expected), 1).unwrap()
    );
}

#[test]
fn fallback_glyphs_survive_svg_but_require_an_embeddable_face_for_pdf_and_png() {
    for ch in ['文', '🌱', '\u{0378}'] {
        let items = [formula(
            vec![
                glyph(FontId::CjkRegular, ch, 1.),
                glyph(FontId::CjkRegular, ch, 0.),
            ],
            0.,
        )];
        let page = page(&items);
        let svg = svg::to_svg_with_options(page, Default::default()).unwrap();
        // Local font availability determines which SVG representation is used.
        let count: usize = ["<path ", "<image ", "<text "]
            .iter()
            .map(|tag| svg.matches(tag).count())
            .sum();
        assert_eq!(count, 1);
        if svg.contains("<text ") {
            assert!(svg.contains(&format!(">{ch}</text>")));
        }
        assert!(pdf::to_pdf(page).unwrap_err().contains("CJK-Regular"));
        #[cfg(feature = "png")]
        assert!(
            helixdraw_render::png::to_png(page, 1)
                .unwrap_err()
                .contains("CJK-Regular")
        );
    }
}

#[test]
fn a_zero_size_occupies_no_font_resource_in_any_writer() {
    let mut item = formula(vec![glyph(FontId::CjkRegular, '汉', 1.)], 0.);
    let Item::Math {
        size,
        metrics,
        parts,
        ..
    } = &mut item
    else {
        panic!()
    };
    *size = 0.;
    *metrics = parts.metrics(*size);
    let items = [item];
    let page = page(&items);
    assert!(!svg::to_svg(page).contains("<g transform="));
    let pdf = pdf::to_pdf(page).unwrap();
    assert!(!String::from_utf8_lossy(&pdf).contains("/Type /Font"));
    #[cfg(feature = "png")]
    assert!(pixels(&items).pixels().iter().all(|p| p.alpha() == 0));
}

#[test]
fn pdf_rejects_nonfinite_color_in_a_grouped_formula_even_on_a_later_page() {
    let first = after_dashes();
    let invalid = Rgba::rgb(0., f32::INFINITY, 0.);
    for (path, rect) in [(BLACK, invalid), (invalid, BLACK)] {
        let parts = vec![
            MathDraw::Path {
                x: 0.,
                y: 0.,
                fill: false,
                color: path,
                commands: vec![
                    MathPath::MoveTo { x: 0., y: 0. },
                    MathPath::LineTo { x: 0.5, y: 0.5 },
                ],
            },
            MathDraw::Rect {
                x: 0.25,
                y: 0.75,
                width: 0.5,
                height: 0.05,
                color: rect,
            },
        ];
        let group = [Item::Opacity {
            items: vec![formula(parts, 0.)],
            opacity: 0.5,
            excluded: vec![],
        }];
        assert!(group[0].geometry_is_finite());
        let err = pdf::to_pdf_pages(&[page(&first), page(&group)]).unwrap_err();
        assert!(err.contains("non-finite"), "{err}");
    }
}

#[test]
fn pdf_validates_alpha_on_individual_glyphs() {
    let mut glyph = glyph(FontId::MathItalic, 'x', 1.);
    let MathDraw::Glyph { color, .. } = &mut glyph else {
        unreachable!()
    };
    color.a = f32::NAN;
    let error = pdf::to_pdf(page(&[formula(vec![glyph], 0.)])).unwrap_err();
    assert!(error.contains("contains a non-finite number"), "{error}");
}

#[test]
fn pdf_skips_invisible_glyphs_before_selecting_math_fonts() {
    for scale in [0., -1.] {
        let items = [formula(vec![glyph(FontId::CjkRegular, '汉', scale)], 0.)];
        let bytes = pdf::to_pdf(page(&items)).unwrap();
        let content = String::from_utf8_lossy(&bytes);
        assert!(!content.contains("/Type /Font") && !content.contains("/ToUnicode"));
    }
}

#[test]
fn pdf_distinguishes_a_missing_formula_face_from_a_missing_glyph() {
    for (face, expected) in [
        (
            FontId::CjkRegular,
            "PDF writer: math font `CJK-Regular` not found",
        ),
        (
            FontId::MathItalic,
            "PDF writer: the math font `Math-Italic` has no glyph for `汉` (U+6C49)",
        ),
    ] {
        let items = [formula(vec![glyph(face, '汉', 1.)], 0.)];
        assert_eq!(pdf::to_pdf(page(&items)).unwrap_err(), expected);
    }
}

#[test]
fn each_part_uses_its_own_color_and_opacity() {
    let ink = Rgba::with_alpha(0., 1., 0., 0.5);
    let mut letter = glyph(FontId::MathItalic, 'x', 1.);
    let MathDraw::Glyph { color, .. } = &mut letter else {
        unreachable!()
    };
    *color = ink;
    let parts = [
        letter,
        MathDraw::Line {
            x: 0.,
            y: 0.5,
            width: 1.,
            thickness: 0.05,
            color: ink,
            dashed: false,
        },
        MathDraw::Rect {
            x: 0.25,
            y: 0.25,
            width: 0.5,
            height: 0.5,
            color: ink,
        },
        MathDraw::Path {
            x: 0.,
            y: 0.,
            fill: true,
            color: ink,
            commands: vec![
                MathPath::MoveTo { x: 0., y: 0. },
                MathPath::LineTo { x: 0.5, y: 0. },
                MathPath::LineTo { x: 0., y: 0.5 },
                MathPath::Close,
            ],
        },
    ];
    for part in parts {
        let mut items = [formula(vec![part], 0.)];
        let Item::Math { color, .. } = &mut items[0] else {
            unreachable!()
        };
        *color = Rgba::with_alpha(1., 0., 0., 0.25);
        let xml = svg::to_svg(page(&items));
        assert!(xml.contains("rgba(0,255,0,0.5)"), "{xml}");
        assert!(!xml.contains("rgba(255,0,0,0.25)"));
        let bytes = pdf::to_pdf(page(&items)).unwrap();
        let out = String::from_utf8_lossy(&bytes);
        assert!(
            out.contains("0 1 0 rg") && out.contains("/ca 0.5"),
            "{items:?}"
        );
        #[cfg(feature = "png")]
        {
            let pix = pixels(&items);
            let pixel = pix.pixels().iter().max_by_key(|p| p.alpha()).unwrap();
            assert_eq!(
                (pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()),
                (0, 128, 0, 128)
            );
        }
    }
}

#[test]
fn formula_unicode_survives_the_pdf_mapping_without_source_text() {
    let symbols = [
        (FontId::MainBold, '𝐀', "D835DC00"),
        (FontId::MathItalic, '𝑥', "D835DC65"),
        (FontId::TypewriterRegular, '𝟶', "D835DFF6"),
        (FontId::AmsRegular, 'ℝ', "211D"),
    ];
    let runs = symbols
        .iter()
        .enumerate()
        .map(|(i, &(font, ch, _))| MathDraw::Glyph {
            font,
            char_code: ch as u32,
            color: BLACK,
            x: i as f64 / 4.,
            y: 0.75,
            scale: 0.25,
        })
        .collect();
    let items = [formula(runs, 0.)];
    let bytes = pdf::to_pdf(page(&items)).unwrap();
    let out = String::from_utf8_lossy(&bytes);
    for (_, ch, code) in symbols {
        assert!(
            out.contains(&format!("> <{code}>")),
            "missing mapping for {ch}"
        );
    }
    assert!(!out.contains("/ActualText"));
}

#[test]
fn both_vector_writers_rotate_a_formula_about_the_same_off_origin_center() {
    let parts = MathLayout {
        width: 1.,
        height: 0.5,
        depth: 0.,
        baseline: 0.5,
        axis: 0.25,
        items: vec![MathDraw::Rect {
            x: 0.,
            y: 0.,
            width: 1.,
            height: 0.5,
            color: BLACK,
        }],
    };
    // The baseline is at 35. The center of the 20 by 10 box is (30, 40).
    let items = [Item::Math {
        pos: P::new(30., 35.),
        anchor: Anchor::Center,
        rotate: 90.,
        size: 20.,
        metrics: parts.metrics(20.),
        parts,
        color: BLACK,
        style: MathStyle::Inline,
        latex: String::new(),
    }];
    let view = page(&items);
    let xml = svg::to_svg(view);
    assert!(xml.contains("rotate(-90 30 -40)"), "{xml}");
    let bytes = pdf::to_pdf(view).unwrap();
    let pdf = String::from_utf8_lossy(&bytes);
    let matrix = pdf
        .lines()
        .filter_map(|s| s.strip_suffix(" cm"))
        .nth(1)
        .unwrap();
    let actual: Vec<f32> = matrix
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect();
    assert_eq!(actual.len(), 6);
    for (n, want) in actual.iter().zip([0., 1., -1., 0., 70., 10.]) {
        assert!((n - want).abs() < 0.001, "{matrix}");
    }
}
