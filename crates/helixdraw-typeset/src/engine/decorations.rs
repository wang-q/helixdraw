use super::*;

pub(super) fn layout_enclose(
    label: &str,
    body: &Node,
    options: &LayoutOptions,
) -> LayoutBox {
    if label == "\\slashed" {
        return layout_slashed(body, options, None);
    }

    if label == "\\centernot" {
        return layout_centernot(body, options, None);
    }

    // \phase: angle mark (diagonal line) below the body with underline
    if label == "\\phase" {
        return layout_phase(body, options);
    }

    // \angl: actuarial angle — arc/roof above the body (KaTeX actuarialangle-style)
    if label == "\\angl" {
        return layout_angl(body, options);
    }

    layout_cancel(label, body, options)
}

/// Centered relation negation, following centernot.sty v1.4.
/// The zero-advance \not glyph is designed to overlay `=`. Shift it by
/// half the difference between the argument and equals-sign widths, keeping
/// its baseline and the argument's advance unchanged (including narrow bodies).
pub(super) fn layout_centernot(
    body: &Node,
    options: &LayoutOptions,
    body_font: Option<FontId>,
) -> LayoutBox {
    let inner = match body_font {
        Some(font_id) => layout_with_font(body, font_id, options),
        None => layout_node(body, options),
    };
    let overlay = layout_symbol(Glyph::new('\u{E020}'), Mode::Math, options);
    let equals = layout_symbol(Glyph::new('='), Mode::Math, options);
    let overlay_x = (inner.width - equals.width) / 2.0;
    let overlay_end = overlay_x + overlay.width;
    LayoutBox {
        width: inner.width,
        height: inner.height.max(overlay.height),
        depth: inner.depth.max(overlay.depth),
        content: BoxContent::HBox(vec![
            LayoutBox::new_kern(overlay_x),
            overlay,
            LayoutBox::new_kern(-overlay_end),
            inner,
        ]),
        color: options.color,
    }
}

/// Feynman slash notation, following carlisle/slashed.sty v0.01.
/// Both glyph boxes are centered in the larger width; their vertical centers
/// coincide. The package's built-in optical corrections are argument-specific.
pub(super) fn layout_slashed(
    body: &Node,
    options: &LayoutOptions,
    body_font: Option<FontId>,
) -> LayoutBox {
    let token = match body {
        Node::OrdGroup { body, .. } if body.len() == 1 => &body[0],
        _ => body,
    };
    let (slash, dx, dy) = match token {
        Node::Ord { glyph, .. } => match glyph.ch {
            'D' => ('/', 0.08, 0.0),
            'A' | '∂' => ('/', 0.1, 0.0),
            'k' => ('/', 0.0, -0.05),
            'f' => ('\u{E020}', -0.6, 0.0),
            _ => ('/', 0.0, 0.0),
        },
        _ => ('/', 0.0, 0.0),
    };
    let inner = match body_font {
        Some(font_id) => layout_with_font(body, font_id, options),
        None => layout_node(body, options),
    };
    // The slash keeps its math font even when a font command wraps the body.
    let overlay = layout_symbol(Glyph::new(slash), Mode::Math, options);
    // LaTeX's \not has zero advance; keep the glyph box unchanged for rendering.
    let overlay_advance = if slash == '\u{E020}' {
        0.0
    } else {
        overlay.width
    };
    let width = inner.width.max(overlay_advance);
    // The implementation in slashed.sty uses slash height + depth for dy
    // (despite the older prose comment describing a width-relative shift).
    let shift = (inner.height - inner.depth - overlay.height + overlay.depth) / 2.0
        + dy * (overlay.height + overlay.depth);
    let height = inner.height.max(overlay.height + shift);
    let depth = inner.depth.max(overlay.depth - shift);
    let overlay_x = (width - overlay_advance) / 2.0 + dx * inner.width;
    let inner_x = (width - inner.width) / 2.0;
    let overlay_end = overlay_x + overlay.width;
    let raised = LayoutBox {
        width: overlay.width,
        height: overlay.height + shift,
        depth: overlay.depth - shift,
        content: BoxContent::RaiseBox {
            body: Box::new(overlay),
            shift,
        },
        color: options.color,
    };
    LayoutBox {
        width,
        height,
        depth,
        content: BoxContent::HBox(vec![
            LayoutBox::new_kern(overlay_x),
            raised,
            LayoutBox::new_kern(inner_x - overlay_end),
            inner,
        ]),
        color: options.color,
    }
}

/// Returns true if the layout node is a single character box (atom / mathord / textord),
/// mirroring KaTeX's `isCharacterBox` + `getBaseElem` logic.
fn is_single_char_body(node: &Node) -> bool {
    use crate::node::Node as PN;
    match node {
        // Unwrap single-element ord-groups and styling nodes.
        PN::OrdGroup { body, .. } if body.len() == 1 => is_single_char_body(&body[0]),
        PN::Styling { body, .. } if body.len() == 1 => is_single_char_body(&body[0]),
        // Bare character nodes.
        PN::Atom { .. } | PN::Ord { .. } => true,
        _ => false,
    }
}

/// Layout \cancel, \bcancel, \xcancel — body with strike-through line(s) overlay.
///
/// Matches KaTeX `enclose.ts` + `stretchy.ts` geometry:
///   • single char  → v_pad = 0.2em, h_pad = 0   (line corner-to-corner of w × (h+d+0.4) box)
///   • multi char   → v_pad = 0,     h_pad = 0.2em (cancel-pad: line extends 0.2em each side)
fn layout_cancel(label: &str, body: &Node, options: &LayoutOptions) -> LayoutBox {
    use crate::layout_box::BoxContent;
    let inner = layout_node(body, options);
    let w = inner.width.max(0.01);
    let h = inner.height;
    let d = inner.depth;

    // KaTeX cancel padding: single character gets vertical extension, multi-char gets horizontal.
    let single = is_single_char_body(body);
    let (v_pad, h_pad) = if single { (0.2, 0.0) } else { (0.0, 0.2) };

    // Path coordinates: y=0 at baseline, y<0 above (height), y>0 below (depth).
    // \cancel  = "/" diagonal: bottom-left → top-right
    // \bcancel = "\" diagonal: top-left → bottom-right
    let commands: Vec<PathCommand> = match label {
        "\\cancel" => vec![
            PathCommand::MoveTo {
                x: -h_pad,
                y: d + v_pad,
            }, // bottom-left
            PathCommand::LineTo {
                x: w + h_pad,
                y: -h - v_pad,
            }, // top-right
        ],
        "\\bcancel" => vec![
            PathCommand::MoveTo {
                x: -h_pad,
                y: -h - v_pad,
            }, // top-left
            PathCommand::LineTo {
                x: w + h_pad,
                y: d + v_pad,
            }, // bottom-right
        ],
        "\\xcancel" => vec![
            PathCommand::MoveTo {
                x: -h_pad,
                y: d + v_pad,
            },
            PathCommand::LineTo {
                x: w + h_pad,
                y: -h - v_pad,
            },
            PathCommand::MoveTo {
                x: -h_pad,
                y: -h - v_pad,
            },
            PathCommand::LineTo {
                x: w + h_pad,
                y: d + v_pad,
            },
        ],
        _ => vec![],
    };

    // The stroke extends past both edges without advancing the body.
    let line_h = h + v_pad;
    let line_d = d + v_pad;
    let line_box = LayoutBox {
        width: 0.0,
        height: line_h,
        depth: line_d,
        content: BoxContent::Outline {
            commands,
            fill: false,
        },
        color: options.color,
    };

    LayoutBox {
        width: w,
        height: h,
        depth: d,
        content: BoxContent::HBox(vec![line_box, inner]),
        color: options.color,
    }
}

/// Build the diagonal phase mark and its underline from the body height.
fn layout_phase(body: &Node, options: &LayoutOptions) -> LayoutBox {
    use crate::layout_box::BoxContent;
    let metrics = options.metrics();
    let inner = layout_node(body, options);
    // KaTeX: lineWeight = 0.6pt, clearance = 0.35ex; angleHeight = inner.h + inner.d + both
    let line_weight = 0.6_f64 / metrics.pt_per_em;
    let clearance = 0.35_f64 * metrics.x_height;
    let angle_height = inner.height + inner.depth + line_weight + clearance;
    let left_pad = angle_height / 2.0 + line_weight;
    let width = inner.width + left_pad;

    // KaTeX phasePath measures both axes in thousandths of an em,
    // adjusted to fit the body. Only the underline stretches horizontally.
    let design_height = (1000. * angle_height).floor().max(80.);
    let scale = angle_height / design_height;
    let right_x = (400_000. * scale).min(width);
    let bottom_y = inner.depth + line_weight + clearance;
    let y = |v| bottom_y - (design_height - v) * scale;
    let x_peak = design_height / 2.;
    let commands = vec![
        PathCommand::MoveTo {
            x: right_x,
            y: bottom_y,
        },
        PathCommand::LineTo {
            x: 0.0,
            y: bottom_y,
        },
        PathCommand::LineTo {
            x: x_peak * scale,
            y: y(0.0),
        },
        PathCommand::LineTo {
            x: (x_peak + 65.0) * scale,
            y: y(45.0),
        },
        PathCommand::LineTo {
            x: 145.0 * scale,
            y: y(design_height - 80.0),
        },
        PathCommand::LineTo {
            x: right_x,
            y: y(design_height - 80.0),
        },
        PathCommand::Close,
    ];

    let body_shifted = make_hbox(vec![LayoutBox::new_kern(left_pad), inner.clone()]);

    let path_height = inner.height;
    let path_depth = bottom_y;

    LayoutBox {
        width,
        height: path_height,
        depth: path_depth,
        content: BoxContent::HBox(vec![
            LayoutBox {
                width,
                height: path_height,
                depth: path_depth,
                content: BoxContent::Outline {
                    commands,
                    fill: true,
                },
                color: options.color,
            },
            LayoutBox::new_kern(-width),
            body_shifted,
        ]),
        color: options.color,
    }
}

/// Layout \angl{body} — actuarial angle: horizontal roof line above body + vertical bar on the right (KaTeX/fixture style).
/// Path and body share the same baseline; vertical bar runs from roof down through baseline to bottom of body.
fn layout_angl(body: &Node, options: &LayoutOptions) -> LayoutBox {
    use crate::layout_box::BoxContent;
    let inner = layout_node(body, options);
    let w = inner.width.max(0.3);
    // Roof line a bit higher: body_height + clearance
    let clearance = 0.1_f64;
    let arc_h = inner.height + clearance;

    // Path: horizontal roof (0,-arc_h) to (w,-arc_h), then vertical (w,-arc_h) down to (w, depth) so bar extends below baseline
    let path_commands = vec![
        PathCommand::MoveTo { x: 0.0, y: -arc_h },
        PathCommand::LineTo { x: w, y: -arc_h },
        PathCommand::LineTo {
            x: w,
            y: inner.depth + 0.3_f64,
        },
    ];

    let height = arc_h;
    LayoutBox {
        width: w,
        height,
        depth: inner.depth,
        content: BoxContent::Angl {
            path_commands,
            body: Box::new(inner),
        },
        color: options.color,
    }
}

// ============================================================================
// Overline / Underline
// ============================================================================

#[derive(Debug, Clone, Copy)]
struct RuleGeometry {
    thickness: f64,
    line_center_offset: f64,
    total_extent: f64,
}

impl RuleGeometry {
    fn overline(options: &LayoutOptions) -> Self {
        let thickness = options.metrics().default_rule_thickness;
        Self {
            thickness,
            // KaTeX vlist: 3r clearance, then the r-thick rule.
            line_center_offset: 3.5 * thickness,
            // One additional rule unit is retained at the outer edge.
            total_extent: 5.0 * thickness,
        }
    }

    fn underline(options: &LayoutOptions) -> Self {
        let thickness = options.metrics().default_rule_thickness;
        Self {
            thickness,
            line_center_offset: 4.0 * thickness,
            total_extent: 4.5 * thickness,
        }
    }
}

pub(super) fn layout_overline(body: &Node, options: &LayoutOptions) -> LayoutBox {
    let cramped = options.with_style(options.style.cramped());
    let body_box = layout_node(body, &cramped);
    let rule = RuleGeometry::overline(options);

    let height = body_box.height + rule.total_extent;
    LayoutBox {
        width: body_box.width,
        height,
        depth: body_box.depth,
        content: BoxContent::Overline {
            body: Box::new(body_box),
            rule_thickness: rule.thickness,
            offset: rule.line_center_offset,
        },
        color: options.color,
    }
}

pub(super) fn layout_underline(body: &Node, options: &LayoutOptions) -> LayoutBox {
    let body_box = layout_node(body, options);
    let rule = RuleGeometry::underline(options);

    let depth = body_box.depth + rule.total_extent;
    LayoutBox {
        width: body_box.width,
        height: body_box.height,
        depth,
        content: BoxContent::Underline {
            body: Box::new(body_box),
            rule_thickness: rule.thickness,
            offset: rule.line_center_offset,
        },
        color: options.color,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::tests::{endpoint_bounds, group, ord};

    #[test]
    fn styling_a_single_letter_preserves_the_vertical_cancel_padding() {
        let opts = LayoutOptions::default();
        let styled = Node::Styling {
            style: StyleStr::Text,
            body: vec![group("g")],
        };
        assert!(is_single_char_body(&styled));
        assert!(!is_single_char_body(&group("gg")));
        let result = layout_cancel(r"\cancel", &styled, &opts);
        let BoxContent::HBox(parts) = result.content else {
            panic!()
        };
        let BoxContent::Outline { commands, .. } = &parts[0].content else {
            panic!()
        };
        assert_eq!(parts[0].width, 0.);
        assert_eq!(
            endpoint_bounds(commands),
            [0., -result.height - 0.2, result.width, result.depth + 0.2]
        );
    }

    #[test]
    fn a_font_override_changes_only_the_argument_of_a_negation() {
        let opts = LayoutOptions::default();
        for result in [
            layout_centernot(&ord('='), &opts, Some(FontId::MainBold)),
            layout_slashed(&ord('A'), &opts, Some(FontId::MainBold)),
        ] {
            let BoxContent::HBox(parts) = result.content else {
                panic!()
            };
            assert!(matches!(
                parts[3].content,
                BoxContent::Glyph {
                    font_id: FontId::MainBold,
                    ..
                }
            ));
            let mark = match &parts[1].content {
                BoxContent::RaiseBox { body, .. } => body.as_ref(),
                _ => &parts[1],
            };
            assert!(matches!(
                mark.content,
                BoxContent::Glyph {
                    font_id: FontId::MainRegular,
                    ..
                }
            ));
            assert!(
                (parts.iter().map(|p| p.width).sum::<f64>() - result.width).abs() < 1e-9
            );
        }
    }

    #[test]
    fn overline_and_underline_track_the_rule_thickness_at_each_size() {
        for style in [
            MathStyle::Display,
            MathStyle::Script,
            MathStyle::ScriptScript,
        ] {
            let opts = LayoutOptions::default().with_style(style);
            let over = RuleGeometry::overline(&opts);
            let under = RuleGeometry::underline(&opts);
            let rule = opts.metrics().default_rule_thickness;
            assert_eq!(over.thickness, rule);
            assert_eq!(under.thickness, rule);
            assert_eq!(
                (over.line_center_offset, over.total_extent),
                (3.5 * rule, 5. * rule)
            );
            assert_eq!(
                (under.line_center_offset, under.total_extent),
                (4. * rule, 4.5 * rule)
            );
        }
    }

    #[test]
    fn the_phase_angle_ends_at_the_body_edge_and_rewinds_before_the_argument() {
        let opts = LayoutOptions::default();
        for arg in [ord('g'), group("abc")] {
            let base = layout_node(&arg, &opts);
            let phase = layout_enclose(r"\phase", &arg, &opts);
            assert_eq!(phase.height, base.height);
            assert!(phase.depth > base.depth && phase.width > base.width);
            let BoxContent::HBox(parts) = phase.content else {
                panic!()
            };
            let [mark, back, body] = parts.as_slice() else {
                panic!()
            };
            assert_eq!(mark.width, -back.width);
            assert_eq!(body.width, phase.width);
            let BoxContent::Outline {
                commands,
                fill: true,
            } = &mark.content
            else {
                panic!()
            };
            assert_eq!(commands.last(), Some(&PathCommand::Close));
            let [left, top, right, bottom] = endpoint_bounds(commands);
            assert_eq!((left, right, bottom), (0., phase.width, phase.depth));
            assert!((top + base.height).abs() < 1e-10);
            let BoxContent::HBox(children) = &body.content else {
                panic!()
            };
            assert_eq!(children[1].width, base.width);
            assert!(children[0].width > (bottom - top) / 2.);
        }
    }

    #[test]
    fn actuarial_angles_keep_the_body_depth_even_when_ink_extends_below_it() {
        let opts = LayoutOptions::default();
        for arg in [group(""), group("g1")] {
            let angle = layout_enclose(r"\angl", &arg, &opts);
            let BoxContent::Angl {
                path_commands,
                body,
            } = &angle.content
            else {
                panic!()
            };
            assert_eq!(angle.width, body.width.max(0.3));
            assert_eq!(angle.depth, body.depth);
            assert_eq!(
                endpoint_bounds(path_commands),
                [0., -body.height - 0.1, angle.width, body.depth + 0.3]
            );
            let list = crate::to_display_list(&angle);
            assert!((list.depth - angle.depth - 0.3).abs() < 1e-9);
            assert_eq!(list.baseline, angle.height);
        }
    }

    #[test]
    fn stacking_a_bar_on_each_side_keeps_the_letter_on_its_baseline() {
        use helixdraw_ir::MathDraw::{Glyph, Line};
        for style in [MathStyle::Text, MathStyle::Script] {
            let opts = LayoutOptions::default().with_style(style);
            let plain = layout_node(&ord('g'), &opts);
            let both = layout_overline(
                &Node::Underline {
                    body: Box::new(ord('g')),
                },
                &opts,
            );
            let t = opts.metrics().default_rule_thickness;
            assert_eq!(both.width, plain.width);
            assert_eq!(both.depth, plain.depth + 4.5 * t);
            assert_eq!(both.height, plain.height + 5. * t);
            let list = crate::to_display_list(&both);
            let [
                Glyph { y, .. },
                Line { y: lower, .. },
                Line { y: upper, .. },
            ] = list.items[..]
            else {
                panic!()
            };
            assert_eq!(y, list.baseline);
            assert!((lower - y - plain.depth - 4. * t).abs() < 1e-9);
            assert!((y - upper - plain.height - 3.5 * t).abs() < 1e-9);
        }
    }

    #[test]
    fn the_two_cancel_directions_share_a_zero_advance_overlay() {
        let opts = LayoutOptions::default();
        let arg = group("xy");
        let paths = |label| {
            let b = layout_enclose(label, &arg, &opts);
            let BoxContent::HBox(mut items) = b.content else {
                panic!()
            };
            assert_eq!(items[0].width, 0.);
            assert_eq!(items[1].width, b.width);
            let BoxContent::Outline {
                commands,
                fill: false,
            } = items.remove(0).content
            else {
                panic!()
            };
            commands
        };
        let up = paths(r"\cancel");
        let down = paths(r"\bcancel");
        assert_ne!(up, down);
        assert_eq!(paths(r"\xcancel"), [up, down].concat());
    }
}
