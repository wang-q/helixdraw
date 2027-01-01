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
