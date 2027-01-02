//! Public layout contracts for resolved formulas, independent of any parser.
use helixdraw_ir::{MathDraw, MathLayout, MathStyle, Rgba};
use helixdraw_typeset::{
    node::{FontId, Glyph, Measurement, Mode, Node, Overlap, StyleStr},
    prepare,
};

const BLACK: Rgba = Rgba::rgb(0., 0., 0.);

fn ord(ch: char) -> Node {
    Node::Ord {
        mode: Mode::Math,
        glyph: Glyph::new(ch),
    }
}
fn group(s: &str) -> Node {
    Node::OrdGroup {
        body: s.chars().map(ord).collect(),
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
fn widening_a_root_index_moves_the_radical_not_the_start_of_the_index() {
    let root = |digits| {
        draw(Node::Sqrt {
            body: Box::new(ord('x')),
            index: Some(Box::new(group(digits))),
        })
    };
    let small = root("3");
    let wide = root("34567");
    assert_eq!(glyph(&small, '3'), glyph(&wide, '3'));
    let (x, y, scale) = glyph(&wide, '7');
    let (body, baseline, _) = glyph(&wide, 'x');
    assert!(x + scale * draw(ord('7')).width < body);
    assert_eq!(scale, 0.5);
    assert!(y < baseline);
    assert!(
        (glyph(&wide, '√').0 - glyph(&small, '√').0 - (wide.width - small.width)).abs()
            < 1e-9
    );
    let MathDraw::Line { x, width, .. } = wide.items[6] else {
        panic!()
    };
    assert_eq!(x, body);
    assert_eq!(width, draw(ord('x')).width);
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

#[test]
fn composite_relations_have_two_parallel_rules_under_their_mark() {
    for (ch, alias) in [('≘', '\u{e258}'), ('≞', '\u{e25e}')] {
        let result = draw(ord(ch));
        assert_eq!(result.items, draw(ord(alias)).items);
        let [
            mark,
            MathDraw::Line { x, y, width, .. },
            MathDraw::Line {
                x: r,
                y: b,
                width: w,
                ..
            },
        ] = result.items.as_slice()
        else {
            panic!()
        };
        assert_eq!((x, width), (r, w));
        assert!(y < b);
        match mark {
            MathDraw::Path {
                y: top,
                fill: false,
                ..
            } => assert!(top < y),
            MathDraw::Glyph {
                y: top,
                char_code: 109,
                ..
            } => assert!(top < y),
            _ => panic!("missing mark above equality"),
        }
    }
    for (ch, fill) in [('⊷', true), ('⊶', false)] {
        let result = draw(ord(ch));
        assert!(matches!(result.items[0],MathDraw::Path{fill:f,..} if f==fill));
        assert!(matches!(result.items[2],MathDraw::Path{fill:f,..} if f!=fill));
    }
}

#[test]
fn phantoms_reserve_space_without_ink_and_smash_keeps_the_ink() {
    let body = || group("Ag");
    let normal = draw(body());
    let hidden = draw(Node::Phantom { body: vec![body()] });
    let vertical = draw(Node::VPhantom {
        body: Box::new(body()),
    });
    assert!(vertical.items.is_empty() && hidden.items.is_empty());
    assert_eq!(
        (hidden.width, hidden.height, hidden.depth),
        (normal.width, normal.height, normal.depth)
    );
    assert_eq!(
        (vertical.width, vertical.height, vertical.depth),
        (0., normal.height, normal.depth)
    );
    for (h, d) in [(true, true), (true, false), (false, true)] {
        let smashed = draw(Node::Smash {
            body: Box::new(body()),
            smash_height: h,
            smash_depth: d,
        });
        assert_eq!(smashed.items, normal.items);
        assert_eq!(smashed.width, normal.width);
        assert!(
            (smashed.height - normal.height).abs() < 1e-9
                && (smashed.depth - normal.depth).abs() < 1e-9
        );
    }
}

#[test]
fn an_overlap_preserves_the_following_origin_and_recovers_standalone_ink() {
    let letter = draw(ord('1'));
    for (alignment, factor) in [
        (Overlap::Left, -1.),
        (Overlap::Center, -0.5),
        (Overlap::Right, 0.),
    ] {
        let lap = || Node::Lap {
            alignment,
            body: Box::new(ord('1')),
        };
        assert_eq!(draw(lap()).items, letter.items);
        let pair = prepare(&[lap(), ord('2')], BLACK, MathStyle::Inline).unwrap();
        assert_eq!(glyph(&pair, '2').0, 0.);
        assert_eq!(glyph(&pair, '1').0, factor * letter.width);
        assert_eq!(pair.width, letter.width);
    }
}

#[test]
fn braces_center_their_labels_instead_of_adding_side_scripts() {
    for above in [true, false] {
        let brace = Node::HorizBrace {
            label: if above { r"\overbrace" } else { r"\underbrace" }.into(),
            is_over: above,
            base: Box::new(group("123")),
        };
        let list = draw(scripts(
            brace,
            above.then(|| ord('n')),
            (!above).then(|| ord('n')),
        ));
        let (x, y, scale) = glyph(&list, 'n');
        assert!((x + scale * draw(ord('n')).width / 2. - list.width / 2.).abs() < 1e-9);
        assert_eq!(y < glyph(&list, '1').1, above);
    }
}

#[test]
fn size_changes_are_scoped_and_recover_the_outer_size() {
    let inner = Node::Styling {
        style: StyleStr::Scriptscript,
        body: vec![
            ord('y'),
            Node::Styling {
                style: StyleStr::Display,
                body: vec![ord('z')],
            },
        ],
    };
    let list = prepare(&[ord('x'), inner, ord('t')], BLACK, MathStyle::Inline).unwrap();
    assert_eq!(
        ['x', 'y', 'z', 't'].map(|ch| glyph(&list, ch).2),
        [1., 0.5, 1., 1.]
    );
}

#[test]
fn limits_preserve_the_baseline_of_a_custom_operator() {
    let op = |body: &str, suppress| Node::Op {
        limits: true,
        always_handle_sup_sub: None,
        suppress_base_shift: Some(suppress),
        symbol: false,
        name: None,
        body: Some(body.chars().map(ord).collect()),
    };
    let offset = |layout: &MathLayout| glyph(layout, 'A').1 - layout.baseline;
    let letter = draw(ord('A'));
    let center = (letter.height - letter.depth) / 2. - letter.axis;
    assert!(center > 0.);
    // Only a single symbol should be centered on the axis. Multi-letter
    // operators and explicitly unshifted bases use the surrounding baseline.
    for (body, suppress, expected) in
        [("A", false, center), ("A", true, 0.), ("AB", false, 0.)]
    {
        let plain = draw(op(body, suppress));
        let limits = draw(scripts(op(body, suppress), Some(ord('n')), Some(ord('i'))));
        for set in [&plain, &limits] {
            let shift = offset(set);
            assert!(
                (shift - expected).abs() < 1e-9,
                "{body}, suppress={suppress}, shift={shift}, expected={expected}"
            );
        }
        assert!(glyph(&limits, 'n').1 < glyph(&limits, 'A').1);
        assert!(glyph(&limits, 'i').1 > glyph(&limits, 'A').1);
    }
}

#[test]
fn nonfinite_lengths_are_rejected_before_their_containing_boxes_are_measured() {
    use helixdraw_typeset::node::Measurement::*;
    let bad = [
        Node::Kern {
            dimension: Mu(f64::NAN),
        },
        Node::Rule {
            shift: Some(Ex(f64::INFINITY)),
            width: Em(1.),
            height: Pt(2.),
        },
        Node::Rule {
            shift: None,
            width: Pt(f64::NEG_INFINITY),
            height: Pt(2.),
        },
        Node::Rule {
            shift: None,
            width: Em(1.),
            height: Em(f64::NAN),
        },
        Node::Cr {
            size: Some(Pt(f64::INFINITY)),
        },
        Node::GenFrac {
            continued: false,
            numer: Box::new(ord('1')),
            denom: Box::new(ord('2')),
            has_bar_line: true,
            left_delim: None,
            right_delim: None,
            bar_size: Some(Pt(f64::NAN)),
        },
    ];
    for node in bad {
        let invalid = Node::OrdGroup {
            body: vec![ord('x'), node, ord('y')],
        };
        let out = prepare(&[invalid], Rgba::rgb(0., 0., 0.), MathStyle::Display);
        assert!(out.unwrap_err().contains("finite"));
    }
}

#[test]
fn the_pixel_entry_point_rejects_invalid_sizes_and_projected_overflow() {
    use helixdraw_typeset::{node::Measurement, typeset};
    let ink = Rgba::rgb(0., 0., 0.);
    let nodes = [group("1234")];
    for size in [f32::NAN, f32::INFINITY, -1., f32::MAX] {
        assert!(
            typeset(&nodes, size, ink, MathStyle::Inline).is_err(),
            "accepted {size}"
        );
    }
    let zero = typeset(&nodes, 0., ink, MathStyle::Inline).unwrap();
    assert_eq!(zero.metrics.width, 0.);
    let offset = [
        Node::Kern {
            dimension: Measurement::Em(2.),
        },
        ord('x'),
        Node::Kern {
            dimension: Measurement::Em(-2.),
        },
    ];
    let em = prepare(&offset, ink, MathStyle::Inline).unwrap();
    assert!(em.width < 1.);
    assert!(typeset(&offset, f32::MAX, ink, MathStyle::Inline).is_err());
}

#[test]
fn internal_nodes_and_explicit_gaps_preserve_the_unary_minus() {
    let minus = Node::Atom {
        mode: Mode::Math,
        family: helixdraw_typeset::node::AtomFamily::Bin,
        glyph: Glyph::new('−'),
    };
    let plain = prepare(&[minus.clone(), ord('1')], BLACK, MathStyle::Display).unwrap();
    let gap = Node::Kern {
        dimension: Measurement::Mu(3.),
    };
    let sign = prepare(
        &[gap, Node::Internal {}, minus, ord('1')],
        BLACK,
        MathStyle::Display,
    )
    .unwrap();
    for ch in ['−', '1'] {
        let x = glyph(&plain, ch).0;
        assert!((glyph(&sign, ch).0 - x - 3. / 18.).abs() < 1e-8);
    }
    assert!((sign.width - plain.width - 3. / 18.).abs() < 1e-8);
}

#[test]
fn typed_atoms_and_explicit_classes_put_the_same_space_between_digits() {
    use helixdraw_typeset::node::AtomFamily::*;
    let measure = |item| {
        let list =
            prepare(&[ord('1'), item, ord('2')], BLACK, MathStyle::Display).unwrap();
        (glyph(&list, 'x').0, glyph(&list, '2').0)
    };
    let first = draw(ord('1')).width;
    let middle = draw(ord('x')).width;
    for (family, tag, left, right) in [
        (Bin, "mbin", 4., 4.),
        (Rel, "mrel", 5., 5.),
        (Inner, "minner", 3., 3.),
        (Punct, "mpunct", 0., 3.),
        (Open, "mopen", 0., 0.),
        (Close, "mclose", 0., 0.),
    ] {
        let atom = Node::Atom {
            mode: Mode::Math,
            family,
            glyph: Glyph::new('x'),
        };
        let wrapper = Node::MClass {
            mclass: tag.into(),
            body: vec![ord('x')],
        };
        let (x, next) = measure(wrapper);
        assert!((x - first - left / 18.).abs() < 1e-8, "{tag}");
        assert!((next - x - middle - right / 18.).abs() < 1e-8, "{tag}");
        let typed = measure(atom);
        assert!(
            (typed.0 - x).abs() < 1e-8 && (typed.1 - next).abs() < 1e-8,
            "{tag}"
        );
    }
}

#[test]
fn continued_fractions_only_drop_the_trailing_null_fence() {
    let frac = |continued| {
        draw(Node::GenFrac {
            numer: Box::new(ord('1')),
            denom: Box::new(ord('2')),
            left_delim: None,
            right_delim: None,
            continued,
            has_bar_line: true,
            bar_size: Some(Measurement::Pt(0.7)),
        })
    };
    for continued in [false, true] {
        let result = frac(continued);
        let bars: Vec<_> = result
            .items
            .iter()
            .filter_map(|it| match it {
                MathDraw::Line {
                    x,
                    width,
                    thickness,
                    ..
                } => Some((*x, *width, *thickness)),
                _ => None,
            })
            .collect();
        let [(left, width, thickness)] = bars[..] else {
            panic!()
        };
        assert!((thickness - 0.07).abs() < 1e-9);
        assert!((left - 0.12).abs() < 1e-9);
        let right = result.width - left - width;
        assert!((right - if continued { 0. } else { 0.12 }).abs() < 1e-9);
        assert!(
            glyph(&result, '1').1 < result.baseline
                && glyph(&result, '2').1 > result.baseline
        );
    }
}

#[test]
fn side_scripts_on_a_display_integral_start_at_distinct_horizontal_positions() {
    let mut base = operator("∫");
    if let Node::Op { limits, .. } = &mut base {
        *limits = false;
    }
    let formula = scripts(base, Some(ord('1')), Some(ord('0')));
    for (style, sup, sub) in [
        (MathStyle::Display, 20.0002, 11.1112),
        (MathStyle::Inline, 13.3334, 9.4444),
    ] {
        let layout = prepare(std::slice::from_ref(&formula), BLACK, style).unwrap();
        let x = |digit| glyph(&layout, digit).0 * 20.;
        assert!((x('1') - sup).abs() < 1e-5, "{style:?} {}", x('1'));
        assert!((x('0') - sub).abs() < 1e-5, "{style:?} {}", x('0'));
    }
}

#[test]
fn integral_limits_follow_the_slant_in_display_and_move_to_the_side_inline() {
    use helixdraw_ir::MathPart;
    use helixdraw_typeset::typeset;
    let integral = scripts(operator("∫"), Some(ord('1')), Some(ord('0')));
    let layout = |style| {
        let result =
            typeset(std::slice::from_ref(&integral), 20., BLACK, style).unwrap();
        let digit = |target| {
            result
                .parts
                .iter()
                .find_map(|part| match part {
                    MathPart::Glyph { ch, at, size, .. } if *ch == target => {
                        assert_eq!(*size, 14.);
                        Some(*at)
                    }
                    _ => None,
                })
                .unwrap()
        };
        (digit('1'), digit('0'))
    };
    let (top, bottom) = layout(MathStyle::Display);
    assert!(top.y > 0. && bottom.y < 0.);
    assert!(top.x > bottom.x);
    let (sup, sub) = layout(MathStyle::Inline);
    assert!(sup.x > top.x && sub.x > bottom.x);
    assert!(sup.y < top.y && sub.y > bottom.y);
}

#[test]
fn the_radicand_height_selects_an_embedded_root_with_room_for_its_bar() {
    use FontId::*;
    use Measurement::Em;
    for (height, expected) in [
        (0.5, MainRegular),
        (0.95, Size1Regular),
        (1.3, Size2Regular),
        (1.9, Size3Regular),
        (2.5, Size4Regular),
    ] {
        let list = draw(Node::Sqrt {
            index: None,
            body: Box::new(Node::Rule {
                width: Em(1.),
                height: Em(height),
                shift: None,
            }),
        });
        let [
            MathDraw::Glyph {
                font, char_code, ..
            },
            MathDraw::Line {
                x,
                y,
                width,
                thickness,
                ..
            },
            MathDraw::Line {
                x: body,
                y: center,
                thickness: h,
                ..
            },
        ] = list.items[..]
        else {
            panic!("missing root or bar")
        };
        assert_eq!((font, char_code), (expected, '√' as u32));
        assert!(font.glyph_bounds(char_code).is_some());
        assert_eq!((x, width, h), (body, 1., height));
        assert!(y + thickness / 2. < center - h / 2.);
        assert!((x + width - list.width).abs() < 1e-9);
    }
}

#[test]
fn nested_fractions_shrink_to_scriptscript_size_and_stop_there() {
    let frac = |numer, denom| Node::GenFrac {
        numer: Box::new(numer),
        denom: Box::new(denom),
        left_delim: None,
        right_delim: None,
        continued: false,
        has_bar_line: true,
        bar_size: None,
    };
    let nodes = [frac(
        frac(frac(frac(ord('1'), ord('2')), ord('3')), ord('4')),
        frac(ord('5'), frac(ord('6'), frac(ord('7'), ord('8')))),
    )];
    for (style, outer) in [(MathStyle::Display, 0.7), (MathStyle::Inline, 0.5)] {
        let list = prepare(&nodes, BLACK, style).unwrap();
        let digits = ['1', '2', '3', '4', '5', '6', '7', '8'].map(|ch| glyph(&list, ch));
        assert!(digits.windows(2).all(|pair| pair[0].1 < pair[1].1));
        assert_eq!(
            digits.map(|(_, _, scale)| scale),
            [0.5, 0.5, 0.5, outer, outer, 0.5, 0.5, 0.5],
        );
    }
}
