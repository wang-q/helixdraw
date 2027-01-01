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
            for command in commands {
                let dy = match command {
                    MathPath::MoveTo { y, .. }
                    | MathPath::LineTo { y, .. }
                    | MathPath::CubicTo { y, .. }
                    | MathPath::QuadTo { y, .. } => *y,
                    MathPath::Close => continue,
                };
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
