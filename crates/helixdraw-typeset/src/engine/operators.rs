use super::*;

// ============================================================================
// Operator layout (TeX Rule 13)
// ============================================================================

const NO_SUCCESSOR: &[&str] = &["\\smallint"];

/// Check if a SupSub's base should use limits (above/below) positioning.
pub(super) fn should_use_op_limits(base: &Node, options: &LayoutOptions) -> bool {
    match base {
        Node::Op {
            limits,
            always_handle_sup_sub,
            ..
        } => {
            *limits
                && (options.style.is_display() || always_handle_sup_sub.unwrap_or(false))
        }
        Node::OperatorName {
            always_handle_sup_sub,
            limits,
            ..
        } => *always_handle_sup_sub && (options.style.is_display() || *limits),
        _ => false,
    }
}

/// Lay out an operator without stacked limits.
pub(super) fn layout_op(
    name: Option<&str>,
    symbol: bool,
    body: Option<&[Node]>,
    _limits: bool,
    suppress_base_shift: bool,
    options: &LayoutOptions,
) -> LayoutBox {
    let (base, _) = build_op_base(name, symbol, body, options);
    if suppress_base_shift {
        return base;
    }
    let shift = compute_op_base_shift(&base, symbol, body.is_some(), options);
    if shift.abs() <= 0.001 {
        return base;
    }
    // The horizontal list aligns all baselines. Move the ink with the box.
    LayoutBox {
        width: base.width,
        height: (base.height - shift).max(0.0),
        depth: (base.depth + shift).max(0.0),
        content: BoxContent::RaiseBox {
            body: Box::new(base),
            shift: -shift,
        },
        color: options.color,
    }
}

/// Build the base glyph/text for an operator.
/// Returns (base_box, slant) where slant is the italic correction.
fn build_op_base(
    name: Option<&str>,
    symbol: bool,
    body: Option<&[Node]>,
    options: &LayoutOptions,
) -> (LayoutBox, f64) {
    if symbol {
        let large =
            options.style.is_display() && !NO_SUCCESSOR.contains(&name.unwrap_or(""));
        let font_id = if large {
            FontId::Size2Regular
        } else {
            FontId::Size1Regular
        };

        let op_name = name.unwrap_or("");
        let ch = resolve_op_char(op_name);
        let char_code = ch as u32;

        let metrics = get_char_metrics(font_id, char_code);
        let (width, height, depth, italic) = match metrics {
            Some(m) => (m.width, m.height, m.depth, m.italic),
            None => (1.0, 0.75, 0.25, 0.0),
        };
        let base = LayoutBox {
            // `LayoutBox::width` is the horizontal ink-safe advance consumed by
            // the native rasterizer. Preserve the font's right italic overhang
            // here while carrying `italic` separately as the limits slant.
            width: width + italic,
            height,
            depth,
            content: BoxContent::Glyph { font_id, char_code },
            color: options.color,
        };

        // \oiint and \oiiint: overlay an ellipse on the integral (∬/∭) like \oint’s circle.
        // resolve_op_char already maps them to ∬/∭; add the circle overlay here.
        if op_name == "\\oiint" || op_name == "\\oiiint" {
            let w = base.width;
            let ellipse_commands = ellipse_overlay_path(w, base.height, base.depth);
            let overlay_box = LayoutBox {
                width: w,
                height: base.height,
                depth: base.depth,
                content: BoxContent::Outline {
                    commands: ellipse_commands,
                    fill: false,
                },
                color: options.color,
            };
            let with_overlay =
                make_hbox(vec![base, LayoutBox::new_kern(-w), overlay_box]);
            return (with_overlay, italic);
        }

        (base, italic)
    } else if let Some(body_nodes) = body {
        let base = layout_expression(body_nodes, options, true);
        (base, 0.0)
    } else {
        let base = layout_op_text(name.unwrap_or(""), options);
        (base, 0.0)
    }
}

/// Render a text operator name like \sin, \cos, \lim.
fn layout_op_text(name: &str, options: &LayoutOptions) -> LayoutBox {
    let text = name.strip_prefix('\\').unwrap_or(name);
    let children = text
        .chars()
        .map(|ch| operator_glyph(Glyph::new(ch), Mode::Math, options))
        .collect();
    make_hbox(children)
}

// Roman names use the plain advance, even for letters with an italic correction.
// Symbols outside the roman face retain their normal math font and metrics.
fn operator_glyph(glyph: Glyph, mode: Mode, options: &LayoutOptions) -> LayoutBox {
    let char_code = glyph.ch as u32;
    let font_id = FontId::MainRegular;
    let Some(m) = get_char_metrics(font_id, char_code) else {
        return layout_symbol(glyph, mode, options);
    };
    LayoutBox {
        width: m.width,
        height: m.height,
        depth: m.depth,
        content: BoxContent::Glyph { font_id, char_code },
        color: options.color,
    }
}

/// Center symbols on the math axis (Rule 13). A custom operator made of a
/// single glyph is a symbol too. Names and longer expressions keep their baseline.
fn compute_op_base_shift(
    base: &LayoutBox,
    symbol: bool,
    custom: bool,
    options: &LayoutOptions,
) -> f64 {
    let single = match &base.content {
        BoxContent::HBox(items) if custom => {
            matches!(items.as_slice(), [child] if matches!(child.content, BoxContent::Glyph { .. }))
        }
        _ => false,
    };
    if symbol || single {
        (base.height - base.depth) / 2.0 - options.metrics().axis_height
    } else {
        0.0
    }
}

/// Resolve an op command name to its Unicode character.
fn resolve_op_char(name: &str) -> char {
    // \oiint and \oiiint: use ∬/∭ as base glyph; circle overlay is drawn in build_op_base
    // (same idea as \oint’s circle, but U+222F/U+2230 often missing in math fonts).
    match name {
        "\\oiint" => return '\u{222C}',  // ∬ (double integral)
        "\\oiiint" => return '\u{222D}', // ∭ (triple integral)
        _ => {}
    }
    if name == "\\smallint" {
        return '∫';
    }
    name.chars().next().unwrap_or('?')
}

/// Lay out an Op with limits above/below (called from SupSub delegation).
pub(super) fn layout_op_with_limits(
    base_node: &Node,
    sup_node: Option<&Node>,
    sub_node: Option<&Node>,
    options: &LayoutOptions,
) -> LayoutBox {
    let (name, symbol, body, suppress_base_shift, is_operator_name) = match base_node {
        Node::Op {
            name,
            symbol,
            body,
            suppress_base_shift,
            ..
        } => (
            name.as_deref(),
            *symbol,
            body.as_deref(),
            suppress_base_shift.unwrap_or(false),
            false,
        ),
        Node::OperatorName { body, .. } => {
            (None, false, Some(body.as_slice()), false, true)
        }
        _ => return layout_supsub(Some(base_node), sup_node, sub_node, options, None),
    };

    let (base_box, slant) = if is_operator_name {
        (
            layout_operatorname(body.expect("operatorname body"), options),
            0.0,
        )
    } else {
        build_op_base(name, symbol, body, options)
    };
    let base_shift = if suppress_base_shift || is_operator_name {
        0.0
    } else {
        compute_op_base_shift(&base_box, symbol, body.is_some(), options)
    };

    layout_op_limits_inner(
        &base_box,
        sup_node,
        sub_node,
        slant,
        base_shift,
        !suppress_base_shift,
        options,
    )
}

/// Assemble an operator with limits above/below (KaTeX's `assembleSupSub`).
fn layout_op_limits_inner(
    base: &LayoutBox,
    sup_node: Option<&Node>,
    sub_node: Option<&Node>,
    slant: f64,
    base_shift: f64,
    include_dom_strut: bool,
    options: &LayoutOptions,
) -> LayoutBox {
    let metrics = options.metrics();
    let sup_style = options.style.superscript();
    let sub_style = options.style.subscript();

    let sup_ratio = sup_style.size_multiplier() / options.style.size_multiplier();
    let sub_ratio = sub_style.size_multiplier() / options.style.size_multiplier();

    let sup_data = sup_node.map(|s| {
        let sup_opts = options.with_style(sup_style);
        let elem = layout_node(s, &sup_opts);
        let kern = metrics
            .big_op_spacing1
            .max(metrics.big_op_spacing3 - elem.depth * sup_ratio);
        (elem, kern)
    });

    let sub_data = sub_node.map(|s| {
        let sub_opts = options.with_style(sub_style);
        let elem = layout_node(s, &sub_opts);
        let kern = metrics
            .big_op_spacing2
            .max(metrics.big_op_spacing4 - elem.height * sub_ratio);
        (elem, kern)
    });

    let sp5 = metrics.big_op_spacing5;
    // KaTeX's ordinary op-limits CSS vlist contributes a two-rule strut
    // outside the visible limit gap. Synthetic `\overset`/`\underset`
    // operators suppress that base/strut path. Keep the box extent separate
    // from `sup_kern`/`sub_kern`: native ink uses the font-derived kern above,
    // while enclosing layout sees the same ascent/depth as the KaTeX DOM.
    let limit_strut = if include_dom_strut {
        2.0 * metrics.default_rule_thickness
    } else {
        0.0
    };

    let (total_height, total_depth, total_width) = match (&sup_data, &sub_data) {
        (Some((sup_elem, sup_kern)), Some((sub_elem, sub_kern))) => {
            // Both sup and sub: VList from bottom
            // [sp5, sub, sub_kern, base, sup_kern, sup, sp5]
            let sup_h = sup_elem.height * sup_ratio;
            let sup_d = sup_elem.depth * sup_ratio;
            let sub_h = sub_elem.height * sub_ratio;
            let sub_d = sub_elem.depth * sub_ratio;

            let bottom = sp5 + sub_h + sub_d + sub_kern + base.depth + base_shift;

            let height =
                bottom + base.height - base_shift + sup_kern + sup_h + sup_d + sp5
                    - (base.height + base.depth);

            let total_h =
                base.height - base_shift + sup_kern + sup_h + sup_d + sp5 + limit_strut;
            let total_d = bottom + limit_strut;

            let w = base
                .width
                .max(sup_elem.width * sup_ratio)
                .max(sub_elem.width * sub_ratio);
            let _ = height; // suppress unused; we use total_h/total_d
            (total_h, total_d, w)
        }
        (None, Some((sub_elem, sub_kern))) => {
            // Sub only: VList from top
            // [sp5, sub, sub_kern, base]
            let sub_h = sub_elem.height * sub_ratio;
            let sub_d = sub_elem.depth * sub_ratio;

            let total_h = base.height - base_shift;
            let total_d =
                base.depth + base_shift + sub_kern + sub_h + sub_d + sp5 + limit_strut;

            let w = base.width.max(sub_elem.width * sub_ratio);
            (total_h, total_d, w)
        }
        (Some((sup_elem, sup_kern)), None) => {
            // Sup only: VList from bottom
            // [base, sup_kern, sup, sp5]
            let sup_h = sup_elem.height * sup_ratio;
            let sup_d = sup_elem.depth * sup_ratio;

            let total_h =
                base.height - base_shift + sup_kern + sup_h + sup_d + sp5 + limit_strut;
            let total_d = base.depth + base_shift;

            let w = base.width.max(sup_elem.width * sup_ratio);
            (total_h, total_d, w)
        }
        (None, None) => {
            return base.clone();
        }
    };

    let sup_kern_val = sup_data.as_ref().map(|(_, k)| *k).unwrap_or(0.0);
    let sub_kern_val = sub_data.as_ref().map(|(_, k)| *k).unwrap_or(0.0);

    LayoutBox {
        width: total_width,
        height: total_height,
        depth: total_depth,
        content: BoxContent::OpLimits {
            base: Box::new(base.clone()),
            sup: sup_data.map(|(elem, _)| Box::new(elem)),
            sub: sub_data.map(|(elem, _)| Box::new(elem)),
            base_shift,
            sup_kern: sup_kern_val,
            sub_kern: sub_kern_val,
            slant,
            sup_scale: sup_ratio,
            sub_scale: sub_ratio,
        },
        color: options.color,
    }
}

/// Lay out \operatorname body as roman text.
pub(super) fn layout_operatorname(body: &[Node], options: &LayoutOptions) -> LayoutBox {
    let children = body
        .iter()
        .map(|node| match node {
            Node::Ord { glyph, mode } => operator_glyph(*glyph, *mode, options),
            _ => layout_node(node, options),
        })
        .collect();
    make_hbox(children)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::tests::ord;

    #[test]
    fn limits_depend_on_the_operator_and_the_current_style() {
        let display = LayoutOptions::default();
        let inline = display.with_style(MathStyle::Text);
        for force in [true, false] {
            let op = Node::Op {
                limits: true,
                always_handle_sup_sub: Some(force),
                suppress_base_shift: None,
                symbol: true,
                name: Some("∑".into()),
                body: None,
            };
            let name = Node::OperatorName {
                body: vec![ord('f')],
                always_handle_sup_sub: true,
                limits: force,
            };
            for base in [&op, &name] {
                assert!(should_use_op_limits(base, &display));
                assert_eq!(should_use_op_limits(base, &inline), force);
            }
        }
        assert!(!should_use_op_limits(&ord('x'), &display));
    }

    #[test]
    fn small_integral_stays_small_in_display_style() {
        let opts = LayoutOptions::default();
        let integral = |name| build_op_base(Some(name), true, None, &opts).0;
        let small = integral(r"\smallint");
        let large = integral("∫");
        assert!(large.height + large.depth > small.height + small.depth);
        assert!(matches!(
            small.content,
            BoxContent::Glyph {
                font_id: FontId::Size1Regular,
                char_code: 0x222b
            }
        ));
    }

    #[test]
    fn the_contour_on_a_multiple_integral_costs_no_advance() {
        for (name, plain) in [(r"\oiint", "∬"), (r"\oiiint", "∭")] {
            let opts = LayoutOptions::default();
            let (ring, slant) = build_op_base(Some(name), true, None, &opts);
            let (base, italic) = build_op_base(Some(plain), true, None, &opts);
            assert_eq!((ring.width, slant), (base.width, italic));
            let BoxContent::HBox(parts) = ring.content else {
                panic!()
            };
            assert_eq!(parts[0].width, -parts[1].width);
            assert!(matches!(
                parts[2].content,
                BoxContent::Outline { fill: false, .. }
            ));
        }
    }

    #[test]
    fn a_named_operator_uses_upright_letters_without_a_leading_backslash() {
        let opts = LayoutOptions::default();
        let op = layout_op_text(r"\sin", &opts);
        let BoxContent::HBox(letters) = op.content else {
            panic!()
        };
        let codes: String = letters
            .iter()
            .map(|c| match c.content {
                BoxContent::Glyph {
                    font_id: FontId::MainRegular,
                    char_code,
                } => char::from_u32(char_code).unwrap(),
                _ => panic!(),
            })
            .collect();
        assert_eq!(codes, "sin");
        let explicit = layout_operatorname(&[ord('s'), ord('i'), ord('n')], &opts);
        assert_eq!(explicit.width, op.width);
    }

    #[test]
    fn an_operator_name_stays_on_the_baseline_even_for_one_letter() {
        let opts = LayoutOptions::default();
        for name in ["A", r"\sin"] {
            let named = layout_op(Some(name), false, None, false, false, &opts);
            let plain = layout_op_text(name, &opts);
            assert!(matches!(named.content, BoxContent::HBox(_)));
            assert_eq!((named.height, named.depth), (plain.height, plain.depth));
        }
        let raised = layout_op(None, false, Some(&[ord('A')]), false, false, &opts);
        let BoxContent::RaiseBox { body, shift } = raised.content else {
            panic!()
        };
        assert!(shift < 0.);
        assert_eq!(raised.width, body.width);
        assert_eq!(
            (raised.height - raised.depth) * 0.5,
            opts.metrics().axis_height
        );
    }

    #[test]
    fn upper_and_lower_limits_contribute_to_independent_dimensions() {
        let opts = LayoutOptions::default();
        let name = Node::OperatorName {
            body: vec![ord('A')],
            limits: true,
            always_handle_sup_sub: true,
        };
        let top = crate::tests::group("12345");
        let bottom = ord('g');
        let set = |sup, sub| layout_op_with_limits(&name, sup, sub, &opts);
        let base = set(None, None);
        let upper = set(Some(&top), None);
        let lower = set(None, Some(&bottom));
        let both = set(Some(&top), Some(&bottom));
        assert_eq!((upper.depth, lower.height), (base.depth, base.height));
        assert!((both.depth - lower.depth).abs() < 1e-10);
        assert_eq!(both.height, upper.height);
        assert_eq!(both.width, upper.width);
        assert!(
            upper.width > base.width
                && upper.height > base.height
                && lower.depth > base.depth
        );
        let BoxContent::OpLimits {
            base_shift,
            sup_kern,
            sub_kern,
            ..
        } = both.content
        else {
            panic!()
        };
        assert_eq!(base_shift, 0.);
        assert!(sup_kern >= opts.metrics().big_op_spacing1);
        assert!(sub_kern >= opts.metrics().big_op_spacing2);
    }

    #[test]
    fn identical_integral_limits_are_offset_by_opposite_half_slants() {
        use helixdraw_ir::MathDraw::Glyph;
        let opts = LayoutOptions::default();
        let integral = Node::Op {
            limits: true,
            always_handle_sup_sub: None,
            suppress_base_shift: Some(false),
            symbol: true,
            name: Some("∫".into()),
            body: None,
        };
        let digit = ord('1');
        let op = layout_op_with_limits(&integral, Some(&digit), Some(&digit), &opts);
        let BoxContent::OpLimits { slant, .. } = op.content else {
            panic!()
        };
        assert!(slant > 0.);
        let list = crate::to_display_list(&op);
        let [
            Glyph { y, .. },
            Glyph {
                x: upper,
                y: top,
                scale: a,
                ..
            },
            Glyph {
                x: lower,
                y: bottom,
                scale: b,
                ..
            },
        ] = list.items[..]
        else {
            panic!()
        };
        assert!(top < y && y < bottom);
        assert_eq!((a, b), (0.7, 0.7));
        assert!((upper - lower - slant).abs() < 1e-9);
    }
}
