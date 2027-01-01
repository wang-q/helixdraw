//! Public layout contracts for resolved formulas, independent of any parser.
use helixdraw_ir::{MathDraw, MathLayout, MathStyle, Rgba};
use helixdraw_typeset::{
    node::{FontId, Glyph, Measurement, Mode, Node},
    prepare,
};

const BLACK: Rgba = Rgba::rgb(0., 0., 0.);

fn ord(ch: char) -> Node {
    Node::Ord {
        mode: Mode::Math,
        glyph: Glyph::new(ch),
    }
}
fn draw(n: Node) -> MathLayout {
    prepare(&[n], BLACK, MathStyle::Display).unwrap()
}
fn glyph(list: &MathLayout, ch: char) -> (f64, f64, f64) {
    list.items
        .iter()
        .find_map(|item| match item {
            MathDraw::Glyph {
                x,
                y,
                scale,
                char_code,
                ..
            } if *char_code == ch as u32 => Some((*x, *y, *scale)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {ch}"))
}
fn scripts(base: Node, sup: Option<Node>, sub: Option<Node>) -> Node {
    Node::SupSub {
        base: Some(Box::new(base)),
        sup: sup.map(Box::new),
        sub: sub.map(Box::new),
    }
}
fn operator(name: &str) -> Node {
    Node::Op {
        limits: true,
        always_handle_sup_sub: None,
        suppress_base_shift: None,
        symbol: true,
        name: Some(name.into()),
        body: None,
    }
}

#[test]
fn sum_limits_switch_from_centered_to_side_scripts_in_text_style() {
    let sum = scripts(operator("∑"), Some(ord('n')), Some(ord('i')));
    let inline = prepare(std::slice::from_ref(&sum), BLACK, MathStyle::Inline).unwrap();
    let display = draw(sum);
    let (sx, sy, _) = glyph(&display, '∑');
    let (nx, ny, ns) = glyph(&display, 'n');
    let (ix, iy, is) = glyph(&display, 'i');
    assert_eq!((ns, is), (0.7, 0.7));
    assert!(ny < sy && sy < iy);
    let width = draw(operator("∑")).width;
    for (x, ch) in [(nx, 'n'), (ix, 'i')] {
        assert!((x + 0.35 * draw(ord(ch)).width - sx - width / 2.).abs() < 1e-9);
    }
    assert!(
        glyph(&inline, 'n').0
            >= prepare(&[operator("∑")], BLACK, MathStyle::Inline)
                .unwrap()
                .width
    );
    assert_eq!(glyph(&inline, 'n').0, glyph(&inline, 'i').0);
    assert!(display.height > inline.height && display.depth > inline.depth);
}

#[test]
fn one_sided_limits_expand_only_the_requested_side_of_a_named_operator() {
    let op = || Node::OperatorName {
        body: vec![ord('l'), ord('i'), ord('m')],
        always_handle_sup_sub: true,
        limits: true,
    };
    let base = draw(op());
    let sup = draw(scripts(op(), Some(ord('1')), None));
    let sub = draw(scripts(op(), None, Some(ord('0'))));
    assert!(sup.height > base.height && sub.depth > base.depth);
    assert_eq!((sup.depth, sub.height), (base.depth, base.height));
    assert_eq!(sup.width, base.width);
    assert_eq!(sub.width, base.width);
    assert!(glyph(&sup, '1').1 < glyph(&sup, 'i').1);
    assert!(glyph(&sub, '0').1 > glyph(&sub, 'i').1);
}

#[test]
fn a_font_on_an_expression_reaches_its_scripts_but_preserves_large_operators() {
    let bold = |n| Node::Font {
        font: Some(FontId::MainBold),
        body: Box::new(n),
    };
    let letters = draw(bold(scripts(ord('x'), Some(ord('2')), Some(ord('i')))));
    assert_eq!(letters.items.len(), 3);
    assert!(letters.items.iter().all(|item| matches!(
        item,
        MathDraw::Glyph {
            font: FontId::MainBold,
            ..
        }
    )));
    let large = draw(bold(scripts(operator("∑"), Some(ord('2')), None)));
    assert!(matches!(
        large.items[0],
        MathDraw::Glyph {
            font: FontId::Size2Regular,
            ..
        }
    ));
    let normal = draw(operator("∫"));
    for op in [r"\oiint", r"\oiiint"] {
        let mut integral = operator(op);
        if let Node::Op { limits, .. } = &mut integral {
            *limits = false;
        }
        let sub = draw(scripts(integral, None, Some(ord('1'))));
        assert!(matches!(sub.items[1], MathDraw::Path { fill: false, .. }));
        assert!(glyph(&sub, '1').1 > sub.baseline);
        assert!(sub.width > normal.width);
    }
}

#[test]
fn a_binomial_has_two_delimiters_and_no_fraction_rule() {
    let fraction = |with_bar| Node::GenFrac {
        continued: false,
        numer: Box::new(ord('n')),
        denom: Box::new(ord('k')),
        has_bar_line: with_bar,
        left_delim: Some("(".into()),
        right_delim: Some(")".into()),
        bar_size: Some(Measurement::Pt(1.)),
    };
    let plain = draw(fraction(false));
    assert_eq!(plain.items.len(), 4);
    assert!(glyph(&plain, '(').0 < glyph(&plain, 'n').0);
    assert!(glyph(&plain, 'n').1 < glyph(&plain, 'k').1);
    assert!(glyph(&plain, 'k').0 < glyph(&plain, ')').0);
    let fraction = draw(fraction(true));
    let rule = fraction
        .items
        .iter()
        .find(|it| matches!(it, MathDraw::Line { .. }))
        .unwrap();
    let MathDraw::Line { y, thickness, .. } = rule else {
        panic!()
    };
    assert_eq!(*thickness, 0.1);
    assert!((*y + fraction.axis - fraction.height).abs() < 1e-9);
}
