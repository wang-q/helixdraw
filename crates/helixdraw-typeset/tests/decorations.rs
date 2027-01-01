//! Verify glyph positions, strokes and advance independently of the TeX parser.
use helixdraw_ir::{MathDraw, MathLayout, MathPath, MathStyle, Rgba};
use helixdraw_typeset::{
    node::{Glyph, Mode, Node},
    prepare,
};

fn ord(ch: char) -> Node {
    Node::Ord {
        mode: Mode::Math,
        glyph: Glyph::new(ch),
    }
}
fn letters(s: &str) -> Node {
    Node::OrdGroup {
        body: s.chars().map(ord).collect(),
    }
}
fn draw(n: Node) -> MathLayout {
    prepare(&[n], Rgba::rgb(0.2, 0.4, 0.6), MathStyle::Display).unwrap()
}
fn positions(result: &MathLayout) -> Vec<(u32, f64)> {
    result
        .items
        .iter()
        .filter_map(|item| match item {
            MathDraw::Glyph { char_code, x, .. } => Some((*char_code, *x)),
            _ => None,
        })
        .collect()
}

fn endpoints(commands: &[MathPath]) -> impl Iterator<Item = (f64, f64)> + '_ {
    commands.iter().filter_map(|cmd| match *cmd {
        MathPath::MoveTo { x, y }
        | MathPath::LineTo { x, y }
        | MathPath::QuadTo { x, y, .. }
        | MathPath::CubicTo { x, y, .. } => Some((x, y)),
        MathPath::Close => None,
    })
}

#[test]
fn cancellation_strokes_extend_past_a_group_without_shifting_its_letters() {
    for body in ["x", "abc"] {
        let plain = draw(letters(body));
        for label in [r"\cancel", r"\bcancel", r"\xcancel"] {
            let struck = draw(Node::Enclose {
                label: label.into(),
                body: Box::new(letters(body)),
            });
            assert_eq!(struck.width, plain.width);
            assert_eq!(positions(&struck), positions(&plain), "{label} {body}");
            let MathDraw::Path {
                commands,
                fill: false,
                ..
            } = &struck.items[0]
            else {
                panic!("missing strokes")
            };
            assert_eq!(commands.len(), if label == r"\xcancel" { 4 } else { 2 });
            let [
                MathPath::MoveTo { x: left, y: a },
                MathPath::LineTo { x: right, y: b },
            ] = commands[..2]
            else {
                panic!("missing diagonal")
            };
            let pad = if body.len() == 1 { 0. } else { 0.2 };
            assert_eq!((left, right), (-pad, plain.width + pad));
            assert_eq!(a > b, label != r"\bcancel");
        }
    }
}

#[test]
fn overline_and_underline_keep_the_advance_and_bracket_the_body() {
    let normal = draw(letters("xy"));
    let both = draw(Node::Overline {
        body: Box::new(Node::Underline {
            body: Box::new(letters("xy")),
        }),
    });
    assert_eq!(both.width, normal.width);
    assert_eq!(positions(&both), positions(&normal));
    let mut rules = both
        .items
        .iter()
        .filter_map(|item| match item {
            MathDraw::Line {
                y,
                width,
                thickness,
                dashed: false,
                ..
            } => {
                assert_eq!((*width, *thickness), (normal.width, 0.04));
                Some(*y - both.baseline)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    rules.sort_by(f64::total_cmp);
    assert_eq!(rules.len(), 2);
    assert!(rules[0] < -normal.height && rules[1] > normal.depth);
}

#[test]
fn wide_accents_and_braces_stay_on_the_requested_side() {
    for above in [true, false] {
        let base = || Box::new(letters("XYZ"));
        let accent = if above {
            Node::Accent {
                mark: '^',
                label: r"\widehat".into(),
                base: base(),
                is_stretchy: Some(true),
                is_shifty: None,
            }
        } else {
            Node::AccentUnder {
                mark: '~',
                label: r"\utilde".into(),
                base: base(),
                is_stretchy: Some(true),
                is_shifty: None,
            }
        };
        let brace = Node::HorizBrace {
            label: if above { r"\overbrace" } else { r"\underbrace" }.into(),
            is_over: above,
            base: base(),
        };
        for node in [accent, brace] {
            let set = draw(node);
            assert_eq!(positions(&set).len(), 3);
            let Some(MathDraw::Path {
                y,
                commands,
                fill: true,
                ..
            }) = set.items.last()
            else {
                panic!("missing mark")
            };
            for (_, dy) in endpoints(commands) {
                assert_eq!(*y + dy < set.baseline, above);
            }
        }
    }
}

#[test]
fn negating_a_relation_and_adding_a_slash_keep_the_body_visible() {
    for (label, body) in [
        (r"\centernot", "="),
        (r"\slashed", "D"),
        (r"\slashed", "k"),
        (r"\slashed", "f"),
        (r"\slashed", "A"),
    ] {
        let set = draw(Node::Enclose {
            label: label.into(),
            body: Box::new(letters(body)),
        });
        let glyphs = positions(&set);
        assert_eq!(glyphs.len(), 2);
        assert_eq!(glyphs[1].0, body.as_bytes()[0] as u32);
        assert!(matches!(glyphs[0].0, 0x2f | 0xe020));
        assert!(set.width >= draw(letters(body)).width);
    }
}

#[test]
fn phase_and_actuarial_angles_leave_the_argument_under_the_roof_or_above_the_line() {
    for (label, filled) in [(r"\phase", true), (r"\angl", false)] {
        let set = draw(Node::Enclose {
            label: label.into(),
            body: Box::new(ord('x')),
        });
        assert_eq!(positions(&set).len(), 1);
        assert!(
            matches!(&set.items[0],MathDraw::Path{fill,commands,..} if *fill==filled && commands.len()>=3)
        );
        assert!(set.width >= draw(ord('x')).width);
    }
}

#[test]
fn nested_accents_raise_only_the_outer_mark() {
    let accent = |label: &str, mark, base| Node::Accent {
        label: label.into(),
        mark,
        base: Box::new(base),
        is_stretchy: Some(false),
        is_shifty: Some(true),
    };
    let plain = draw(ord('x'));
    for (label, mark) in [
        (r"\tilde", '~'),
        (r"\hat", '^'),
        (r"\bar", 'ˉ'),
        (r"\vec", '\u{20d7}'),
    ] {
        let base = || accent(label, mark, ord('x'));
        let inner = draw(base());
        let outer = draw(accent(r"\tilde", '~', base()));
        assert_eq!((outer.width, outer.depth), (plain.width, plain.depth));
        // The outer tilde clears the inner ink without counting its depth twice.
        assert!(
            outer.height > inner.height && outer.height - inner.height < 0.35,
            "{label}"
        );
        let offsets = |set: &MathLayout| {
            set.items
                .iter()
                .map(|item| match item {
                    MathDraw::Glyph { y, .. } | MathDraw::Path { y, .. } => {
                        set.height - y
                    }
                    _ => panic!("unexpected accent"),
                })
                .collect::<Vec<_>>()
        };
        let original = offsets(&inner);
        let stacked = offsets(&outer);
        assert_eq!(stacked.len(), 3);
        assert!((stacked[0] - original[0]).abs() < 1e-9);
        assert!((stacked[1] - original[1]).abs() < 1e-9);
        if mark == '~' {
            assert!(stacked[2] > stacked[1]);
        }
    }
}

#[test]
fn extensible_relations_center_both_labels_on_the_longer_span() {
    use helixdraw_typeset::node::Arrow::*;
    let digit = draw(ord('1')).width;
    for kind in [
        Right,
        Left,
        Both,
        DoubleRight,
        DoubleLeft,
        DoubleBoth,
        LeftHarpoonUp,
        LeftHarpoonDown,
        RightHarpoonUp,
        RightHarpoonDown,
        Equal,
        TwoHeadLeft,
        TwoHeadRight,
        RightLeftHarpoons,
        LeftRightHarpoons,
        RightEquilibrium,
        LeftEquilibrium,
        HookLeft,
        HookRight,
        MapsTo,
        ToFrom,
        RightLeft,
    ] {
        let arrow = |top: &str, bottom: Option<&str>| {
            draw(Node::XArrow {
                kind,
                body: Box::new(letters(top)),
                below: bottom.map(|s| Box::new(letters(s))),
            })
        };
        let short = arrow("1", None);
        let long = arrow("1", Some("111111"));
        let reverse = arrow("111111", Some("1"));
        assert!(
            long.width > short.width && long.depth > short.depth,
            "{kind:?}"
        );
        assert_eq!(long.width, reverse.width);
        let [
            MathDraw::Path {
                x,
                y,
                commands,
                fill: true,
                ..
            },
            labels @ ..,
        ] = long.items.as_slice()
        else {
            panic!("{kind:?}")
        };
        assert!(x.abs() < 1e-6 && (y - long.baseline + long.axis).abs() < 1e-6);
        let mut left = f64::INFINITY;
        let mut right = f64::NEG_INFINITY;
        for (x, _) in endpoints(commands) {
            left = left.min(x);
            right = right.max(x);
        }
        assert!(
            left.abs() < 0.01 && (right - long.width).abs() < 0.01,
            "{kind:?} {left} {right} {}",
            long.width
        );
        assert_eq!(labels.len(), 7);
        for (i, label) in labels.iter().enumerate() {
            let MathDraw::Glyph {
                x, y: base, scale, ..
            } = label
            else {
                panic!()
            };
            assert_eq!(base < y, i == 0);
            assert_eq!(*scale, 0.7);
            let (index, count) = if i == 0 {
                (0, 1)
            } else {
                (i - 1, labels.len() - 1)
            };
            let advance = digit * scale;
            let start = (long.width - advance * count as f64) / 2.;
            assert!(
                (x - start - index as f64 * advance).abs() < 1e-5,
                "{kind:?} {i}"
            );
        }
    }
}

#[test]
fn paired_stretchy_accents_cover_narrow_and_wide_bodies_on_both_sides() {
    for text in ["i", "ABCD"] {
        let normal = draw(letters(text));
        for (over, under, mark) in [
            (r"\overgroup", r"\undergroup", '⏜'),
            (r"\overleftarrow", r"\underleftarrow", '←'),
            (r"\overrightarrow", r"\underrightarrow", '→'),
            (r"\overleftrightarrow", r"\underleftrightarrow", '↔'),
            (r"\overlinesegment", r"\underlinesegment", '―'),
            (r"\overbracket", r"\underbracket", '⎴'),
        ] {
            let above = draw(Node::Accent {
                label: over.into(),
                mark,
                is_shifty: None,
                is_stretchy: Some(true),
                base: Box::new(letters(text)),
            });
            let below = draw(Node::AccentUnder {
                label: under.into(),
                mark,
                is_shifty: None,
                is_stretchy: Some(true),
                base: Box::new(letters(text)),
            });
            assert_eq!(above.width, below.width);
            assert_eq!(positions(&above), positions(&below));
            assert!(
                above.height > normal.height && below.depth > normal.depth,
                "{over} {under}"
            );
            assert!(above.width >= normal.width);
            let pad = (above.width - normal.width) * 0.5;
            assert!((positions(&above)[0].1 - pad).abs() < 1e-6);
            for (list, top) in [(&above, true), (&below, false)] {
                let Some(MathDraw::Path {
                    x,
                    y,
                    commands,
                    fill: true,
                    ..
                }) = list.items.last()
                else {
                    panic!("{over}")
                };
                let (mut left, mut right) = (f64::INFINITY, f64::NEG_INFINITY);
                for (dx, dy) in endpoints(commands) {
                    left = left.min(x + dx);
                    right = right.max(x + dx);
                    assert_eq!(y + dy < list.baseline, top, "{over} {under}");
                }
                assert!(
                    left.abs() < 0.01 && (right - list.width).abs() < 0.01,
                    "{over} {under} {left} {right} {}",
                    list.width
                );
            }
        }
    }
}

#[test]
fn triple_and_quadruple_dots_project_to_separate_closed_disks_above_the_letter() {
    use helixdraw_ir::{MathPart, PathCmd};
    for (label, n) in [(r"\dddot", 3), (r"\ddddot", 4)] {
        let set = draw(Node::Accent {
            mark: '.',
            label: label.into(),
            is_stretchy: None,
            is_shifty: None,
            base: Box::new(ord('i')),
        })
        .typeset(20.);
        let [
            MathPart::Glyph { at, ch: 'i', .. },
            MathPart::Path {
                cmds, fill: true, ..
            },
        ] = set.parts.as_slice()
        else {
            panic!("{label}")
        };
        let mut dots = Vec::new();
        for ring in cmds.split_inclusive(|c| matches!(c, PathCmd::Close)) {
            let [
                PathCmd::Move(right),
                PathCmd::Cubic(_, _, top),
                PathCmd::Cubic(_, _, left),
                PathCmd::Cubic(_, _, bottom),
                PathCmd::Cubic(_, _, end),
                PathCmd::Close,
            ] = ring
            else {
                panic!("open dot")
            };
            assert_eq!(end, right);
            assert!(bottom.y > at.y && top.y > bottom.y);
            assert!((right.x - left.x - (top.y - bottom.y)).abs() < 1e-5);
            dots.push((left.x, right.x));
        }
        assert_eq!(dots.len(), n);
        assert!(dots.windows(2).all(|pair| pair[0].1 < pair[1].0));
        assert!((dots[0].0 + dots[n - 1].1 - set.metrics.width).abs() < 1e-5);
    }
}

#[test]
fn adding_a_slash_to_a_bold_run_keeps_the_glyphs_and_the_advance() {
    use helixdraw_typeset::node::FontId;
    let bold = |body| {
        draw(Node::Font {
            font: Some(FontId::MainBold),
            body: Box::new(body),
        })
    };
    for (label, text) in [(r"\slashed", "AB"), (r"\centernot", "==")] {
        let plain = bold(letters(text));
        let marked = bold(Node::Enclose {
            label: label.into(),
            body: Box::new(letters(text)),
        });
        assert_eq!(plain.width, marked.width);
        assert_eq!(marked.items.len(), 3);
        for (a, b) in positions(&plain)
            .into_iter()
            .zip(positions(&marked).into_iter().skip(1))
        {
            assert_eq!(a.0, b.0);
            assert!((a.1 - b.1).abs() < 1e-9);
        }
        assert!(marked.items[1..].iter().all(|part| matches!(
            part,
            MathDraw::Glyph {
                font: FontId::MainBold,
                ..
            }
        )));
    }
}
