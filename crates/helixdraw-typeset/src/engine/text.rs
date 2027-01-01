use super::*;

fn glyph_run_box(
    children: Vec<LayoutBox>,
    color: Color,
    inter_glyph_kern: f64,
) -> LayoutBox {
    let inter_glyph_kern = if inter_glyph_kern > 0.0 {
        inter_glyph_kern
    } else {
        0.0
    };
    let gap_count = children.len().saturating_sub(1);
    let width = children.iter().map(|child| child.width).sum::<f64>()
        + gap_count as f64 * inter_glyph_kern;
    let height = children
        .iter()
        .map(|child| child.height)
        .fold(0.0_f64, f64::max);
    let depth = children
        .iter()
        .map(|child| child.depth)
        .fold(0.0_f64, f64::max);
    let mut x = 0.0;
    let glyph_count = children.len();
    let glyphs = children
        .into_iter()
        .enumerate()
        .map(|(index, child)| {
            let BoxContent::Glyph { font_id, char_code } = child.content else {
                unreachable!("glyph_run_box only accepts glyph boxes");
            };
            let glyph = RunGlyph {
                x,
                font_id,
                char_code,
            };
            x += child.width;
            if index + 1 < glyph_count {
                x += inter_glyph_kern;
            }
            glyph
        })
        .collect();

    LayoutBox {
        width,
        height,
        depth,
        content: BoxContent::GlyphRun { glyphs },
        color,
    }
}

/// Coalesce adjacent glyphs into internal text runs while retaining structural
/// boxes (accents, inline math, spacing commands, fallback images) as run
/// boundaries.
fn make_text_runs(
    children: Vec<LayoutBox>,
    color: Color,
    inter_glyph_kern: f64,
) -> LayoutBox {
    let inter_glyph_kern = if inter_glyph_kern > 0.0 {
        inter_glyph_kern
    } else {
        0.0
    };
    let mut output = Vec::new();
    let mut pending_glyphs = Vec::new();
    let mut has_previous_child = false;

    let flush = |pending: &mut Vec<LayoutBox>, output: &mut Vec<LayoutBox>| {
        if !pending.is_empty() {
            output.push(glyph_run_box(
                std::mem::take(pending),
                color,
                inter_glyph_kern,
            ));
        }
    };

    for child in children {
        if matches!(child.content, BoxContent::Glyph { .. }) && child.color == color {
            if pending_glyphs.is_empty() && has_previous_child && inter_glyph_kern > 0.0
            {
                output.push(LayoutBox::new_kern(inter_glyph_kern));
            }
            pending_glyphs.push(child);
        } else {
            flush(&mut pending_glyphs, &mut output);
            if has_previous_child && inter_glyph_kern > 0.0 {
                output.push(LayoutBox::new_kern(inter_glyph_kern));
            }
            output.push(child);
        }
        has_previous_child = true;
    }
    flush(&mut pending_glyphs, &mut output);
    make_hbox(output)
}

/// Layout \pmb — poor man's bold via CSS-style text shadow.
/// Preserves the existing two-layer horizontal placement.
pub(super) fn layout_pmb(body: &[Node], options: &LayoutOptions) -> LayoutBox {
    let base = layout_expression(body, options, true);
    let (w, h, d) = (base.width, base.height, base.depth);
    // Preserve the public owned tree and the existing layer positions. Only
    // layout the body once; the input work budget bounds cloning.
    let shadow = base.clone();
    let offset = 0.02;
    let hbox = make_hbox(vec![
        LayoutBox::new_kern(offset),
        shadow,
        LayoutBox::new_kern(-w - offset),
        base,
    ]);
    LayoutBox {
        width: w,
        height: h,
        depth: d,
        content: hbox.content,
        color: options.color,
    }
}

pub(super) fn layout_with_font(
    node: &Node,
    font_id: FontId,
    options: &LayoutOptions,
) -> LayoutBox {
    match node {
        Node::OrdGroup { body, .. } => {
            let children = body
                .iter()
                .map(|node| layout_with_font(node, font_id, options))
                .collect();
            make_text_runs(children, options.color, options.inter_glyph_kern_em)
        }
        Node::SupSub { base, sup, sub, .. } => {
            if let Some(base_node) = base.as_deref()
                && should_use_op_limits(base_node, options)
            {
                return layout_op_with_limits(
                    base_node,
                    sup.as_deref(),
                    sub.as_deref(),
                    options,
                );
            }
            layout_supsub(
                base.as_deref(),
                sup.as_deref(),
                sub.as_deref(),
                options,
                Some(font_id),
            )
        }
        Node::Enclose { label, body, .. } if label == "\\slashed" => {
            layout_slashed(body, options, Some(font_id))
        }
        Node::Enclose { label, body, .. } if label == "\\centernot" => {
            layout_centernot(body, options, Some(font_id))
        }
        Node::Ord { glyph, mode } | Node::Atom { glyph, mode, .. } => {
            if let Some(fitted) =
                layout_symbol_from_render_spec(*glyph, *mode, options, Some(font_id))
            {
                return fitted;
            }
            let ch = glyph.ch;
            let char_code = ch as u32;
            // A Unicode mathematical letter carries its own face inside a styled run.
            let (font_id, metric_cp) =
                font_and_metric_for_mathematical_alphanumeric(char_code)
                    .unwrap_or((font_id, char_code));
            if let Some(m) = get_char_metrics(font_id, metric_cp) {
                LayoutBox {
                    // Text mode: no italic correction (it's a typographic hint for math sub/sup).
                    width: math_glyph_advance_em(&m, *mode),
                    height: m.height,
                    depth: m.depth,
                    content: BoxContent::Glyph { font_id, char_code },
                    color: options.color,
                }
            } else {
                // Glyph not in requested font — fall back to default math rendering
                layout_node(node, options)
            }
        }
        _ => layout_node(node, options),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::tests::{group, ord};

    #[test]
    fn simulated_bold_offsets_only_the_shadow_and_preserves_advance() {
        let opts = LayoutOptions::default();
        let body = [ord('z')];
        let base = layout_expression(&body, &opts, true);
        let result = layout_pmb(&body, &opts);
        assert_eq!(
            (result.width, result.height, result.depth),
            (base.width, base.height, base.depth)
        );
        let BoxContent::HBox(parts) = result.content else {
            panic!()
        };
        assert_eq!(parts[0].width, 0.02);
        assert!((parts[0].width + parts[1].width + parts[2].width).abs() < 1e-9);
        assert_eq!(parts[3].width, base.width);
    }

    #[test]
    fn tracking_occurs_once_per_gap_even_on_either_side_of_a_color_change() {
        let opts = LayoutOptions::default();
        let letter = layout_node(&ord('x'), &opts);
        let red = Color::rgb(1., 0., 0.);
        let run = make_text_runs(
            vec![
                letter.clone(),
                letter.clone(),
                letter.clone().with_color(red),
                letter.clone(),
            ],
            opts.color,
            0.1,
        );
        assert!((run.width - 4. * letter.width - 0.3).abs() < 1e-9);
        let BoxContent::HBox(parts) = run.content else {
            panic!()
        };
        assert_eq!(parts.len(), 5);
        let BoxContent::GlyphRun { glyphs } = &parts[0].content else {
            panic!()
        };
        assert_eq!(glyphs.len(), 2);
        assert_eq!((glyphs[0].x, glyphs[1].x), (0., letter.width + 0.1));
        assert_eq!(parts[2].color, red);
        assert_eq!((parts[1].width, parts[3].width), (0.1, 0.1));
    }

    #[test]
    fn mathematical_unicode_overrides_the_surrounding_font_in_a_run() {
        let result = layout_with_font(
            &group("a𝐛x"),
            FontId::MainRegular,
            &LayoutOptions::default(),
        );
        let BoxContent::HBox(parts) = result.content else {
            panic!()
        };
        let BoxContent::GlyphRun { glyphs } = &parts[0].content else {
            panic!()
        };
        let fonts: Vec<_> = glyphs.iter().map(|g| g.font_id).collect();
        assert_eq!(
            fonts,
            [FontId::MainRegular, FontId::MainBold, FontId::MainRegular]
        );
        assert_eq!(glyphs[1].char_code, '𝐛' as u32);
    }

    #[test]
    fn a_short_mid_outline_splits_a_run_without_changing_its_height() {
        let opts = LayoutOptions::default();
        let middle = Node::Atom {
            family: AtomFamily::Rel,
            mode: Mode::Math,
            glyph: Glyph {
                ch: '∣',
                variant: Variant::ShortMid,
            },
        };
        let run = Node::OrdGroup {
            body: vec![ord('a'), middle, ord('b')],
        };
        let result = layout_with_font(&run, FontId::MainRegular, &opts);
        let BoxContent::HBox(parts) = result.content else {
            panic!()
        };
        let [left, bar, right] = parts.as_slice() else {
            panic!("short bar merged into the text")
        };
        assert!(
            matches!(left.content, BoxContent::GlyphRun { .. })
                && matches!(right.content, BoxContent::GlyphRun { .. })
        );
        assert!(matches!(
            bar.content,
            BoxContent::Outline { fill: true, .. }
        ));
        assert!((bar.height + bar.depth - 0.675).abs() < 1e-9);
    }

    #[test]
    fn font_selection_reaches_side_scripts_but_keeps_large_operator_limits() {
        let opts = LayoutOptions::default();
        let scripted = |base| Node::SupSub {
            base: Some(Box::new(base)),
            sup: Some(Box::new(ord('2'))),
            sub: Some(Box::new(ord('i'))),
        };
        let letter = layout_with_font(&scripted(ord('x')), FontId::MainBold, &opts);
        let BoxContent::SupSub { base, sup, sub, .. } = letter.content else {
            panic!()
        };
        for part in [base, sup.unwrap(), sub.unwrap()] {
            assert!(matches!(
                part.content,
                BoxContent::Glyph {
                    font_id: FontId::MainBold,
                    ..
                }
            ));
        }
        let op = Node::Op {
            limits: true,
            always_handle_sup_sub: None,
            suppress_base_shift: None,
            symbol: true,
            name: Some("∑".into()),
            body: None,
        };
        let sum = layout_with_font(&scripted(op), FontId::MainBold, &opts);
        let BoxContent::OpLimits { base, sup, sub, .. } = sum.content else {
            panic!()
        };
        assert!(matches!(
            base.content,
            BoxContent::Glyph {
                font_id: FontId::Size2Regular,
                ..
            }
        ));
        assert!(sup.is_some() && sub.is_some());
    }

    #[test]
    fn a_font_on_a_negation_changes_the_body_but_preserves_the_overlay() {
        use helixdraw_ir::MathDraw;
        let opts = LayoutOptions::default();
        for (label, body) in [(r"\slashed", 'D'), (r"\centernot", '=')] {
            let node = Node::Enclose {
                label: label.into(),
                body: Box::new(ord(body)),
            };
            let glyphs = |layout: LayoutBox| {
                let list = crate::to_display_list(&layout);
                let [
                    MathDraw::Glyph {
                        font, char_code, ..
                    },
                    MathDraw::Glyph { font: inner, .. },
                ] = list.items[..]
                else {
                    panic!()
                };
                ((font, char_code), inner)
            };
            let plain = glyphs(layout_node(&node, &opts));
            let bold = glyphs(layout_with_font(&node, FontId::MainBold, &opts));
            assert_eq!(bold.0, plain.0);
            assert_ne!(bold.1, plain.1);
            assert_eq!(bold.1, FontId::MainBold);
        }
    }

    #[test]
    fn only_math_mode_adds_the_italic_correction_in_an_explicit_face() {
        let id = FontId::MathItalic;
        let metrics = get_char_metrics(id, 'V' as u32).unwrap();
        assert!(metrics.italic > 0.);
        let place = |mode| {
            let node = Node::Ord {
                glyph: Glyph::new('V'),
                mode,
            };
            layout_with_font(&node, id, &LayoutOptions::default())
        };
        let text = place(Mode::Text);
        let math = place(Mode::Math);
        assert_eq!(text.width, metrics.width);
        assert_eq!(math.width, metrics.width + metrics.italic);
        assert_eq!((text.height, text.depth), (math.height, math.depth));
    }
}
