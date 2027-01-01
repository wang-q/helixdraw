//! Logical rows, terminal cell widths and the line-only rendering path.
#![cfg(feature = "png")]

use helixdraw_render::{
    ir::{
        Anchor, Bounds, Drawing, Item, P, Paint, Rgba, Style,
        font::{Cut, Face, Font},
    },
    terminal::{self, Options},
};

const INK: Rgba = Rgba::rgb(1., 0., 0.);
const BOUNDS: Bounds = Bounds {
    min: P::new(0., 0.),
    max: P::new(16., 12.),
};
fn page(items: &[Item]) -> Drawing<'_> {
    Drawing {
        items,
        bounds: BOUNDS,
        font: Font::builtin(),
    }
}
fn options() -> Options {
    Options {
        cols: 8,
        rows: 3,
        ..Options::default()
    }
}
fn render(items: &[Item]) -> Result<String, String> {
    terminal::render(page(items), &options())
}
fn line(a: P, b: P) -> Item {
    Item::Line {
        pts: vec![a, b],
        closed: false,
        style: Style {
            stroke: Some(INK),
            ..Style::default()
        },
    }
}
fn label(text: &str, x: f32, anchor: Anchor, rotate: f32) -> Item {
    Item::Text {
        pos: P::new(x, 6.),
        text: text.into(),
        size: 1.,
        color: INK,
        face: Face::Mono,
        cut: Cut::Plain,
        anchor,
        rotate,
        text_length: None,
    }
}

#[test]
fn crossing_lines_have_one_junction_and_per_row_color_resets() {
    let items = [
        line(P::new(15., 6.), P::new(0., 6.)),
        line(P::new(7., 0.), P::new(7., 12.)),
    ];
    assert_eq!(render(&items).unwrap(), "   │    \n───┼────\n   │    \n");
    let ascii = Options {
        ascii: true,
        color: true,
        ..options()
    };
    let out = terminal::render(page(&items), &ascii).unwrap();
    assert_eq!(
        out.lines().nth(1).unwrap(),
        "\x1b[38;2;255;0;0m---+----\x1b[0m"
    );
    assert_eq!(out.matches("\x1b[0m").count(), 3);
}

fn white_paper() -> Item {
    Item::Rect {
        min: BOUNDS.min,
        max: BOUNDS.max,
        radius: 0.,
        style: Style {
            fill: Some(Paint::Solid(Rgba::rgb(1., 1., 1.))),
            ..Style::default()
        },
    }
}

#[test]
fn transparent_background_and_white_paper_give_the_same_dot_cells() {
    let diagonal = line(P::new(0., 0.), P::new(16., 12.));
    let out = render(std::slice::from_ref(&diagonal)).unwrap();
    assert!(out.chars().any(|c| ('\u{2801}'..='\u{28ff}').contains(&c)));
    assert_eq!(out, render(&[white_paper(), diagonal]).unwrap());
}

#[test]
fn horizontal_labels_reserve_display_cells_including_wide_character_tails() {
    let a = label("甲", 0., Anchor::West, 0.);
    let b = label("bc", 8., Anchor::Center, 0.);
    let c = label("d", 16., Anchor::East, 0.);
    let out = render(&[a.clone(), b, c]).unwrap();
    assert_eq!(out.lines().nth(1), Some("甲 bc  d"));
    assert!(
        render(&[a, label("x", 2., Anchor::West, 0.)])
            .unwrap_err()
            .contains("collision at item 1")
    );
}

#[test]
fn vertical_labels_reverse_direction_and_reject_unplaceable_cells() {
    for (angle, order) in [(90., "C中A"), (-90., "A中C")] {
        let out = render(&[label("A中C", 8., Anchor::Center, angle)]).unwrap();
        assert_eq!(out.split_whitespace().collect::<String>(), order);
    }
    for text in ["abcd", "a\u{301}"] {
        assert!(
            render(&[label(text, 8., Anchor::Center, 90.)])
                .unwrap_err()
                .contains("vertical")
        );
    }
}

#[test]
fn unsupported_labels_report_the_item_instead_of_truncating() {
    for (text, angle) in [
        ("A\nB", 0.),
        ("turn", 45.),
        ("123456789", 0.),
        ("\u{301}", 0.),
    ] {
        assert!(
            render(&[label(text, 4., Anchor::West, angle)])
                .unwrap_err()
                .contains("item 0")
        );
    }
    let items = [label("中文", 0., Anchor::West, 0.)];
    let ascii = Options {
        ascii: true,
        ..options()
    };
    assert!(
        terminal::render(page(&items), &ascii)
            .unwrap_err()
            .contains("character set")
    );
    let group = Item::Opacity {
        opacity: 0.5,
        items: items.to_vec(),
        excluded: vec![],
    };
    assert!(render(&[group]).unwrap_err().contains("grouped or clipped"));
    assert!(
        terminal::render(
            Drawing {
                bounds: Bounds::ORIGIN,
                ..page(&[])
            },
            &options()
        )
        .is_err()
    );
}

#[test]
fn nonfinite_pen_width_is_rejected_for_straight_and_diagonal_lines() {
    for end in [P::new(10., 0.), P::new(10., 5.)] {
        let mut item = line(P::new(0., 0.), end);
        item.style_mut().unwrap().width = f32::NAN;
        assert!(render(&[item]).is_err(), "{end:?}");
    }
}

#[test]
fn ignoring_white_paper_preserves_line_junctions_and_original_item_indices() {
    let mut items = vec![
        white_paper(),
        line(P::new(0., 6.), P::new(16., 6.)),
        line(P::new(8., 0.), P::new(8., 12.)),
        label("A", 0., Anchor::West, 0.),
    ];
    let bare = render(&items[1..]).unwrap();
    assert!(bare.contains('┼'));
    assert_eq!(render(&items).unwrap(), bare);
    items.push(label("B", 0., Anchor::West, 0.));
    assert!(render(&items).unwrap_err().contains("collision at item 4"));
}

#[test]
fn nonfinite_label_geometry_cannot_bypass_cell_placement_checks() {
    for angle in [0., 90.] {
        for (bad_size, bad_length) in [(1., Some(f32::NAN)), (f32::NEG_INFINITY, None)] {
            let mut bad = label("ab", 8., Anchor::Center, angle);
            let Item::Text {
                size, text_length, ..
            } = &mut bad
            else {
                unreachable!()
            };
            *size = bad_size;
            *text_length = bad_length;
            let items = [line(P::new(0., 2.), P::new(12., 2.)), bad];
            assert!(render(&items).unwrap_err().contains("item 1"));
        }
    }
}
