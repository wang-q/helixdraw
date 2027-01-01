//! Inspect emitted ink as well as the declared size of the layout box.
use helixdraw_ir::{MathDraw, MathPart, MathStyle, PathCmd, Rgba};
use helixdraw_typeset::{
    node::{Measurement, Node},
    prepare, typeset,
};

const INK: Rgba = Rgba::rgb(0.25, 0.5, 0.75);

fn pair(left: &str, right: &str, body: Vec<Node>) -> Node {
    Node::LeftRight {
        left: left.into(),
        right: right.into(),
        body,
    }
}
fn rule(height: f64) -> Node {
    Node::Rule {
        width: Measurement::Em(0.4),
        height: Measurement::Em(height),
        shift: None,
    }
}

fn span(cmds: &[PathCmd]) -> (f32, f32) {
    let mut low = f32::INFINITY;
    let mut high = f32::NEG_INFINITY;
    for cmd in cmds {
        let p = match cmd {
            PathCmd::Move(p)
            | PathCmd::Line(p)
            | PathCmd::Quad(_, p)
            | PathCmd::Cubic(_, _, p) => p,
            PathCmd::Close => continue,
        };
        low = low.min(p.y);
        high = high.max(p.y);
    }
    (low, high)
}

#[test]
fn tall_outlines_grow_on_both_sides_of_the_axis_with_the_content() {
    for (left, right) in [
        ("(", ")"),
        ("[", "]"),
        ("⌈", "⌉"),
        ("⌊", "⌋"),
        ("|", "|"),
        ("‖", "‖"),
    ] {
        let body = pair(left, right, vec![rule(8.)]);
        let set = typeset(&[body], 20., INK, MathStyle::Display).unwrap();
        let sides = set
            .parts
            .iter()
            .filter_map(|part| match part {
                MathPart::Path {
                    cmds,
                    fill: true,
                    color,
                    ..
                } => {
                    assert_eq!(*color, INK);
                    Some(span(cmds))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(sides.len(), 2, "{left}");
        for (bottom, top) in sides {
            let height = top - bottom;
            assert!(height > 8. * 20., "{left} only spans {height}px");
            assert!(
                (height - (set.metrics.ascent + set.metrics.descent)).abs() < 10.,
                "{left} {height} {:?}",
                set.metrics
            );
            assert!(
                ((top + bottom) * 0.5 - 5.).abs() < 1.,
                "{left} {bottom} {top}"
            );
        }
    }
}

#[test]
fn very_tall_braces_use_two_connectors_around_each_cusp() {
    let math =
        prepare(&[pair("{", "}", vec![rule(8.)])], INK, MathStyle::Display).unwrap();
    let mut glyphs = String::new();
    let mut joins = 0;
    for item in &math.items {
        match item {
            MathDraw::Glyph { char_code, .. } => {
                glyphs.push(char::from_u32(*char_code).unwrap())
            }
            MathDraw::Path { fill: true, .. } => joins += 1,
            _ => {}
        }
    }
    assert_eq!(glyphs, "⎧⎨⎩⎫⎬⎭");
    assert_eq!(joins, 4);
}

#[test]
fn inner_middle_fences_do_not_take_the_outer_height_or_add_outer_spacing() {
    let fence = || Node::Middle { delim: "|".into() };
    let small = pair(".", ".", vec![rule(0.25), fence()]);
    let outer = pair(".", ".", vec![small.clone(), rule(6.), fence()]);
    let a = prepare(
        &[pair(".", ".", vec![small, rule(6.)])],
        INK,
        MathStyle::Display,
    )
    .unwrap();
    let b = prepare(&[outer], INK, MathStyle::Display).unwrap();
    assert!(
        (b.width - a.width - 0.333).abs() < 1e-6,
        "{} {}",
        a.width,
        b.width
    );
    let bars = b.typeset(20.);
    assert_eq!(
        bars.parts
            .iter()
            .filter(|p| matches!(p, MathPart::Glyph { ch: '∣', .. }))
            .count(),
        1
    );
    assert_eq!(
        bars.parts
            .iter()
            .filter(|p| matches!(p, MathPart::Path { .. }))
            .count(),
        1
    );
}

#[test]
fn fixed_fences_select_the_requested_face_and_grow_without_a_body() {
    let fixed = |size, delim: &str| Node::DelimSizing {
        size,
        delim: delim.into(),
        mclass: "mopen".into(),
    };
    let mut previous = [0.; 2];
    for size in 1..=4 {
        let set = typeset(
            &[
                fixed(size, "."),
                fixed(size, "("),
                fixed(size, "|"),
                fixed(size, "‖"),
            ],
            20.,
            INK,
            MathStyle::Inline,
        )
        .unwrap();
        let [
            MathPart::Glyph {
                ch: '(', face, at, ..
            },
            single,
            double,
        ] = set.parts.as_slice()
        else {
            panic!("unexpected fence parts for size {size}")
        };
        assert_eq!(face, &format!("Size{size}-Regular"));
        assert_eq!(at.x, 0.);
        for (i, bar) in [single, double].iter().enumerate() {
            let MathPart::Path {
                cmds,
                fill: true,
                color,
                ..
            } = bar
            else {
                panic!("expected an outline for size {size}")
            };
            assert_eq!(*color, INK);
            let mut xs = Vec::new();
            for cmd in cmds {
                if let PathCmd::Move(p) | PathCmd::Line(p) = cmd {
                    xs.push(p.x);
                }
            }
            xs.sort_by(f32::total_cmp);
            // Count separate ink bands across a horizontal section at 20 px/em.
            assert!(!xs.is_empty());
            assert_eq!(xs.windows(2).filter(|x| x[1] - x[0] > 2.).count(), i);
            let (bottom, top) = span(cmds);
            assert!(bottom < 0. && top > 0.);
            assert!(top - bottom > previous[i], "{size} {i}");
            previous[i] = top - bottom;
        }
        assert!((previous[0] - previous[1]).abs() < 0.01);
    }
}
