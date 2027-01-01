//! Distances in the public display list are measured in em.
use helixdraw_ir::{MathDraw, MathStyle, Rgba};
use helixdraw_typeset::{
    node::{AtomFamily, Glyph, Measurement, Mode, Node},
    prepare,
};

fn ord(ch: char) -> Node {
    Node::Ord {
        mode: Mode::Math,
        glyph: Glyph::new(ch),
    }
}

fn plus() -> Node {
    Node::Atom {
        mode: Mode::Math,
        family: AtomFamily::Bin,
        glyph: Glyph::new('+'),
    }
}

fn positions(nodes: &[Node]) -> Vec<(f64, f64)> {
    let list = prepare(nodes, Rgba::rgb(0., 0., 0.), MathStyle::Inline).unwrap();
    list.items
        .iter()
        .map(|item| match item {
            MathDraw::Glyph { x, y, .. } => (*x, *y),
            _ => panic!("expected only letters and operators"),
        })
        .collect()
}

#[test]
fn explicit_kerns_add_to_the_implicit_space_around_a_binary_operator() {
    let base = positions(&[ord('x'), plus(), ord('y')]);
    let spaced = positions(&[
        ord('x'),
        Node::Kern {
            dimension: Measurement::Mu(3.),
        },
        plus(),
        Node::Kern {
            dimension: Measurement::Mu(-1.),
        },
        ord('y'),
    ]);
    assert_eq!(spaced[0], base[0]);
    assert!((spaced[1].0 - base[1].0 - 3. / 18.).abs() < 1e-9);
    assert!((spaced[2].0 - base[2].0 - 2. / 18.).abs() < 1e-9);
}

#[test]
fn simulated_bold_keeps_operator_spacing_and_adds_a_distinct_shadow() {
    let base = positions(&[ord('x'), plus(), ord('y')]);
    let bold = positions(&[
        ord('x'),
        Node::Pmb {
            mclass: "mbin".into(),
            body: vec![plus()],
        },
        ord('y'),
    ]);
    assert_eq!(bold.len(), 4);
    assert!((bold[1].0 - base[1].0 - 0.02).abs() < 1e-9);
    assert!((bold[2].0 - base[1].0).abs() < 1e-9);
    assert!((bold[3].0 - base[2].0).abs() < 1e-9);
}

#[test]
fn each_line_break_has_its_own_extra_space() {
    let rows = positions(&[
        ord('a'),
        Node::Cr {
            size: Some(Measurement::Pt(3.)),
        },
        ord('b'),
        Node::Cr {
            size: Some(Measurement::Em(-0.1)),
        },
        ord('c'),
        Node::Cr { size: None },
        ord('d'),
    ]);
    assert_eq!(rows.len(), 4);
    for (pair, skip) in rows.windows(2).zip([1.5, 1.1, 1.2]) {
        assert_eq!(pair[0].0, pair[1].0);
        assert!((pair[1].1 - pair[0].1 - skip).abs() < 1e-9);
    }
}
