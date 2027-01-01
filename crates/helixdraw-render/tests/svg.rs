//! Exercise the document writers with public IR only.
use helixdraw_render::{
    ir::{
        Anchor, Bounds, Drawing, FillRule, Item, P, Rgba, Style,
        font::{Cut, Face, Font},
    },
    svg::{self, SvgOptions},
};

fn page(items: &[Item]) -> Drawing<'_> {
    Drawing {
        items,
        bounds: Bounds {
            min: P::new(-8., -4.),
            max: P::new(80., 32.),
        },
        font: Font::builtin(),
    }
}
fn label(s: &str, face: Face, cut: Cut) -> Item {
    Item::Text {
        pos: P::new(24., 12.),
        text: s.into(),
        size: 12.,
        face,
        cut,
        anchor: Anchor::Center,
        color: Rgba::rgb(0., 0., 0.),
        rotate: 0.,
        text_length: None,
    }
}
fn clip(items: Vec<Item>) -> Item {
    Item::Clip {
        region: Box::new(Item::Circle {
            center: P::new(24., 12.),
            r: 18.,
            style: Style {
                fillrule: FillRule::EvenOdd,
                ..Style::default()
            },
        }),
        items,
    }
}

#[test]
fn embedded_faces_are_deduplicated_across_clips_and_keep_their_weights() {
    let bold = label("ABC", Face::Serif, Cut::Bold);
    let items = [
        bold.clone(),
        clip(vec![label("D", Face::Mono, Cut::Italic), bold]),
    ];
    let full = svg::to_svg_with_fonts(page(&items)).unwrap();
    let subset = svg::to_svg_with_subsets(page(&items)).unwrap();
    assert!(subset.len() < full.len());
    for out in [full, subset] {
        assert_eq!(out.matches("@font-face").count(), 2);
        assert_eq!(out.matches("data:font/ttf;base64,").count(), 2);
        assert!(out.contains("font-family:HxsFont0;font-weight:700;font-style:normal"));
        assert!(out.contains("font-family:HxsFont1;font-weight:400;font-style:italic"));
        assert_eq!(out.matches(r#"font-family="HxsFont0""#).count(), 2);
        assert_eq!(out.matches(r#"font-weight="700""#).count(), 2);
        assert!(out.contains(r#"clip-rule="evenodd""#));
    }
}

#[test]
fn outlines_reuse_one_path_per_cut_and_advance_over_spaces() {
    let items = [
        label("A A", Face::Mono, Cut::Plain),
        label("A", Face::Mono, Cut::Bold),
    ];
    let out = svg::to_svg_with_options(page(&items), SvgOptions { outline_text: true })
        .unwrap();
    assert_eq!(out.matches("<path id=\"glyph").count(), 2);
    assert_eq!(out.matches("xlink:href=\"#glyph0\"").count(), 2);
    assert_eq!(out.matches("xlink:href=\"#glyph1\"").count(), 1);
    assert!(out.contains("translate(13.2 -12)") && out.contains("translate(27.6 -12)"));
    assert!(!out.contains("<text"));
}

#[test]
fn system_text_uses_the_requested_family_or_the_attached_cut() {
    for (face, cut, stack) in [
        (Face::Ui, Cut::Italic, "Arial, Arimo"),
        (Face::Ui, Cut::Plain, "Noto Sans SC"),
        (Face::Serif, Cut::Italic, "Times New Roman"),
        (Face::Serif, Cut::Plain, "Noto Serif SC"),
        (Face::Mono, Cut::Plain, "Fira Mono"),
    ] {
        assert!(svg::to_svg(page(&[label("x", face, cut)])).contains(stack));
    }
    let f = Font::from_bytes(helixdraw_render::ir::font::bytes(
        Font::builtin_bold_italic(),
    ))
    .unwrap();
    let items = [label("test", Face::Ui, Cut::Plain)];
    let out = svg::to_svg(Drawing {
        font: &f,
        ..page(&items)
    });
    assert!(out.contains(r#"font-weight="700" font-style="italic""#));
}
