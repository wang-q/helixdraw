//! Build a box tree in em units, including TeX atom spacing.
mod accents;
mod array;
mod decorations;
mod delimiters;
mod operators;
mod scripts;
mod symbols;
mod text;

use accents::{
    direct_glyph_italic, ellipse_overlay_path, first_glyph_italic, layout_accent,
    layout_horiz_brace, layout_imageof_origof, layout_xarrow,
};
use array::layout_array;
use decorations::{
    layout_centernot, layout_enclose, layout_overline, layout_slashed, layout_underline,
};
use delimiters::{
    genfrac_delim_target_height, layout_delim_sizing, layout_left_right,
    make_corresponds_symbol, make_measured_by_symbol, make_shortmid_box,
    make_stretchy_delim,
};
use operators::{
    layout_op, layout_op_with_limits, layout_operatorname, should_use_op_limits,
};
use scripts::{layout_fraction, layout_radical, layout_supsub};
use symbols::{layout_symbol, layout_symbol_from_render_spec, math_glyph_advance_em};
use text::{layout_pmb, layout_with_font};

use crate::metrics::{get_char_metrics, get_global_metrics};
use crate::node::{
    AtomFamily, Glyph, Measurement, Mode, Node, Overlap, StyleStr, Variant,
};
use crate::types::Color;
use crate::types::PathCommand;
use crate::types::math_style::MathStyle;
use helixdraw_ir::font::math::{FontId, font_and_metric_for_mathematical_alphanumeric};

use crate::hbox::make_hbox;
use crate::layout_box::{
    BoxContent, LayoutBox, PlacedBox, PlacedRule, RunGlyph, VBoxChild, VBoxChildKind,
};
use crate::layout_options::LayoutOptions as PublicLayoutOptions;
use crate::scoped_options::{DrawingGlyphs, ScopedOptions as LayoutOptions};

use crate::spacing::{MathClass, atom_spacing, mu_to_em};
use crate::stacked_delim::make_stacked_delim_if_needed;

/// TeX `\nulldelimiterspace` = 1.2pt = 0.12em (at 10pt design size).
/// KaTeX wraps every `\frac` / `\atop` in mopen+mclose nulldelimiter spans of this width.
const NULL_DELIMITER_SPACE: f64 = 0.12;

fn style_str_to_math_style(style: &StyleStr) -> MathStyle {
    match style {
        StyleStr::Display => MathStyle::Display,
        StyleStr::Text => MathStyle::Text,
        StyleStr::Script => MathStyle::Script,
        StyleStr::Scriptscript => MathStyle::ScriptScript,
    }
}

#[cfg(test)]
pub fn layout(nodes: &[Node], options: &PublicLayoutOptions) -> LayoutBox {
    layout_with_font_source(nodes, options, None)
}

pub(super) fn layout_with_font_source<'a>(
    nodes: &[Node],
    options: &PublicLayoutOptions,
    drawing: Option<&'a DrawingGlyphs<'a>>,
) -> LayoutBox {
    layout_expression(nodes, &LayoutOptions::new(options.clone(), drawing), true)
}

/// KaTeX `binLeftCanceller` / `binRightCanceller` (TeXbook p.442–446, Rules 5–6).
/// Binary operators become ordinary in certain contexts so spacing matches TeX/KaTeX.
fn apply_bin_cancellation(raw: &[Option<MathClass>]) -> Vec<Option<MathClass>> {
    use MathClass::*;
    // Spaces and explicit kerns have no class. Look through them on both sides.
    let mut eff = raw.to_vec();
    let mut atoms = raw
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.map(|c| (i, c)))
        .peekable();
    let mut prev = None;
    while let Some((i, current)) = atoms.next() {
        if current == Bin {
            let next = atoms.peek().map(|&(_, c)| c);
            if matches!(prev, None | Some(Bin | Open | Rel | Op | Punct))
                || matches!(next, None | Some(Rel | Close | Punct))
            {
                eff[i] = Some(Ord);
            }
        }
        prev = Some(current);
    }
    eff
}

/// KaTeX HTML: `\middle` delimiters are built with class `delimsizing`, which
/// `getTypeOfDomTree` does not map to a math atom type, so **no** implicit
/// table glue is inserted next to them (buildHTML.js). Spacing must match that or
/// `\frac` (Inner) gains spurious 3mu on each side of every `\middle\vert`.
fn node_is_middle_fence(node: &Node) -> bool {
    matches!(node, Node::Middle { .. })
}

/// Lay out an expression (list of nodes) as a horizontal sequence with spacing.
fn layout_expression(
    nodes: &[Node],
    options: &LayoutOptions,
    is_real_group: bool,
) -> LayoutBox {
    if nodes.is_empty() {
        return LayoutBox::new_empty();
    }

    // Check for line breaks (\\) — split into rows stacked in a VBox
    let has_cr = nodes.iter().any(|n| matches!(n, Node::Cr { .. }));
    if has_cr {
        return layout_multiline(nodes, options, is_real_group);
    }

    let raw_classes: Vec<Option<MathClass>> =
        nodes.iter().map(node_math_class).collect();
    let eff_classes = apply_bin_cancellation(&raw_classes);

    let mut children = Vec::new();
    let mut prev_class: Option<MathClass> = None;
    // Index of the last node that contributed `prev_class` (for `\middle` glue suppression).
    let mut prev_class_node_idx: Option<usize> = None;

    for (i, node) in nodes.iter().enumerate() {
        let lbox = layout_node(node, options);
        let cur_class = eff_classes.get(i).copied().flatten();

        if is_real_group && let (Some(prev), Some(cur)) = (prev_class, cur_class) {
            let prev_middle =
                prev_class_node_idx.is_some_and(|j| node_is_middle_fence(&nodes[j]));
            let cur_middle = node_is_middle_fence(node);
            let mu = if prev_middle || cur_middle {
                0.0
            } else {
                atom_spacing(prev, cur, options.style.is_tight())
            };
            let mu = if let Some(cap) = options.align_relation_spacing {
                if prev == MathClass::Rel || cur == MathClass::Rel {
                    mu.min(cap)
                } else {
                    mu
                }
            } else {
                mu
            };
            if mu > 0.0 {
                let em = mu_to_em(mu, options.metrics().quad);
                children.push(LayoutBox::new_kern(em));
            }
        }

        if cur_class.is_some() {
            prev_class = cur_class;
            prev_class_node_idx = Some(i);
        }

        children.push(lbox);
    }

    make_hbox(children)
}

/// Layout an expression containing line-break nodes (\\) as a VBox.
fn layout_multiline(
    nodes: &[Node],
    options: &LayoutOptions,
    is_real_group: bool,
) -> LayoutBox {
    use crate::layout_box::BoxContent;
    let metrics = options.metrics();
    let pt = 1.0 / metrics.pt_per_em;
    let baselineskip = 12.0 * pt; // standard TeX baselineskip
    let lineskip = 1.0 * pt; // minimum gap between lines

    let mut start = 0;
    let mut extra = 0.;
    let mut total_width = 0.0_f64;
    let mut h = 0.;
    let mut d = 0.;
    let mut vchildren = Vec::new();
    let breaks = nodes.iter().enumerate().filter_map(|(i, node)| match node {
        Node::Cr { size } => Some((i, size.as_ref())),
        _ => None,
    });
    for (end, size) in breaks.chain(std::iter::once((nodes.len(), None))) {
        let row = layout_expression(&nodes[start..end], options, is_real_group);
        total_width = total_width.max(row.width);
        if start > 0 {
            let gap = (baselineskip - d - row.height).max(lineskip) + extra;
            vchildren.push(VBoxChild {
                kind: VBoxChildKind::Kern(gap),
                shift: 0.0,
            });
            h += gap + d;
        }
        h += row.height;
        d = row.depth;
        vchildren.push(VBoxChild {
            kind: VBoxChildKind::Box(Box::new(row)),
            shift: 0.0,
        });
        start = end + 1;
        extra = size.map_or(0., |m| measurement_to_em(m, options));
    }

    LayoutBox {
        width: total_width,
        height: h,
        depth: d,
        content: BoxContent::VBox(vchildren),
        color: options.color,
    }
}

/// Lay out a single Node.
fn layout_node(node: &Node, options: &LayoutOptions) -> LayoutBox {
    match node {
        Node::Ord { glyph, mode }
        | Node::Atom { glyph, mode, .. }
        | Node::OpToken { glyph, mode } => layout_symbol(*glyph, *mode, options),

        Node::OrdGroup { body, .. } => layout_expression(body, options, true),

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
                None,
            )
        }

        Node::GenFrac {
            numer,
            denom,
            has_bar_line,
            bar_size,
            left_delim,
            right_delim,
            continued,
            ..
        } => {
            let bar_thickness = if *has_bar_line {
                bar_size
                    .as_ref()
                    .map(|m| measurement_to_em(m, options))
                    .unwrap_or(options.metrics().default_rule_thickness)
            } else {
                0.0
            };
            let frac = layout_fraction(numer, denom, bar_thickness, *continued, options);

            let has_left = left_delim
                .as_ref()
                .is_some_and(|d| !d.is_empty() && d != ".");
            let has_right = right_delim
                .as_ref()
                .is_some_and(|d| !d.is_empty() && d != ".");

            if has_left || has_right {
                let total_h = genfrac_delim_target_height(options);
                let left_d = left_delim.as_deref().unwrap_or(".");
                let right_d = right_delim.as_deref().unwrap_or(".");
                let left_box = make_stretchy_delim(left_d, total_h, options);
                let right_box = make_stretchy_delim(right_d, total_h, options);

                let width = left_box.width + frac.width + right_box.width;
                let height = frac.height.max(left_box.height).max(right_box.height);
                let depth = frac.depth.max(left_box.depth).max(right_box.depth);

                LayoutBox {
                    width,
                    height,
                    depth,
                    content: BoxContent::LeftRight {
                        left: Box::new(left_box),
                        right: Box::new(right_box),
                        inner: Box::new(frac),
                    },
                    color: options.color,
                }
            } else {
                let right_nds = if *continued {
                    0.0
                } else {
                    NULL_DELIMITER_SPACE
                };
                make_hbox(vec![
                    LayoutBox::new_kern(NULL_DELIMITER_SPACE),
                    frac,
                    LayoutBox::new_kern(right_nds),
                ])
            }
        }

        Node::Sqrt { body, index, .. } => {
            layout_radical(body, index.as_deref(), options)
        }

        Node::Op {
            name,
            symbol,
            body,
            limits,
            suppress_base_shift,
            ..
        } => layout_op(
            name.as_deref(),
            *symbol,
            body.as_deref(),
            *limits,
            suppress_base_shift.unwrap_or(false),
            options,
        ),

        Node::OperatorName { body, .. } => layout_operatorname(body, options),

        Node::Space => LayoutBox::new_kern(
            get_char_metrics(FontId::MainRegular, 160)
                .map(|m| m.width)
                .unwrap_or(0.25),
        ),

        Node::Kern { dimension, .. } => {
            let em = measurement_to_em(dimension, options);
            LayoutBox::new_kern(em)
        }

        Node::Styling { style, body, .. } => {
            let new_style = style_str_to_math_style(style);
            let ratio = new_style.size_multiplier() / options.style.size_multiplier();
            let new_opts = options.with_style(new_style);
            let inner = layout_expression(body, &new_opts, true);
            if (ratio - 1.0).abs() < 0.001 {
                inner
            } else {
                LayoutBox {
                    width: inner.width * ratio,
                    height: inner.height * ratio,
                    depth: inner.depth * ratio,
                    content: BoxContent::Scaled {
                        body: Box::new(inner),
                        child_scale: ratio,
                    },
                    color: options.color,
                }
            }
        }

        Node::Accent {
            label,
            mark,
            base,
            is_stretchy,
            is_shifty,
            ..
        } => {
            // Some text accents (e.g. \c cedilla) place the mark below
            let is_below = matches!(label.as_str(), "\\c");
            layout_accent(
                label,
                *mark,
                base,
                is_stretchy.unwrap_or(false),
                is_shifty.unwrap_or(false),
                is_below,
                options,
            )
        }

        Node::AccentUnder {
            label,
            mark,
            base,
            is_stretchy,
            ..
        } => layout_accent(
            label,
            *mark,
            base,
            is_stretchy.unwrap_or(false),
            false,
            true,
            options,
        ),

        Node::LeftRight {
            body, left, right, ..
        } => layout_left_right(body, left, right, options),

        Node::DelimSizing { size, delim, .. } => {
            layout_delim_sizing(*size, delim, options)
        }

        Node::Array {
            body,
            cols,
            arraystretch,
            add_jot,
            row_gaps,
            hlines_before_row,
            col_separation_type,
            hskip_before_and_after,
            ..
        } => layout_array(
            body,
            cols.as_deref(),
            *arraystretch,
            add_jot.unwrap_or(false),
            row_gaps,
            hlines_before_row,
            col_separation_type.as_deref(),
            hskip_before_and_after.unwrap_or(false),
            options,
        ),

        Node::Font { font, body } => match font {
            Some(face) => layout_with_font(body, *face, options),
            None => layout_node(body, options),
        },

        Node::Overline { body, .. } => layout_overline(body, options),
        Node::Underline { body, .. } => layout_underline(body, options),

        Node::Rule {
            width: w,
            height: h,
            shift,
            ..
        } => {
            let width = measurement_to_em(w, options);
            let ink_h = measurement_to_em(h, options);
            let raise = shift
                .as_ref()
                .map(|s| measurement_to_em(s, options))
                .unwrap_or(0.0);
            let box_height = (raise + ink_h).max(0.0);
            let box_depth = (-raise).max(0.0);
            LayoutBox::new_rule(width, box_height, box_depth, ink_h, raise)
                .with_color(options.color)
        }

        Node::Phantom { body, .. } => {
            let inner = layout_expression(body, options, true);
            LayoutBox {
                width: inner.width,
                height: inner.height,
                depth: inner.depth,
                content: BoxContent::Empty,
                color: Color::rgb(0., 0., 0.),
            }
        }

        Node::VPhantom { body, .. } => {
            let inner = layout_node(body, options);
            LayoutBox {
                width: 0.0,
                height: inner.height,
                depth: inner.depth,
                content: BoxContent::Empty,
                color: Color::rgb(0., 0., 0.),
            }
        }

        Node::Smash {
            body,
            smash_height,
            smash_depth,
            ..
        } => {
            let mut inner = layout_node(body, options);
            if *smash_height {
                inner.height = 0.0;
            }
            if *smash_depth {
                inner.depth = 0.0;
            }
            inner
        }

        Node::Middle { delim, .. } => {
            match options.leftright_delim_height {
                Some(h) => make_stretchy_delim(delim, h, options),
                None => {
                    // First pass inside \left...\right: reserve width but don't affect inner height.
                    let placeholder = make_stretchy_delim(delim, 1.0, options);
                    LayoutBox {
                        width: placeholder.width,
                        height: 0.0,
                        depth: 0.0,
                        content: BoxContent::Empty,
                        color: options.color,
                    }
                }
            }
        }

        Node::MClass { body, .. } => layout_expression(body, options, true),

        Node::MathChoice {
            display,
            text,
            script,
            scriptscript,
            ..
        } => {
            let branch = match options.style {
                MathStyle::Display | MathStyle::DisplayCramped => display,
                MathStyle::Text | MathStyle::TextCramped => text,
                MathStyle::Script | MathStyle::ScriptCramped => script,
                MathStyle::ScriptScript | MathStyle::ScriptScriptCramped => scriptscript,
            };
            layout_expression(branch, options, true)
        }

        Node::Lap {
            alignment, body, ..
        } => {
            let inner = layout_node(body, options);
            let shift = match alignment {
                Overlap::Left => -inner.width,
                Overlap::Center => -inner.width / 2.0,
                Overlap::Right => 0.0,
            };
            let mut children = Vec::new();
            if shift != 0.0 {
                children.push(LayoutBox::new_kern(shift));
            }
            let h = inner.height;
            let d = inner.depth;
            children.push(inner);
            LayoutBox {
                width: 0.0,
                height: h,
                depth: d,
                content: BoxContent::HBox(children),
                color: options.color,
            }
        }

        Node::HorizBrace {
            base,
            is_over,
            label,
            ..
        } => layout_horiz_brace(base, *is_over, label, options),

        Node::XArrow { kind, body, below } => {
            layout_xarrow(*kind, body, below.as_deref(), options)
        }

        Node::Pmb { body, .. } => layout_pmb(body, options),

        Node::Enclose { label, body, .. } => layout_enclose(label, body, options),

        Node::VCenter { body, .. } => {
            // Vertically center on the math axis
            let inner = layout_node(body, options);
            let axis = options.metrics().axis_height;
            let total = inner.height + inner.depth;
            let height = total / 2.0 + axis;
            let depth = total - height;
            LayoutBox {
                width: inner.width,
                height,
                depth,
                color: inner.color,
                content: BoxContent::RaiseBox {
                    shift: height - inner.height,
                    body: Box::new(inner),
                },
            }
        }

        // These markers carry no ink. Groups consume them before layout.
        Node::Internal { .. } | Node::Cr { .. } => LayoutBox::new_empty(),
    }
}

fn measurement_to_em(m: &Measurement, options: &LayoutOptions) -> f64 {
    let metrics = options.metrics();
    match *m {
        Measurement::Em(n) => n,
        Measurement::Ex(n) => n * metrics.x_height,
        Measurement::Mu(n) => n * metrics.css_em_per_mu(),
        Measurement::Pt(n) => n / metrics.pt_per_em,
    }
}

// ============================================================================
// Math class determination
// ============================================================================

/// Determine the math class of a Node for spacing purposes.
fn node_math_class(node: &Node) -> Option<MathClass> {
    // SupSub and HTML wrappers can form input-controlled chains.  Walk them
    // explicitly so spacing classification does not consume one call frame per node.
    let mut pending = vec![node];
    while let Some(current) = pending.pop() {
        match current {
            Node::Ord { .. } => {
                return Some(MathClass::Ord);
            }
            Node::Atom { family, .. } => {
                return Some(family_to_math_class(*family));
            }
            Node::OpToken { .. } | Node::Op { .. } | Node::OperatorName { .. } => {
                return Some(MathClass::Op);
            }
            Node::OrdGroup { .. } => return Some(MathClass::Ord),
            // KaTeX genfrac.js: with delimiters (e.g. \binom) → mord; without
            // (e.g. \frac) → minner.
            Node::GenFrac {
                left_delim,
                right_delim,
                ..
            } => {
                let has_delim = left_delim
                    .as_ref()
                    .is_some_and(|d| !d.is_empty() && d != ".")
                    || right_delim
                        .as_ref()
                        .is_some_and(|d| !d.is_empty() && d != ".");
                return Some(if has_delim {
                    MathClass::Ord
                } else {
                    MathClass::Inner
                });
            }
            Node::Sqrt { .. } => return Some(MathClass::Ord),
            Node::SupSub { base, .. } => {
                if let Some(base) = base {
                    pending.push(base);
                }
            }
            Node::MClass { mclass, .. } | Node::Pmb { mclass, .. } => {
                return Some(mclass_str_to_math_class(mclass));
            }
            Node::Space | Node::Kern { .. } | Node::Lap { .. } | Node::Internal {} => {}
            Node::LeftRight { .. } => return Some(MathClass::Inner),
            // \xrightarrow arrows are relations for TeX spacing.
            Node::XArrow { .. } => {
                return Some(MathClass::Rel);
            }
            Node::DelimSizing { mclass, .. } => {
                return Some(mclass_str_to_math_class(mclass));
            }
            Node::Middle { .. } => return Some(MathClass::Ord),
            Node::Enclose { label, .. } if label == "\\centernot" => {
                return Some(MathClass::Rel);
            }
            _ => return Some(MathClass::Ord),
        }
    }
    None
}

fn mclass_str_to_math_class(mclass: &str) -> MathClass {
    match mclass {
        "mord" => MathClass::Ord,
        "mop" => MathClass::Op,
        "mbin" => MathClass::Bin,
        "mrel" => MathClass::Rel,
        "mopen" => MathClass::Open,
        "mclose" => MathClass::Close,
        "mpunct" => MathClass::Punct,
        "minner" => MathClass::Inner,
        _ => MathClass::Ord,
    }
}

/// Check if a Node is a single character box (affects sup/sub positioning).
/// KaTeX `getBaseElem` (`utils.js`): unwrap `ordgroup` / `color` with a single child, and `font`.
/// Used for TeX "character box" checks in superscript Rule 18a (`supsub.js`).
fn get_base_elem(node: &Node) -> &Node {
    let mut current = node;
    loop {
        current = match current {
            Node::OrdGroup { body, .. } if body.len() == 1 => &body[0],
            Node::Font { body, .. } => body,
            _ => return current,
        };
    }
}

fn is_character_box(node: &Node) -> bool {
    matches!(get_base_elem(node), Node::Ord { .. } | Node::Atom { .. })
}

fn family_to_math_class(family: AtomFamily) -> MathClass {
    match family {
        AtomFamily::Bin => MathClass::Bin,
        AtomFamily::Rel => MathClass::Rel,
        AtomFamily::Open => MathClass::Open,
        AtomFamily::Close => MathClass::Close,
        AtomFamily::Punct => MathClass::Punct,
        AtomFamily::Inner => MathClass::Inner,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::tests::{group, ord};

    #[test]
    fn binary_operators_become_ordinary_at_group_edges_and_next_to_relations() {
        use MathClass::*;
        for left in [Op, Bin, Open, Rel, Punct] {
            let classes =
                apply_bin_cancellation(&[Some(Ord), Some(left), Some(Bin), Some(Ord)]);
            assert_eq!(classes[2], Some(Ord), "{left:?}");
        }
        for right in [Rel, Close, Punct] {
            let classes = apply_bin_cancellation(&[Some(Ord), Some(Bin), Some(right)]);
            assert_eq!(classes[1], Some(Ord));
        }
        assert_eq!(
            apply_bin_cancellation(&[Some(Bin), Some(Ord), Some(Bin)]),
            [Some(Ord); 3]
        );
    }

    #[test]
    fn explicit_spacing_does_not_change_the_class_of_a_binary_operator() {
        use MathClass::*;
        assert_eq!(
            apply_bin_cancellation(&[Some(Ord), None, Some(Bin), None, Some(Ord)]),
            [Some(Ord), None, Some(Bin), None, Some(Ord)]
        );
        assert_eq!(
            apply_bin_cancellation(&[Some(Ord), None, Some(Bin), None, Some(Close)])[2],
            Some(Ord)
        );
    }

    #[test]
    fn a_line_break_applies_its_extra_skip_only_to_the_following_row() {
        let opts = LayoutOptions::default();
        let rows = layout_expression(
            &[
                group("xy"),
                Node::Cr {
                    size: Some(Measurement::Pt(3.)),
                },
                ord('a'),
                Node::Cr { size: None },
                ord('b'),
            ],
            &opts,
            true,
        );
        let first = layout_node(&group("xy"), &opts);
        assert_eq!(rows.width, first.width);
        assert!((rows.height - first.height - 2.7).abs() < 1e-9, "{rows:?}");
        let BoxContent::VBox(children) = rows.content else {
            panic!()
        };
        assert_eq!(children.len(), 5);
    }

    #[test]
    fn math_choice_selects_by_size_even_when_cramped() {
        use MathStyle::*;
        let choice = Node::MathChoice {
            display: vec![group("1111")],
            text: vec![group("111")],
            script: vec![group("11")],
            scriptscript: vec![ord('1')],
        };
        for (style, count) in [
            (DisplayCramped, 4.),
            (TextCramped, 3.),
            (ScriptCramped, 2.),
            (ScriptScriptCramped, 1.),
        ] {
            let opts = LayoutOptions::default().with_style(style);
            assert_eq!(
                layout_node(&choice, &opts).width,
                count * layout_node(&ord('1'), &opts).width
            );
        }
    }

    #[test]
    fn an_explicit_math_class_survives_attaching_a_script() {
        use MathClass::*;
        for (tag, class) in [
            ("mord", Ord),
            ("mop", Op),
            ("mbin", Bin),
            ("mrel", Rel),
            ("mopen", Open),
            ("mclose", Close),
            ("mpunct", Punct),
            ("minner", Inner),
        ] {
            let base = Node::MClass {
                mclass: tag.into(),
                body: vec![ord('x')],
            };
            let node = Node::SupSub {
                base: Some(Box::new(base)),
                sup: Some(Box::new(ord('1'))),
                sub: None,
            };
            assert_eq!(node_math_class(&node), Some(class));
        }
    }

    #[test]
    fn relative_lengths_use_the_current_style_and_preserve_negative_kerns() {
        use Measurement::*;
        for style in [MathStyle::Text, MathStyle::Script] {
            let opts = LayoutOptions::default().with_style(style);
            assert_eq!(measurement_to_em(&Em(-0.5), &opts), -0.5);
            assert_eq!(measurement_to_em(&Ex(1.), &opts), opts.metrics().x_height);
            assert!(
                (measurement_to_em(&Mu(18.), &opts) - opts.metrics().quad).abs() < 1e-9
            );
            assert_eq!(measurement_to_em(&Pt(5.), &opts), 0.5);
        }
    }

    #[test]
    fn a_nonprinting_internal_node_cannot_turn_a_unary_sign_into_a_binary_one() {
        let sign = Node::Atom {
            mode: Mode::Math,
            family: AtomFamily::Bin,
            glyph: Glyph::new('−'),
        };
        let opts = LayoutOptions::default();
        let plain = layout_expression(&[sign.clone(), ord('1')], &opts, true);
        let relaxed =
            layout_expression(&[Node::Internal {}, sign, ord('1')], &opts, true);
        assert_eq!(plain.width, relaxed.width);
        assert_eq!(node_math_class(&Node::Internal {}), None);
    }

    #[test]
    fn alignment_caps_only_the_gaps_next_to_relations() {
        use AtomFamily::*;
        let atom = |family, ch| Node::Atom {
            family,
            glyph: Glyph::new(ch),
            mode: Mode::Math,
        };
        let nodes = [
            atom(Open, '('),
            ord('1'),
            atom(Bin, '+'),
            ord('2'),
            atom(Close, ')'),
            atom(Rel, '='),
            ord('3'),
            atom(Punct, ','),
            atom(Inner, 'x'),
        ];
        let width = |cap| {
            layout(
                &nodes,
                &PublicLayoutOptions {
                    align_relation_spacing: cap,
                    ..Default::default()
                },
            )
            .width
        };
        // Two 4mu binary gaps and one 3mu punctuation gap remain at a zero cap.
        let ink: f64 = nodes
            .iter()
            .map(|node| layout_node(node, &LayoutOptions::default()).width)
            .sum();
        assert!((width(Some(0.)) - ink - 11. / 18.).abs() < 1e-8);
        assert!((width(None) - width(Some(1.)) - 8. / 18.).abs() < 1e-8);
        assert_eq!(width(Some(10.)), width(None));
    }

    #[test]
    fn explicit_classes_and_fixed_fences_preserve_the_body_and_set_its_spacing() {
        for (tag, class) in [
            ("mopen", MathClass::Open),
            ("mclose", MathClass::Close),
            ("mrel", MathClass::Rel),
        ] {
            let delim = Node::DelimSizing {
                size: 1,
                delim: "|".into(),
                mclass: tag.into(),
            };
            let wrapper = Node::MClass {
                mclass: tag.into(),
                body: vec![delim.clone()],
            };
            let opts = LayoutOptions::default();
            assert_eq!(node_math_class(&delim), Some(class));
            assert_eq!(node_math_class(&wrapper), Some(class));
            assert_eq!(
                layout_node(&delim, &opts).width,
                layout_node(&wrapper, &opts).width
            );
        }
    }

    #[test]
    fn a_single_fraction_fence_changes_the_atom_class_and_replaces_null_padding() {
        let fraction = |continued, left: &str, right: &str| Node::GenFrac {
            numer: Box::new(ord('1')),
            denom: Box::new(ord('2')),
            left_delim: Some(left.into()),
            right_delim: Some(right.into()),
            continued,
            has_bar_line: true,
            bar_size: Some(Measurement::Pt(0.7)),
        };
        let opts = LayoutOptions::default();
        let plain = fraction(false, ".", "");
        assert_eq!(node_math_class(&plain), Some(MathClass::Inner));
        let width = layout_node(&plain, &opts).width;
        let continued = layout_node(&fraction(true, "", "."), &opts);
        assert!((width - continued.width - 0.12).abs() < 1e-9);
        for (l, r) in [("(", "."), (".", ")")] {
            let node = fraction(false, l, r);
            assert_eq!(node_math_class(&node), Some(MathClass::Ord));
            let boxed = layout_node(&node, &opts);
            let BoxContent::LeftRight { left, inner, right } = boxed.content else {
                panic!()
            };
            assert_eq!(left.width > 0., l == "(");
            assert_eq!(right.width > 0., r == ")");
            assert!((inner.width + 0.24 - width).abs() < 1e-9);
            assert_eq!(boxed.width, left.width + inner.width + right.width);
        }
    }

    #[test]
    fn single_letter_script_placement_looks_through_groups_and_font_selection() {
        use crate::tests::{group, ord};
        let font = |body| Node::Font {
            font: Some(FontId::MainBold),
            body: Box::new(body),
        };
        let single = Node::OrdGroup {
            body: vec![font(group("x"))],
        };
        assert!(is_character_box(&single));
        assert!(!is_character_box(&font(group("xy"))));
        let script = |base| {
            let node = Node::SupSub {
                base: Some(Box::new(base)),
                sup: Some(Box::new(ord('2'))),
                sub: None,
            };
            let b = layout_node(&node, &LayoutOptions::default());
            let BoxContent::SupSub { sup_shift, .. } = b.content else {
                panic!()
            };
            sup_shift
        };
        assert_eq!(script(single), script(font(ord('x'))));
    }
}
