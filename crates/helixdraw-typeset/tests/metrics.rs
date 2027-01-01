//! Baseline-relative pixel metrics of complete formulas, including scripts and rules.
use helixdraw_ir::{MathPart, MathStyle, Rgba};
use helixdraw_typeset::{
    Typeset,
    node::{AtomFamily, FontId, Glyph, Measurement, Mode, Node},
    typeset,
};

fn ord(ch: char) -> Node {
    Node::Ord {
        mode: Mode::Math,
        glyph: Glyph::new(ch),
    }
}

fn atom(family: AtomFamily, ch: char) -> Node {
    Node::Atom {
        mode: Mode::Math,
        family,
        glyph: Glyph::new(ch),
    }
}

fn group(body: Vec<Node>) -> Node {
    Node::OrdGroup { body }
}

fn sub(base: char, indices: &str) -> Node {
    Node::SupSub {
        base: Some(Box::new(ord(base))),
        sub: Some(Box::new(group(indices.chars().map(ord).collect()))),
        sup: None,
    }
}

fn fraction(numer: Node, denom: Node) -> Node {
    Node::GenFrac {
        numer: Box::new(numer),
        denom: Box::new(denom),
        has_bar_line: true,
        continued: false,
        left_delim: None,
        right_delim: None,
        bar_size: None,
    }
}

fn variance() -> Node {
    group(vec![
        ord('V'),
        ord('a'),
        ord('r'),
        atom(AtomFamily::Open, '('),
        ord('p'),
        atom(AtomFamily::Close, ')'),
    ])
}

fn display(nodes: &[Node], size: f32) -> Typeset {
    typeset(nodes, size, Rgba::rgb(0., 0., 0.), MathStyle::Display).unwrap()
}

#[test]
fn both_subscripts_shrink_and_share_a_lower_baseline() {
    let set = display(&[sub('F', "ST")], 20.);
    let [
        MathPart::Glyph {
            ch: 'F', at, size, ..
        },
        suffix @ ..,
    ] = set.parts.as_slice()
    else {
        panic!("expected a leading F")
    };
    assert_eq!((at.x, at.y, *size), (0., 0., 20.));
    let [
        MathPart::Glyph {
            ch: 'S',
            at: s,
            size: ss,
            ..
        },
        MathPart::Glyph {
            ch: 'T',
            at: t,
            size: ts,
            ..
        },
    ] = suffix
    else {
        panic!("expected two letters in the subscript")
    };
    assert!(s.x > at.x && t.x > s.x);
    assert_eq!(s.y, t.y);
    assert!(s.y < 0. && s.y > -0.5 * size);
    assert_eq!(ss, ts);
    assert!((ss / size - 0.7).abs() < 1e-5);
}

#[test]
fn the_variance_and_denominator_are_on_opposite_sides_of_one_bar() {
    let set = display(&[fraction(variance(), ord('2'))], 20.);
    let bars = set
        .parts
        .iter()
        .filter_map(|item| match item {
            MathPart::Rule {
                at,
                width,
                thickness,
                ..
            } => Some((*at, *width, *thickness)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [(bar, width, thickness)] = bars[..] else {
        panic!("expected one fraction bar")
    };
    assert!(0. < thickness && thickness < 2.);
    assert!(width > 0. && bar.x >= 0. && bar.x + width <= set.metrics.width + 1e-4);
    let (mut above, mut below) = (String::new(), String::new());
    for part in &set.parts {
        if let MathPart::Glyph { ch, at, .. } = part {
            if at.y > bar.y {
                above.push(*ch)
            } else if at.y < bar.y {
                below.push(*ch)
            }
        }
    }
    assert_eq!(above, "Var(p)");
    assert_eq!(below, "2");
}

#[test]
fn glyph_origins_fit_the_measured_box_in_scientific_labels() {
    let bar = |ch| Node::Accent {
        mark: 'ˉ',
        label: r"\bar".into(),
        is_stretchy: Some(false),
        is_shifty: Some(true),
        base: Box::new(ord(ch)),
    };
    let power = |ch, exponent| Node::SupSub {
        base: Some(Box::new(ord(ch))),
        sup: Some(Box::new(exponent)),
        sub: None,
    };
    let denominator = group(vec![
        bar('p'),
        Node::Kern {
            dimension: Measurement::Mu(3.),
        },
        bar('q'),
    ]);
    let negative = group(vec![atom(AtomFamily::Bin, '−'), ord('5'), ord('0')]);
    for (name, expected, nodes) in [
        (
            "F_ST",
            "FST=Var(p)pˉqˉ",
            vec![
                sub('F', "ST"),
                atom(AtomFamily::Rel, '='),
                fraction(variance(), denominator),
            ],
        ),
        (
            "d_N/d_S",
            "dN/dS",
            vec![sub('d', "N"), ord('/'), sub('d', "S")],
        ),
        ("10^-50", "10−50", vec![ord('1'), power('0', negative)]),
        ("Σm²", "Σm2", vec![ord('Σ'), power('m', ord('2'))]),
    ] {
        let set = display(&nodes, 18.);
        let m = set.metrics;
        assert!(m.width > 0. && m.ascent > 0., "{name}");
        let mut glyphs = String::new();
        for part in &set.parts {
            if let MathPart::Glyph { at, ch, .. } = part {
                assert!((-0.5..=m.width + 0.5).contains(&at.x), "{name} {at:?}");
                assert!(
                    ((-m.descent - 1.)..=(m.ascent + 1.)).contains(&at.y),
                    "{name} {at:?}"
                );
                glyphs.push(*ch);
            }
        }
        assert_eq!(glyphs, expected, "{name}");
    }
}

#[test]
fn an_upright_operator_does_not_change_the_variable_or_the_relation() {
    let set = display(
        &[
            Node::Font {
                font: Some(FontId::MainRegular),
                body: Box::new(group("Var".chars().map(ord).collect())),
            },
            atom(AtomFamily::Open, '('),
            ord('p'),
            atom(AtomFamily::Close, ')'),
            atom(AtomFamily::Rel, '='),
            ord('1'),
        ],
        18.,
    );
    let faces = set
        .parts
        .iter()
        .filter_map(|part| match part {
            MathPart::Glyph { ch, face, .. } => Some((*ch, face.as_str())),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        faces,
        [
            ('V', "Main-Regular"),
            ('a', "Main-Regular"),
            ('r', "Main-Regular"),
            ('(', "Main-Regular"),
            ('p', "Math-Italic"),
            (')', "Main-Regular"),
            ('=', "Main-Regular"),
            ('1', "Main-Regular"),
        ]
    );
}

#[test]
fn a_radical_and_an_overbrace_use_different_kinds_of_ink() {
    let root = Node::Sqrt {
        index: None,
        body: Box::new(ord('2')),
    };
    let set = display(&[root], 18.);
    assert!(matches!(
        &set.parts[..],
        [
            MathPart::Glyph { ch: '√', .. },
            MathPart::Rule { .. },
            MathPart::Glyph { ch: '2', .. },
        ]
    ));
    let brace = Node::HorizBrace {
        label: r"\overbrace".into(),
        is_over: true,
        base: Box::new(group(vec![ord('1'), atom(AtomFamily::Bin, '+'), ord('2')])),
    };
    let set = display(&[brace], 18.);
    let paths = set
        .parts
        .iter()
        .filter(|part| matches!(part, MathPart::Path { .. }));
    assert_eq!(paths.count(), 1);
}

#[test]
fn parentheses_grow_around_a_fraction_while_digits_keep_their_own_face() {
    let pair = Node::LeftRight {
        left: "(".into(),
        right: ")".into(),
        body: vec![fraction(ord('1'), ord('2'))],
    };
    let set = display(&[pair], 18.);
    let mut letters = String::new();
    for part in &set.parts {
        if let MathPart::Glyph { face, ch, .. } = part {
            letters.push(*ch);
            if matches!(ch, '(' | ')') {
                assert!(face.starts_with("Size"), "{face}");
            } else {
                assert_eq!(face, "Main-Regular");
            }
        }
    }
    assert_eq!(letters, "(12)");
}
