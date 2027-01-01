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
