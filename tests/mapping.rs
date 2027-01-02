//! Render x ↦ x² from two Unicode spellings of the variable.
use helixdraw::{
    geometry::bounds_of,
    ir::{Anchor, Drawing, Item, MathStyle, P, ProjectedMathPart, Rgba, font::Font},
    render::{pdf, svg},
    typeset::{
        node::{Arrow, Glyph, Mode, Node},
        prepare,
    },
};

fn mapping(ch: char) -> Item {
    let ord = |ch| Node::Ord {
        glyph: Glyph::new(ch),
        mode: Mode::Math,
    };
    let nodes = [
        ord(ch),
        Node::XArrow {
            kind: Arrow::MapsTo,
            body: Box::new(ord('f')),
            below: None,
        },
        Node::SupSub {
            base: Some(Box::new(ord(ch))),
            sup: Some(Box::new(ord('2'))),
            sub: None,
        },
    ];
    let color = Rgba::rgb(0.2, 0.3, 0.5);
    let style = MathStyle::Display;
    let parts = prepare(&nodes, color, style).unwrap();
    let size = 24.;
    Item::Math {
        pos: P::new(8., -4.),
        anchor: Anchor::Center,
        rotate: 0.,
        latex: String::new(),
        size,
        color,
        style,
        metrics: parts.metrics(size),
        parts,
    }
}

fn page(items: &[Item]) -> Drawing<'_> {
    let font = Font::builtin();
    Drawing {
        items,
        font,
        bounds: bounds_of(items, font).unwrap().grow(2.),
    }
}

#[test]
fn formula_and_text_share_one_drawing_font_and_keep_visible_ink() -> Result<(), String> {
    use helixdraw::{
        ir::{
            font::{Cut, Face, math},
            layout::Align,
        },
        typeset::fragment::{Options, Part, typeset},
    };
    let font = Font::from_bytes(math::font_data("AMS-Regular").unwrap())?;
    let options = Options {
        font: &font,
        face: Face::Ui,
        cut: Cut::Plain,
        size: 18.,
        color: Rgba::rgb(0.2, 0.3, 0.5),
        width: None,
        align: Align::Left,
    };
    let formula = Part::Math {
        style: MathStyle::Inline,
        source: "",
        body: vec![Node::Smash {
            body: Box::new(Node::Ord {
                glyph: Glyph::new('✓'),
                mode: Mode::Text,
            }),
            smash_height: true,
            smash_depth: true,
        }],
    };
    let block = typeset(&[Part::Text("✓"), formula], options)?;
    let items: Vec<_> = block
        .into_row()
        .items
        .into_iter()
        .map(|(item, _)| item)
        .collect();
    let Item::Math { parts, pos, .. } = &items[1] else {
        panic!()
    };
    assert_eq!(parts.baseline, 0.);
    assert!(parts.height > 0.);
    assert!((pos.x - font.width("✓", 18.)).abs() < 1e-5);
    let drawing = Drawing {
        bounds: bounds_of(&items, &font).unwrap(),
        font: &font,
        items: &items,
    };
    let xml = svg::to_svg(drawing);
    assert_eq!(xml.matches("<path ").count(), 1);
    let bytes = pdf::to_pdf(drawing)?;
    let pdf = String::from_utf8_lossy(&bytes);
    assert_eq!(pdf.matches("/ToUnicode").count(), 1);
    assert_eq!(pdf.matches("> <2713>").count(), 1);
    #[cfg(feature = "png")]
    helixdraw::render::png::to_png(drawing, 2)?;
    Ok(())
}

#[test]
fn a_labeled_map_keeps_the_source_letters_and_places_the_superscript() {
    for variable in ['x', '𝑥'] {
        let Item::Math { parts, size, .. } = mapping(variable) else {
            panic!()
        };
        let mut letters = vec![];
        let mut paths = 0;
        for part in parts.projected(size) {
            match part {
                ProjectedMathPart::Glyph { at, ch, slot, .. } => {
                    letters.push((ch, slot, at))
                }
                ProjectedMathPart::Path { .. } => paths += 1,
                _ => {}
            }
        }
        let [
            (a, 'x', left),
            ('f', 'f', label),
            (b, 'x', right),
            ('2', '2', power),
        ] = letters[..]
        else {
            panic!("unexpected glyphs: {letters:?}")
        };
        assert_eq!((a, b), (variable, variable));
        assert_eq!(left.y, right.y);
        assert!(left.x < label.x && label.x < right.x && right.x < power.x);
        assert!(label.y > left.y && power.y > right.y);
        assert!(paths > 0);
    }
}

#[test]
fn plain_and_mathematical_x_share_ink_but_keep_distinct_pdf_text() -> Result<(), String>
{
    let plain = [mapping('x')];
    let italic = [mapping('𝑥')];
    let (a, b) = (page(&plain), page(&italic));
    assert_eq!(a.bounds, b.bounds);
    let xml = svg::to_svg_with_options(a, Default::default())?;
    assert!(xml.contains("<path ") && !xml.contains("<text "));
    assert_eq!(xml, svg::to_svg_with_options(b, Default::default())?);
    // Both pages share a glyph. The last spelling goes into the font map,
    // and the first page marks both occurrences with their source text.
    for (pages, mapped, original) in [
        ([a, b], "<D835DC65>", "/ActualText (x)"),
        ([b, a], "<0078>", "/ActualText <FEFFD835DC65>"),
    ] {
        let bytes = pdf::to_pdf_pages(&pages)?;
        let pdf = String::from_utf8_lossy(&bytes);
        assert!(pdf.contains("/Count 2") && pdf.contains(mapped));
        let (first, second) = pdf.split_once("/MediaBox").unwrap();
        assert_eq!(first.matches(original).count(), 2);
        assert!(!second.contains("/ActualText"));
    }
    #[cfg(feature = "png")]
    {
        use helixdraw::render::png;
        assert_eq!(png::to_png(a, 2)?, png::to_png(b, 2)?);
    }
    Ok(())
}

#[test]
fn resolved_ink_moves_with_the_item_regardless_of_source_or_style_metadata()
-> Result<(), String> {
    let mut items = [mapping('x'), mapping('y')];
    if let Item::Math { pos, rotate, .. } = &mut items[1] {
        pos.y += 50.;
        *rotate = 23.;
    }
    let mut previous = None;
    for _ in 0..2 {
        let view = page(&items);
        let xml = svg::to_svg_with_options(view, Default::default())?;
        assert_eq!(xml.matches("<svg").count(), 1);
        assert_eq!(xml.matches("</svg>").count(), 1);
        assert!(xml.matches("<path").count() >= 2);
        assert!(!xml.contains("id=\"") && xml.contains("rotate(-23 "));
        assert_eq!(svg::to_svg_with_fonts(view)?, xml);
        assert_eq!(svg::to_svg_with_subsets(view)?, xml);
        let bytes = pdf::to_pdf(view)?;
        #[cfg(feature = "png")]
        let pixels = helixdraw::render::png::to_png(view, 2)?;
        for source in ["", r"\unknown", "z"] {
            let mut changed = items.clone();
            for item in &mut changed {
                let Item::Math { latex, style, .. } = item else {
                    unreachable!()
                };
                *latex = source.into();
                *style = MathStyle::Inline;
            }
            let modified = page(&changed);
            assert_eq!(modified.bounds, view.bounds);
            assert_eq!(svg::to_svg_with_options(modified, Default::default())?, xml);
            assert_eq!(pdf::to_pdf(modified)?, bytes);
            #[cfg(feature = "png")]
            assert_eq!(helixdraw::render::png::to_png(modified, 2)?, pixels);
        }
        if let Some(previous) = previous {
            assert_ne!(xml, previous);
        }
        previous = Some(xml);
        items.swap(0, 1);
    }
    Ok(())
}
