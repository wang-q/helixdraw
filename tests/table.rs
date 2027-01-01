//! Place a measured table as a host would, then inspect its drawing output.
use helixdraw::{
    geometry::bounds_of,
    ir::{
        Anchor, Drawing, Item, MathStyle, Rgba,
        font::{Cut, Face, Font},
        layout::{Align, MeasuredRow, table::Column},
    },
    render::{pdf, svg},
    typeset::{
        fragment::{Baseline, Options, Part, TableRow, typeset},
        node::{Glyph, Mode, Node},
    },
};

fn table(baseline: Baseline) -> Vec<Item> {
    let col = |anchor| Column::Cell {
        anchor,
        before: None,
        after: None,
    };
    let cell = |s| vec![Part::Text(s)];
    let rows = vec![
        TableRow {
            cells: vec![cell("ID"), cell("Value")],
            gap: 0.,
        },
        TableRow {
            cells: vec![
                cell("1"),
                vec![Part::Math {
                    source: "caller label",
                    body: vec![Node::Ord {
                        glyph: Glyph::new('x'),
                        mode: Mode::Math,
                    }],
                    style: MathStyle::Inline,
                }],
            ],
            gap: 0.,
        },
        TableRow {
            cells: vec![cell("2"), cell("42")],
            gap: 0.,
        },
    ];
    let parts = [Part::Tabular {
        columns: vec![
            col(Anchor::West),
            Column::Rule { dashed: false },
            col(Anchor::East),
        ],
        rows,
        rules: &[0, 1, 0, 1],
        baseline,
    }];
    let block = typeset(
        &parts,
        Options {
            font: Font::builtin(),
            face: Face::Mono,
            cut: Cut::Plain,
            size: 10.,
            color: Rgba::rgb(0., 0., 0.),
            width: None,
            align: Align::Left,
        },
    )
    .unwrap();
    // Two columns, 2 and 5 characters across, with four 0.6 em margins.
    assert_eq!(block.measure().width, 66.);
    let mut row = MeasuredRow::default();
    block.append_to(&mut row, -6., 20., false);
    row.items.into_iter().map(|(i, _)| i).collect()
}

#[test]
fn the_numeric_column_and_its_formula_share_a_right_edge_in_every_baseline_mode() {
    let font = Font::builtin();
    for baseline in [Baseline::Top, Baseline::Center, Baseline::Bottom] {
        let items = table(baseline);
        for [key, value] in items[..6].as_chunks::<2>().0 {
            let label = key.text_placement(font).unwrap();
            assert_eq!(label.origin.x, 0.);
            let (right, y) = match value {
                Item::Math { pos, metrics, .. } => (pos.x + metrics.width, pos.y),
                text => {
                    let value = text.text_placement(font).unwrap();
                    (value.origin.x + value.width, value.origin.y)
                }
            };
            assert_eq!(y, label.origin.y);
            assert!((right - 54.).abs() < 1e-5);
        }
        let start = items[0].text_placement(font).unwrap().origin.y;
        let end = items[4].text_placement(font).unwrap().origin.y;
        assert!((start - end - 24.4).abs() < 1e-5);
        match baseline {
            Baseline::Top => assert_eq!(start, 20.),
            Baseline::Bottom => assert_eq!(end, 20.),
            Baseline::Center => assert!(start > 20. && end < 20.),
        }
        let bounds = bounds_of(&items, font).unwrap();
        // The conservative ink box adds half the rule width to each edge.
        assert_eq!((bounds.min.x, bounds.max.x), (-6.2, 60.2));
    }
}

#[test]
fn exporting_keeps_body_text_selectable_and_rules_separate_from_the_formula() {
    let items = table(Baseline::Bottom);
    let font = Font::builtin();
    let page = Drawing {
        items: &items,
        font,
        bounds: bounds_of(&items, font).unwrap().grow(1.),
    };
    let xml = svg::to_svg(page);
    assert_eq!(xml.matches("<text ").count(), 5);
    assert!(xml.contains(r#"<text x="42" y="-20""#) && xml.contains(">42</text>"));
    assert_eq!(xml.matches(r#"stroke-width="0.4""#).count(), 5);
    let Item::Math {
        ref parts, size, ..
    } = items[3]
    else {
        panic!("expected a formula")
    };
    let glyph = svg::formula_fragment(parts, size);
    assert!(xml.contains(&glyph.body) && glyph.body.contains("<path "));
    assert!(!xml.contains("caller label"));

    let output = pdf::to_pdf(page).unwrap();
    let pdf = String::from_utf8_lossy(&output);
    assert!(pdf.contains("1 0 0 1 42 20 Tm\n(42) Tj"));
    assert!(pdf.contains("/ToUnicode") && pdf.contains("/Courier"));
    assert_eq!(pdf.lines().filter(|l| *l == "0.4 w").count(), 5);
    assert!(!pdf.contains("caller label"));
}
