//! Text placement from hand-built drawings.
use helixdraw_render::{
    ir::{
        Anchor, Bounds, Drawing, Item, P, Rgba,
        font::{Cut, Face, Font},
    },
    pdf, svg,
};

fn page(items: &[Item]) -> Drawing<'_> {
    Drawing {
        items,
        bounds: Bounds {
            min: P::new(0., 0.),
            max: P::new(64., 32.),
        },
        font: Font::builtin(),
    }
}

fn label(text: &str, size: f32) -> Item {
    Item::Text {
        pos: P::new(48., 10.),
        anchor: Anchor::East,
        text: text.into(),
        size,
        color: Rgba::rgb(0., 0., 0.),
        face: Face::Mono,
        cut: Cut::Plain,
        rotate: 0.,
        text_length: None,
    }
}

#[test]
fn zero_size_needs_no_glyph() {
    let items = [label("字", 0.)];
    assert!(!svg::to_svg(page(&items)).contains("<text "));
    for (family, expected) in [
        (
            Face::Ui,
            "sans-serif plain face has no glyph for `字` (U+5B57)",
        ),
        (Face::Mono, "monospace font supports ASCII only"),
    ] {
        let mut item = label("字", 12.);
        let Item::Text { face, .. } = &mut item else {
            unreachable!()
        };
        *face = family;
        let err = pdf::to_pdf(page(std::slice::from_ref(&item))).unwrap_err();
        assert!(err.contains(expected) && err.contains('字'), "{err}");
        let Item::Text { size, .. } = &mut item else {
            unreachable!()
        };
        *size = 0.;
        let bytes = pdf::to_pdf(page(&[item])).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("/FontFile"));
    }
    #[cfg(feature = "png")]
    {
        use helixdraw_render::png::to_png;
        let visible = [label("字", 12.)];
        assert_eq!(
            to_png(page(&items), 1).unwrap(),
            to_png(page(&[]), 1).unwrap()
        );
        assert!(
            to_png(page(&visible), 1)
                .unwrap_err()
                .contains("missing glyph")
        );
    }
}

#[cfg(feature = "png")]
#[test]
fn terminal_ignores_zero_size_even_in_a_group() {
    use helixdraw_render::terminal::{Options, render};
    let opt = Options::default();
    let empty = render(page(&[]), &opt).unwrap();
    let items = [label("hidden", 0.)];
    assert_eq!(render(page(&items), &opt).unwrap(), empty);
    let group = [Item::Opacity {
        opacity: 0.5,
        items: items.to_vec(),
        excluded: vec![],
    }];
    assert_eq!(render(page(&group), &opt).unwrap(), empty);
}

#[cfg(feature = "png")]
#[test]
fn trailing_mono_glyph_stays_at_the_east_anchor() {
    use helixdraw_render::png::to_png;
    let items = [label(&format!("{}H", " ".repeat(8192)), 13.)];
    let single = [label("H", 13.)];
    assert!(to_png(page(&items), 4).unwrap() == to_png(page(&single), 4).unwrap());
}

#[test]
fn estimating_a_width_does_not_authorize_an_unmeasured_outline() {
    use helixdraw_render::ir::font;
    let mut bytes = font::bytes(Font::builtin()).to_vec();
    let table = bytes[12..]
        .as_chunks_mut::<16>()
        .0
        .iter_mut()
        .find(|record| &record[..4] == b"hmtx")
        .unwrap();
    table[..4].copy_from_slice(b"xxxx");
    let font = Font::from_bytes(&bytes).unwrap();
    let mut items = [label("Hi", 12.)];
    let Item::Text { face, .. } = &mut items[0] else {
        unreachable!()
    };
    *face = Face::Ui;
    let drawing = Drawing {
        font: &font,
        ..page(&items)
    };
    assert!(svg::to_svg(drawing).contains("textLength"));
    assert!(
        svg::to_svg_with_options(drawing, svg::SvgOptions { outline_text: true })
            .unwrap_err()
            .contains("missing advance")
    );
    #[cfg(feature = "png")]
    assert!(
        helixdraw_render::png::to_png(drawing, 1)
            .unwrap_err()
            .contains("missing advance")
    );
}

#[test]
fn the_single_character_has_no_spacing_to_adjust() {
    let mut items = [label("A", 16.)];
    let natural = svg::to_svg(page(&items));
    let Item::Text { text_length, .. } = &mut items[0] else {
        unreachable!()
    };
    *text_length = Some(42.);
    assert_eq!(svg::to_svg(page(&items)), natural);
    assert!(!natural.contains("textLength"));
}

#[test]
fn rotated_mono_spacing_keeps_the_anchor_and_the_space() {
    let mut items = [label("H H", 10.)];
    let Item::Text {
        text_length,
        rotate,
        ..
    } = &mut items[0]
    else {
        unreachable!()
    };
    *text_length = Some(36.);
    *rotate = 90.;
    let view = page(&items);
    let s = svg::to_svg(view);
    assert!(s.contains("textLength=\"36\""));
    assert!(s.contains("rotate(-90 30 "));
    let outline =
        svg::to_svg_with_options(view, svg::SvgOptions { outline_text: true }).unwrap();
    assert!(outline.contains("rotate(-90 30 "));
    assert!(outline.contains("translate(12 -10)"));
    assert!(outline.contains("translate(42 -10)"));
    assert_eq!(outline.matches("<use ").count(), 2);
    let bytes = pdf::to_pdf(view).unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("9 Tc"));
}

fn numbers<const N: usize>(text: &str) -> [f32; N] {
    let mut fields = text.split_whitespace();
    let values = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
    assert_eq!(fields.next(), None);
    values
}

fn pdf_operands<const N: usize>(pdf: &str, operator: &str) -> [f32; N] {
    let line = pdf
        .lines()
        .find_map(|line| line.strip_suffix(operator))
        .unwrap();
    numbers(line)
}

fn svg_transform<const N: usize>(line: &str, name: &str) -> [f32; N] {
    let (_, rest) = line.split_once(name).unwrap();
    numbers(rest.split_once(')').unwrap().0)
}

#[test]
fn changing_text_length_preserves_anchors_and_distributes_only_the_gaps() {
    let custom =
        Font::from_bytes(helixdraw_render::ir::font::bytes(Font::builtin())).unwrap();
    for (anchor, left) in [
        (Anchor::West, 150.),
        (Anchor::Center, 90.),
        (Anchor::East, 30.),
    ] {
        for (text, size, gaps, glyphs, last) in
            [("Hello", 12., 4., 5, "o"), ("H H", 20., 2., 2, "H")]
        {
            for face in [Face::Ui, Face::Serif, Face::Mono] {
                let items = [Item::Text {
                    pos: P::new(150., 100.),
                    text: text.into(),
                    size,
                    anchor,
                    face,
                    cut: Cut::Plain,
                    color: Rgba::rgb(0., 0., 0.),
                    rotate: 0.,
                    text_length: Some(120.),
                }];
                let view = Drawing {
                    font: &custom,
                    items: &items,
                    bounds: Bounds {
                        min: P::new(0., 0.),
                        max: P::new(300., 200.),
                    },
                };
                let bytes = pdf::to_pdf(view).unwrap();
                let out = String::from_utf8_lossy(&bytes);
                assert_eq!(&pdf_operands::<6>(&out, " Tm")[4..], &[left, 100.]);
                let [gap] = pdf_operands(&out, " Tc");
                let natural = face.width(&custom, Cut::Plain, text, size);
                assert!(
                    (gap - (120. - natural) / gaps).abs() < 1e-3,
                    "{face:?} {text}"
                );

                let xml = svg::to_svg(view);
                assert!(xml.contains(r#"textLength="120""#));
                let outline = svg::to_svg_with_options(
                    view,
                    svg::SvgOptions { outline_text: true },
                )
                .unwrap();
                let xs: Vec<f32> = outline
                    .lines()
                    .filter(|l| l.starts_with("<use "))
                    .map(|line| svg_transform::<2>(line, "translate(")[0])
                    .collect();
                assert_eq!(xs.len(), glyphs);
                assert_eq!(xs[0], left);
                let end =
                    xs.last().unwrap() + face.width(&custom, Cut::Plain, last, size);
                assert!((end - left - 120.).abs() < 0.01, "{face:?} {text}: {end}");
            }
        }
    }
}

#[test]
fn the_rotated_baseline_starts_at_the_same_position_in_pdf_and_svg() {
    for face in [Face::Ui, Face::Mono, Face::Serif] {
        for text_length in [None, Some(120.)] {
            let items = [Item::Text {
                pos: P::new(30., 30.),
                text: "abc".into(),
                size: 10.,
                anchor: Anchor::West,
                face,
                cut: Cut::Plain,
                color: Rgba::rgb(0., 0., 0.),
                rotate: 30.,
                text_length,
            }];
            let view = Drawing {
                bounds: Bounds::point(P::new(90., 30.)).grow(90.),
                ..page(&items)
            };
            let xml = svg::to_svg(view);
            let line = xml.lines().find(|line| line.starts_with("<text")).unwrap();
            let attr = |name| -> f32 {
                line.split_once(&format!(" {name}=\""))
                    .unwrap()
                    .1
                    .split_once('"')
                    .unwrap()
                    .0
                    .parse()
                    .unwrap()
            };
            let (x, y) = (attr("x"), attr("y"));
            let [angle, cx, cy] = svg_transform(line, "rotate(");
            assert_eq!(angle, -30.);
            let width = text_length
                .unwrap_or_else(|| face.width(view.font, Cut::Plain, "abc", 10.));
            assert!((cx - x - width / 2.).abs() < 0.01);
            assert!((cy - y + face.half(view.font) * 10.).abs() < 0.01);

            // SVG rotates around the line box with its y axis pointing down.
            let (sin, cos) = angle.to_radians().sin_cos();
            let sx = cx + (x - cx) * cos - (y - cy) * sin;
            let sy = cy + (x - cx) * sin + (y - cy) * cos;
            let bytes = pdf::to_pdf(view).unwrap();
            let [_, _, _, _, px, py] =
                pdf_operands(&String::from_utf8_lossy(&bytes), " Tm");
            assert!(
                (px - sx).abs() < 0.05 && (py + sy).abs() < 0.05,
                "{line}: {px} {py}"
            );
        }
    }
}
