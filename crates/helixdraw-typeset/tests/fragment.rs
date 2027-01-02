//! Resolve and position text and math without HXS or a TeX parser.
use helixdraw_ir::{
    Item, MathStyle, Rgba,
    font::{Cut, Face, Font},
    layout::{Align, table::Column},
};
use helixdraw_typeset::{
    fragment::{Baseline, Options, Part, TableRow, typeset},
    node::{Glyph, Mode, Node},
    prepare,
};

fn options() -> Options<'static> {
    Options {
        font: Font::builtin(),
        face: Face::Mono,
        cut: Cut::Plain,
        size: 10.,
        color: Rgba::rgb(0., 0., 0.),
        width: None,
        align: Align::Left,
    }
}

fn formula(style: MathStyle) -> Part<'static> {
    Part::Math {
        source: "unparsed label",
        style,
        body: vec![Node::Ord {
            glyph: Glyph::new('x'),
            mode: Mode::Math,
        }],
    }
}

#[test]
fn a_single_formula_and_a_mixed_line_use_the_same_prepared_glyphs() {
    for style in [MathStyle::Display, MathStyle::Inline] {
        let formula = formula(style);
        let Part::Math { body, .. } = &formula else {
            unreachable!()
        };
        let expected = prepare(body, options().color, style).unwrap();
        let bare = typeset(std::slice::from_ref(&formula), options()).unwrap();
        let width = bare.measure().width;
        let mixed = typeset(&[Part::Text("A "), formula], options()).unwrap();
        assert_eq!(mixed.measure().width, 12. + width);
        for (block, offset) in [(bare, 0.), (mixed, 12.)] {
            let row = block.into_row();
            let (
                Item::Math {
                    latex,
                    parts,
                    pos,
                    style: actual,
                    ..
                },
                _,
            ) = row.items.last().unwrap()
            else {
                panic!()
            };
            assert_eq!(latex, "unparsed label");
            assert_eq!(*actual, style);
            assert_eq!((pos.x, pos.y), (offset, 0.));
            assert_eq!(format!("{parts:?}"), format!("{expected:?}"));
        }
    }
}

#[test]
fn a_formula_uses_the_drawing_font_for_missing_wide_glyphs() {
    use helixdraw_ir::{
        MathDraw,
        font::math::{FontId, font_data},
    };

    // Use a real non-square fallback glyph without relying on installed fonts.
    let font = Font::from_bytes(font_data("AMS-Regular").unwrap()).unwrap();
    let advance = font.advance('✓');
    assert!(advance > 0. && advance < 1.);
    let formula = Part::Math {
        source: "✓✓",
        style: MathStyle::Inline,
        body: vec![
            Node::Ord {
                glyph: Glyph::new('✓'),
                mode: Mode::Text
            };
            2
        ],
    };
    let block = typeset(
        &[formula],
        Options {
            font: &font,
            ..options()
        },
    )
    .unwrap();
    assert!((block.measure().width - 20. * advance).abs() < 1e-5);
    let row = block.into_row();
    let Item::Math { parts, .. } = &row.items[0].0 else {
        panic!()
    };
    let MathDraw::Glyph {
        x,
        font: FontId::CjkRegular,
        ..
    } = parts.items[1]
    else {
        panic!()
    };
    assert!((x - f64::from(advance)).abs() < 1e-6);
    let [_, bottom, _, top] = FontId::AmsRegular.glyph_bounds('✓' as u32).unwrap();
    assert!((parts.height - top).abs() < 1e-6);
    assert!((parts.depth - (-bottom).max(0.)).abs() < 1e-6);
}

#[test]
fn a_missing_formula_glyph_is_reported_before_building_a_drawing() {
    for (ch, mode) in [
        ('汉', Mode::Text),
        ('汉', Mode::Math),
        ('𠀀', Mode::Text),
        ('。', Mode::Text),
    ] {
        let formula = || Part::Math {
            source: "label",
            style: MathStyle::Display,
            body: vec![Node::Ord {
                glyph: Glyph::new(ch),
                mode,
            }],
        };
        for parts in [
            vec![formula()],
            vec![Part::Text("A"), Part::Mbox(vec![formula()])],
        ] {
            let err = typeset(&parts, options()).err().unwrap();
            assert!(
                err.contains(ch) && err.contains(&format!("U+{:04X}", ch as u32)),
                "{err}"
            );
        }
    }
}

#[test]
fn word_and_formula_are_one_unit_until_an_explicit_break() {
    let mut opts = options();
    opts.width = Some(12.);
    let one = [Part::Text("ab"), formula(MathStyle::Inline)];
    assert!(typeset(&one, opts).err().unwrap().contains("needs"));
    let separated = [Part::Text("ab "), formula(MathStyle::Inline)];
    let placed = typeset(&separated, opts).unwrap().into_row();
    let (Item::Math { pos, .. }, _) = &placed.items[1] else {
        panic!()
    };
    assert_eq!((pos.x, pos.y), (0., -12.));
}

#[test]
fn table_alignment_and_rules_do_not_need_an_environment_name() {
    let table = Part::Tabular {
        columns: vec![
            Column::Rule { dashed: false },
            Column::Cell {
                anchor: helixdraw_ir::Anchor::Center,
                before: None,
                after: None,
            },
        ],
        rows: vec![
            TableRow {
                cells: vec![vec![Part::Text("A")]],
                gap: 0.,
            },
            TableRow {
                cells: vec![vec![formula(MathStyle::Inline)]],
                gap: 0.,
            },
        ],
        rules: &[1, 0, 1],
        baseline: Baseline::Top,
    };
    let result = typeset(&[table], options()).unwrap();
    assert_eq!(result.measure().width, 18.);
    let row = result.into_row();
    assert!(matches!(&row.items[0].0,Item::Text {pos,..} if pos.y == 0.));
    assert!(matches!(&row.items[1].0,Item::Math {pos,..} if pos.y < 0.));
    assert!(
        row.items[2..]
            .iter()
            .all(|(i, _)| matches!(i, Item::Line { .. }))
    );
    assert_eq!(row.items.len(), 6);
}

#[test]
fn invalid_public_table_shapes_return_errors() {
    for rules in [&[][..], &[0, 0], &[0, 0, 0]] {
        let table = Part::Tabular {
            columns: vec![Column::Cell {
                anchor: helixdraw_ir::Anchor::Center,
                before: None,
                after: None,
            }],
            rows: vec![TableRow {
                cells: vec![vec![], vec![]],
                gap: 0.,
            }],
            rules,
            baseline: Baseline::Center,
        };
        assert!(typeset(&[table], options()).is_err());
    }
}

#[test]
fn callers_cannot_bypass_depth_and_work_limits_with_hand_built_parts() {
    let mut body = vec![Part::Text("x")];
    for _ in 0..32 {
        body = vec![Part::Mbox(body)];
    }
    assert!(typeset(&body, options()).is_ok());
    let err = typeset(&[Part::Mbox(body)], options()).err().unwrap();
    assert!(err.contains("nesting"), "{err}");
    let too_many = (0..65_537).map(|_| Part::Text("")).collect::<Vec<_>>();
    assert!(typeset(&too_many, options()).is_err());
    let cells = (0..65_537).map(|_| Vec::new()).collect::<Vec<_>>();
    let table = Part::Tabular {
        columns: vec![
            Column::Cell {
                anchor: helixdraw_ir::Anchor::Center,
                before: None,
                after: None,
            };
            cells.len()
        ],
        rows: vec![TableRow { cells, gap: 0. }],
        rules: &[0, 0],
        baseline: Baseline::Center,
    };
    assert!(typeset(&[table], options()).is_err());
}

#[test]
fn invalid_dimensions_and_unsupported_rules_are_rejected_before_placement() {
    for n in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.] {
        let text = [Part::Text("A")];
        assert!(
            typeset(
                &text,
                Options {
                    size: n,
                    ..options()
                }
            )
            .is_err()
        );
        assert!(
            typeset(
                &text,
                Options {
                    width: Some(n),
                    ..options()
                }
            )
            .is_err()
        );
        let box_ = Part::Parbox {
            baseline: Baseline::Top,
            width: n,
            body: vec![Part::Text("A")],
        };
        assert!(typeset(&[box_], options()).is_err());
    }
    for n in [f32::NAN, f32::MAX, -f32::MAX] {
        assert!(
            typeset(
                &[Part::Text("A"), Part::Break(n), Part::Text("B")],
                options()
            )
            .is_err()
        );
    }
    for (gap, dashed) in [(f32::MAX, false), (f32::NAN, false), (0., true)] {
        let table = Part::Tabular {
            columns: vec![
                Column::Rule { dashed },
                Column::Cell {
                    anchor: helixdraw_ir::Anchor::Center,
                    before: None,
                    after: None,
                },
            ],
            rows: vec![TableRow {
                cells: vec![vec![Part::Text("A")]],
                gap,
            }],
            rules: &[0, 0],
            baseline: Baseline::Top,
        };
        assert!(typeset(&[table], options()).is_err());
    }
}

fn words(row: &helixdraw_ir::layout::MeasuredRow) -> Vec<(&str, f32, f32)> {
    row.items
        .iter()
        .filter_map(|(item, _)| match item {
            Item::Text { text, pos, .. } => Some((text.as_str(), pos.x, pos.y)),
            _ => None,
        })
        .collect()
}

#[test]
fn justification_stretches_only_wrapped_lines_and_honors_the_final_break() {
    let opt = Options {
        width: Some(24.),
        align: Align::Justify,
        ..options()
    };
    let row = typeset(
        &[Part::Text("a b c"), Part::Break(0.5), Part::Text("d e")],
        opt,
    )
    .unwrap()
    .into_row();
    assert_eq!(
        words(&row),
        [
            ("a", 0., 0.),
            ("b", 18., 0.),
            ("c", 0., -12.),
            ("d e", 0., -29.)
        ]
    );
    for (align, start) in [(Align::Center, 9.), (Align::Right, 18.)] {
        let row = typeset(
            &[Part::Text("x"), Part::Paragraph, Part::Text("y")],
            Options { align, ..opt },
        )
        .unwrap()
        .into_row();
        assert_eq!(words(&row), [("x", start, 0.), ("y", start, -12.)]);
    }
}

#[test]
fn nonbreaking_spaces_and_mboxes_are_indivisible_in_a_narrow_column() {
    let opt = Options {
        width: Some(16.),
        ..options()
    };
    for part in [Part::Text("a\u{a0}b"), Part::Mbox(vec![Part::Text("a b")])] {
        let err = typeset(&[part], opt).err().unwrap();
        assert!(err.contains("18.00") && err.contains("16.00"), "{err}");
    }
    let plain = typeset(&[Part::Text(" a  b ")], opt).unwrap().into_row();
    assert_eq!(words(&plain), [("a", 0., 0.), ("b", 0., -12.)]);
    let box_ = typeset(
        &[Part::Mbox(vec![Part::Text("a ")]), Part::Text("b")],
        options(),
    )
    .unwrap()
    .into_row();
    assert_eq!(words(&box_), [("a", 0., 0.), ("b", 12., 0.)]);
    for part in [
        Part::Paragraph,
        Part::Break(0.),
        Part::List {
            numbered: false,
            items: vec![],
        },
    ] {
        assert!(
            typeset(&[Part::Mbox(vec![part])], options())
                .err()
                .unwrap()
                .contains("text box")
        );
    }
    assert!(
        typeset(&[Part::Break(1.)], options())
            .err()
            .unwrap()
            .contains("no line")
    );
}

#[test]
fn paragraph_baselines_and_scoped_fonts_survive_insertion_into_a_host_row() {
    use helixdraw_typeset::fragment::FontChange;
    for baseline in [Baseline::Top, Baseline::Center, Baseline::Bottom] {
        let inner = [Part::Parbox {
            baseline,
            width: 2.,
            body: vec![
                Part::Styled(FontChange::Bold, vec![Part::Text("aa ")]),
                Part::Text("bb"),
            ],
        }];
        let block = typeset(&inner, options()).unwrap();
        let m = block.measure();
        let mut row = helixdraw_ir::layout::MeasuredRow::default();
        block.append_to(&mut row, 8., 5., true);
        let placed = words(&row);
        assert_eq!(placed.len(), 2);
        assert_eq!((placed[0].1, placed[1].1), (8., 8.));
        assert!((placed[0].2 - placed[1].2 - 12.).abs() < 1e-5);
        match baseline {
            Baseline::Top => assert_eq!(placed[0].2, 5.),
            Baseline::Bottom => assert_eq!(placed[1].2, 5.),
            Baseline::Center => assert!((m.half - 2.5).abs() < 1e-5),
        }
        assert!(matches!(row.items[0].0, Item::Text { cut: Cut::Bold, .. }));
        assert!(matches!(
            row.items[1].0,
            Item::Text {
                cut: Cut::Plain,
                text_length: Some(12.),
                ..
            }
        ));
    }
}

fn numbered(items: Vec<Vec<Part<'static>>>) -> Part<'static> {
    Part::List {
        numbered: true,
        items,
    }
}

#[test]
fn nested_lists_restart_their_counters_and_align_the_body_after_the_label() {
    let inner = numbered(vec![vec![Part::Text("one")], vec![Part::Text("two")]]);
    let outer = numbered(vec![
        vec![inner],
        vec![numbered(vec![vec![Part::Text("next")]])],
    ]);
    let row = typeset(&[outer], options()).unwrap().into_row();
    let placed = words(&row);
    assert_eq!(
        placed.iter().map(|w| w.0).collect::<Vec<_>>(),
        ["1.", "(a)", "one", "(b)", "two", "2.", "(a)", "next"]
    );
    assert_eq!((placed[0].2, placed[1].2, placed[2].2), (0., 0., 0.));
    assert_eq!((placed[2].1, placed[4].1, placed[7].1), (50., 50., 50.));
    assert_eq!((placed[4].2, placed[5].2, placed[7].2), (-12., -24., -24.));
}

#[test]
fn four_numbering_levels_are_available_and_overflow_is_diagnosed() {
    let nested = |levels| {
        (0..levels).fold(Part::Text("end"), |part, _| numbered(vec![vec![part]]))
    };
    let row = typeset(&[nested(4)], options()).unwrap().into_row();
    assert_eq!(
        words(&row).iter().map(|w| w.0).collect::<Vec<_>>(),
        ["1.", "(a)", "i.", "A.", "end"]
    );
    let alpha = |len| {
        numbered(vec![vec![numbered(
            (0..len).map(|_| vec![Part::Text("x")]).collect(),
        )]])
    };
    let row = typeset(&[alpha(26)], options()).unwrap().into_row();
    assert!(words(&row).iter().any(|w| w.0 == "(z)"));
    for (invalid, expected) in [
        (nested(5), "four nested"),
        (alpha(27), "26 items"),
        (numbered(vec![vec![]]), "expected content"),
    ] {
        let err = typeset(&[invalid], options()).err().unwrap();
        assert!(err.contains(expected), "{err}");
    }
    let underflow = Options {
        width: Some(25.),
        ..options()
    };
    assert!(
        typeset(&[nested(1)], underflow)
            .err()
            .unwrap()
            .contains("indentation")
    );
}

#[test]
fn bullets_and_a_formula_share_the_table_cell_and_move_with_its_baseline() {
    let col = Column::Cell {
        anchor: helixdraw_ir::Anchor::West,
        before: None,
        after: None,
    };
    let make = |baseline| Part::Tabular {
        columns: vec![col, Column::Rule { dashed: false }, col],
        rows: vec![
            TableRow {
                cells: vec![vec![Part::Text("A")], vec![formula(MathStyle::Inline)]],
                gap: 0.25,
            },
            TableRow {
                cells: vec![vec![Part::List {
                    numbered: false,
                    items: vec![vec![Part::Text("B"), formula(MathStyle::Inline)]],
                }]],
                gap: 0.,
            },
        ],
        rules: &[1, 1, 1],
        baseline,
    };
    for baseline in [Baseline::Top, Baseline::Center, Baseline::Bottom] {
        let b = typeset(&[make(baseline)], options()).unwrap();
        assert!(!b.is_formula());
        let half = b.measure().half;
        let row = b.into_row();
        let lines = words(&row);
        assert_eq!(lines.len(), 2);
        match baseline {
            Baseline::Top => assert_eq!(lines[0].2, 0.),
            Baseline::Bottom => assert_eq!(lines[1].2, 0.),
            Baseline::Center => assert!((half - 2.5).abs() < 1e-5),
        }
        let (Item::Circle { center, r, .. }, None) = &row.items[2] else {
            panic!()
        };
        assert_eq!(*r, 1.5);
        assert!(center.x < lines[1].1 && center.y > lines[1].2);
        let (Item::Math { pos, .. }, _) = &row.items[4] else {
            panic!()
        };
        assert_eq!(pos.y, lines[1].2);
        assert_eq!(pos.x, lines[1].1 + 6.);
    }
}

#[test]
fn a_bare_formula_loses_its_native_anchor_when_placed_in_a_column() {
    let parts = [formula(MathStyle::Inline)];
    let bare = typeset(&parts, options()).unwrap();
    let placed = typeset(
        &parts,
        Options {
            width: Some(30.),
            align: Align::Right,
            ..options()
        },
    )
    .unwrap();
    assert!(bare.is_formula() && !placed.is_formula());
    let row = placed.into_row();
    let Item::Math { pos, .. } = row.items[0].0 else {
        panic!()
    };
    assert!((pos.x + bare.measure().width - 30.).abs() < 1e-5);
}

#[test]
fn invalid_column_padding_cannot_disappear_when_the_last_cell_has_no_rule() {
    for (before, after) in [
        (None, Some(f64::NAN)),
        (Some(f64::INFINITY), None),
        (None, Some(f64::NEG_INFINITY)),
    ] {
        let table = Part::Tabular {
            columns: vec![Column::Cell {
                anchor: helixdraw_ir::Anchor::West,
                before,
                after,
            }],
            rows: vec![TableRow {
                cells: vec![vec![Part::Text("X")]],
                gap: 0.,
            }],
            rules: &[0, 0],
            baseline: Baseline::Top,
        };
        let result = typeset(&[table], options());
        assert_eq!(
            result.err().as_deref(),
            Some("Expected finite table column spacing")
        );
    }
}

#[test]
fn a_long_run_wraps_only_below_its_exact_width() {
    let text = "a b c ".repeat(1000);
    let prose = text.trim_end();
    for face in [Face::Mono, Face::Serif, Face::Ui] {
        let opt = Options {
            face,
            size: 12.,
            ..options()
        };
        let width = face.width(opt.font, opt.cut, prose, opt.size);
        let wrap = |limit| {
            typeset(
                &[Part::Text(prose)],
                Options {
                    width: Some(limit),
                    ..opt
                },
            )
            .unwrap()
            .into_row()
        };
        let fits = wrap(width);
        assert!(words(&fits) == [(prose, 0., 0.)], "{face:?}");
        let narrow = wrap(width - 1.);
        let runs = words(&narrow);
        assert_eq!(runs.len(), 2);
        assert!(runs[0].0 == prose.strip_suffix(" c").unwrap(), "{face:?}");
        assert_eq!(runs[1].0, "c");
        assert!(runs[1].2 < runs[0].2);
    }
}

#[test]
fn a_long_run_advances_the_following_formula_by_the_full_measured_width() {
    let prose = "a b c ".repeat(1000);
    for (face, size) in [(Face::Mono, 12.), (Face::Serif, 17.), (Face::Ui, 12.)] {
        let opt = Options {
            face,
            size,
            ..options()
        };
        let width = face.width(opt.font, opt.cut, &prose, size);
        let row = typeset(&[Part::Text(&prose), formula(MathStyle::Inline)], opt)
            .unwrap()
            .into_row();
        let [(Item::Text { text, .. }, _), (Item::Math { pos, .. }, _)] =
            row.items.as_slice()
        else {
            panic!("expected text and formula")
        };
        // The final space advances the formula without extending the text run.
        assert!(text == prose.trim_end(), "{face:?}");
        assert_eq!(pos.x, width, "{face:?}");
        assert_eq!(pos.y, 0.);
    }
}

#[test]
fn justification_keeps_the_right_edge_after_thousands_of_spaces() {
    let mut text = "a b c ".repeat(1000);
    let opt = Options {
        size: 12.,
        align: Align::Justify,
        ..options()
    };
    let width = opt.face.width(opt.font, opt.cut, text.trim_end(), opt.size) + 4.;
    text.push_str("last");
    let row = typeset(
        &[Part::Text(&text)],
        Options {
            width: Some(width),
            ..opt
        },
    )
    .unwrap()
    .into_row();
    let runs = words(&row);
    assert_eq!(runs.len(), 3001);
    let last = opt.face.width(opt.font, opt.cut, "c", opt.size);
    assert_eq!(runs[2999], ("c", width - last, 0.));
    assert_eq!(runs[3000].0, "last");
    assert_eq!(runs[3000].1, 0.);
    assert!(runs[3000].2 < 0.);
}

#[test]
fn table_padding_uses_pixels_and_row_gaps_use_em() {
    for size in [10., 20.] {
        let layout = |gap| {
            let table = Part::Tabular {
                columns: vec![Column::Cell {
                    anchor: helixdraw_ir::Anchor::West,
                    before: Some(2.),
                    after: Some(3.),
                }],
                rows: vec![
                    TableRow {
                        cells: vec![vec![Part::Text("A")]],
                        gap,
                    },
                    TableRow {
                        cells: vec![vec![Part::Text("BB")]],
                        gap: 0.,
                    },
                ],
                rules: &[0, 0, 0],
                baseline: Baseline::Top,
            };
            let block = typeset(&[table], Options { size, ..options() }).unwrap();
            assert_eq!(block.measure().width, 2. + 1.2 * size + 3.);
            let row = block.into_row();
            let labels = words(&row);
            assert_eq!(labels[0], ("A", 2., 0.));
            assert_eq!(labels[1].1, 2.);
            labels[1].2
        };
        assert!((layout(0.) - layout(0.5) - 0.5 * size).abs() < 1e-4);
    }
}
