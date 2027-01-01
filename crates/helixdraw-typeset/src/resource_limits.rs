//! Validation of output work in completed layouts, without creating drawing items.
use crate::layout_box::{BoxContent, LayoutBox, VBoxChildKind};

/// Maximum estimated drawing items accepted by [`validate_layout`].
pub const MAX_LAYOUT_OUTPUT_ITEMS: usize = 65_536;

/// The count is independent of translation and uniform scaling. DisplayList
/// conversion uses this same count, avoiding an unbounded floating-point loop.
/// Layout validation checks dimensions before using it; conversion itself
/// does not enforce an output budget.
pub(crate) fn vertical_dash_count(height: f64, thickness: f64) -> usize {
    (height / (8.0 * thickness)).ceil().max(0.0) as usize
}

fn own_cost(box_: &LayoutBox) -> Result<usize, String> {
    Ok(match &box_.content {
        BoxContent::Glyph { .. }
        | BoxContent::Rule { .. }
        | BoxContent::Outline { .. } => 1,
        BoxContent::GlyphRun { glyphs } => glyphs.len(),
        BoxContent::Fraction { bar_thickness, .. } => usize::from(*bar_thickness > 0.0),
        BoxContent::Radical { .. } => 2, // Surd glyph and overbar.
        BoxContent::Angl { .. }
        | BoxContent::Overline { .. }
        | BoxContent::Underline { .. } => 1,
        BoxContent::Composite { rules, .. } => rules.len(),
        BoxContent::Array {
            horizontal,
            vertical,
            rule_thickness,
            ..
        } => {
            let mut cost = horizontal.len();
            for rule in vertical {
                if rule.dashed {
                    if !rule.height.is_finite()
                        || rule.height < 0.
                        || !rule_thickness.is_finite()
                        || *rule_thickness <= 0.
                    {
                        return Err("Invalid dashed separator geometry".into());
                    }
                    cost = cost.saturating_add(vertical_dash_count(
                        rule.height,
                        *rule_thickness,
                    ));
                } else {
                    cost = cost.saturating_add(1);
                }
            }
            cost
        }
        BoxContent::HBox(_)
        | BoxContent::VBox(_)
        | BoxContent::SupSub { .. }
        | BoxContent::OpLimits { .. }
        | BoxContent::Accent { .. }
        | BoxContent::LeftRight { .. }
        | BoxContent::RaiseBox { .. }
        | BoxContent::Scaled { .. }
        | BoxContent::Kern
        | BoxContent::Empty => 0,
    })
}

// Exhaustive traversal: new box variants must explicitly define their children
// and own cost. The input tree stays alive and immutable throughout the walk.
fn children<'a>(box_: &'a LayoutBox, mut visit: impl FnMut(&'a LayoutBox)) {
    match &box_.content {
        BoxContent::HBox(boxes) => boxes.iter().for_each(visit),
        BoxContent::VBox(boxes) => {
            for child in boxes {
                if let VBoxChildKind::Box(body) = &child.kind {
                    visit(body);
                }
            }
        }
        BoxContent::Fraction { numer, denom, .. } => {
            visit(numer);
            visit(denom);
        }
        BoxContent::SupSub { base, sup, sub, .. }
        | BoxContent::OpLimits { base, sup, sub, .. } => {
            visit(base);
            if let Some(sup) = sup {
                visit(sup);
            }
            if let Some(sub) = sub {
                visit(sub);
            }
        }
        BoxContent::Radical { body, index, .. } => {
            visit(body);
            if let Some(index) = index {
                visit(index);
            }
        }
        BoxContent::Accent { base, accent, .. } => {
            visit(base);
            visit(accent);
        }
        BoxContent::LeftRight { left, right, inner } => {
            visit(left);
            visit(right);
            visit(inner);
        }
        BoxContent::Array { cells, .. } => {
            for cell in cells {
                visit(&cell.box_);
            }
        }
        BoxContent::RaiseBox { body, .. }
        | BoxContent::Scaled { body, .. }
        | BoxContent::Angl { body, .. }
        | BoxContent::Overline { body, .. }
        | BoxContent::Underline { body, .. } => visit(body),
        BoxContent::Composite { children, .. } => {
            for child in children {
                visit(&child.box_);
            }
        }
        BoxContent::Glyph { .. }
        | BoxContent::GlyphRun { .. }
        | BoxContent::Rule { .. }
        | BoxContent::Outline { .. }
        | BoxContent::Kern
        | BoxContent::Empty => {}
    }
}

/// Validate the output-work budget of a completed layout without creating drawing items.
///
/// Call after [`crate::layout`] and before [`crate::to_display_list`] when handling
/// untrusted input. This does not modify the layout. The check covers drawing-item
/// costs and dashed separator dimensions, not arbitrary hand-built tree validity.
pub fn validate_layout(root: &LayoutBox) -> Result<(), String> {
    output_cost(root).map(|_| ())
}

fn output_cost(root: &LayoutBox) -> Result<usize, String> {
    let mut pending = vec![root];
    let mut cost = 0usize;
    while let Some(box_) = pending.pop() {
        cost = cost.saturating_add(own_cost(box_)?);
        if cost > MAX_LAYOUT_OUTPUT_ITEMS {
            return Err("Layout resource limit exceeded".into());
        }
        children(box_, |child| pending.push(child));
    }
    Ok(cost)
}

/// Check input before recursion, rule placement and shadow cloning.
/// Group wrappers count as real levels here, unlike source nesting in TeX.
pub(crate) fn validate_input(
    nodes: &[crate::Node],
    remaining: &mut usize,
) -> Result<(), String> {
    use crate::{Node, node::AlignType};
    const LIMIT: &str = "Layout resource limit exceeded";
    fn visit(
        n: &Node,
        depth: usize,
        weight: usize,
        remaining: &mut usize,
    ) -> Result<(), String> {
        if depth > 96 {
            return Err(LIMIT.into());
        }
        let cost = match n {
            Node::Array {
                body,
                cols: preamble,
                hlines_before_row,
                row_gaps,
                arraystretch,
                ..
            } => {
                if !arraystretch.is_finite()
                    || row_gaps.iter().flatten().any(|m| !m.is_finite())
                {
                    return Err("Expected finite array row spacing".into());
                }
                let cols = body.iter().map(Vec::len).max().unwrap_or(0).max(1);
                let gaps = body
                    .iter()
                    .fold(1usize, |cost, row| cost.saturating_add(cols - row.len()));
                let specs = preamble.as_deref().unwrap_or_default();
                let mut rules = 0usize;
                for spec in specs {
                    if spec
                        .pregap
                        .iter()
                        .chain(&spec.postgap)
                        .any(|gap| !gap.is_finite())
                    {
                        return Err("Expected finite array column spacing".into());
                    }
                    match (&spec.align_type, spec.align.as_deref()) {
                        (AlignType::Align, None | Some("l" | "c" | "r")) => {}
                        (AlignType::Separator, Some("|" | ":")) => rules += 1,
                        _ => return Err("Invalid array column specification".into()),
                    }
                }
                let work = gaps
                    .saturating_add(specs.len())
                    .saturating_add(rules.saturating_mul(body.len()));
                hlines_before_row
                    .iter()
                    .fold(work, |cost, rules| cost.saturating_add(rules.len()))
            }
            Node::Rule {
                shift,
                width,
                height,
            } if !width.is_finite()
                || !height.is_finite()
                || shift.is_some_and(|m| !m.is_finite()) =>
            {
                return Err("Expected finite rule dimensions".into());
            }
            Node::Kern { dimension }
            | Node::Cr {
                size: Some(dimension),
            }
            | Node::GenFrac {
                bar_size: Some(dimension),
                ..
            } if !dimension.is_finite() => {
                return Err("Expected a finite formula length".into());
            }
            Node::Op {
                name: Some(name), ..
            } => name.chars().count().max(1),
            _ => 1,
        };
        *remaining = remaining
            .checked_sub(cost.saturating_mul(weight))
            .ok_or(LIMIT)?;
        let child_weight = if matches!(n, Node::Pmb { .. }) {
            weight * 2
        } else {
            weight
        };
        let mut child = |item: &Node| visit(item, depth + 1, child_weight, remaining);
        match n {
            Node::OrdGroup { body }
            | Node::OperatorName { body, .. }
            | Node::Styling { body, .. }
            | Node::LeftRight { body, .. }
            | Node::Phantom { body }
            | Node::MClass { body, .. }
            | Node::Pmb { body, .. }
            | Node::Op {
                body: Some(body), ..
            } => body.iter().try_for_each(child)?,
            Node::SupSub { base, sup, sub } => {
                for part in [base, sup, sub].into_iter().flatten() {
                    child(part)?;
                }
            }
            Node::GenFrac { numer, denom, .. } => {
                child(numer)?;
                child(denom)?;
            }
            Node::Sqrt { body, index, .. }
            | Node::XArrow {
                body, below: index, ..
            } => {
                child(body)?;
                if let Some(item) = index {
                    child(item)?;
                }
            }
            Node::Accent { base: body, .. }
            | Node::AccentUnder { base: body, .. }
            | Node::HorizBrace { base: body, .. }
            | Node::Font { body, .. }
            | Node::Overline { body }
            | Node::Underline { body }
            | Node::VPhantom { body }
            | Node::Smash { body, .. }
            | Node::Enclose { body, .. }
            | Node::Lap { body, .. }
            | Node::VCenter { body } => child(body)?,
            Node::Array { body, .. } => body.iter().flatten().try_for_each(child)?,
            Node::MathChoice {
                display,
                text,
                script,
                scriptscript,
            } => {
                for list in [display, text, script, scriptscript] {
                    list.iter().try_for_each(&mut child)?;
                }
            }
            Node::Atom { .. }
            | Node::Ord { .. }
            | Node::OpToken { .. }
            | Node::Space
            | Node::Op { body: None, .. }
            | Node::DelimSizing { .. }
            | Node::Middle { .. }
            | Node::Rule { .. }
            | Node::Kern { .. }
            | Node::Cr { .. }
            | Node::Internal {} => {}
        }
        Ok(())
    }
    nodes.iter().try_for_each(|n| visit(n, 1, 1, remaining))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::node::Node;

    #[test]
    fn repeated_bold_faces_and_inactive_math_choices_spend_the_same_budget() {
        let nodes = [Node::Pmb {
            mclass: "mord".into(),
            body: vec![Node::MathChoice {
                display: vec![Node::Space],
                text: vec![Node::Space],
                script: vec![Node::Space],
                scriptscript: vec![Node::Space],
            }],
        }];
        // One parent and two copies of a five-node subtree.
        let mut budget = 11;
        validate_input(&nodes, &mut budget).unwrap();
        assert_eq!(budget, 0);
        let mut short = 10;
        assert!(validate_input(&nodes, &mut short).is_err());
    }

    #[test]
    fn both_vertical_stacks_and_dashed_rules_consume_output_budget() {
        use crate::layout_box::VBoxChild;
        use helixdraw_ir::layout::table::VerticalRule;
        let rule = |h| LayoutBox {
            content: BoxContent::Array {
                cells: vec![],
                horizontal: vec![(0., false)],
                rule_thickness: 0.125,
                vertical: vec![VerticalRule {
                    x: 0.,
                    y: 0.,
                    height: h,
                    dashed: true,
                }],
            },
            ..LayoutBox::new_empty()
        };
        assert_eq!(output_cost(&rule(1.01)), Ok(3));
        assert_eq!(output_cost(&rule(0.)), Ok(1));
        assert!(
            output_cost(&rule(f64::NAN))
                .unwrap_err()
                .contains("separator")
        );
        let stack = |h| {
            crate::vbox::make_vbox(vec![
                VBoxChild {
                    kind: VBoxChildKind::Kern(10.),
                    shift: 0.,
                },
                VBoxChild {
                    kind: VBoxChildKind::Box(Box::new(rule(h))),
                    shift: 0.,
                },
            ])
        };
        let max = MAX_LAYOUT_OUTPUT_ITEMS;
        assert_eq!(output_cost(&stack((max - 1) as f64)), Ok(max));
        assert!(validate_layout(&stack(max as f64)).is_err());
    }

    #[test]
    fn checking_an_inactive_branch_validates_lengths_without_charging_extra_nodes() {
        use crate::node::Measurement;
        let choice = |gap| Node::MathChoice {
            display: vec![Node::Space],
            text: vec![],
            script: vec![],
            scriptscript: vec![Node::Kern {
                dimension: Measurement::Mu(gap),
            }],
        };
        let mut remaining = 3;
        validate_input(&[choice(-2.)], &mut remaining).unwrap();
        assert_eq!(remaining, 0);
        let err = validate_input(&[choice(f64::INFINITY)], &mut 3).unwrap_err();
        assert!(err.contains("finite"));
    }

    #[test]
    fn a_ruled_array_charges_empty_cells_and_every_generated_formula_part() {
        use crate::{
            LayoutOptions, layout,
            node::{AlignSpec, AlignType},
            tests::ord,
            to_display_list,
        };
        let array = Node::Array {
            body: vec![
                vec![
                    Node::Sqrt {
                        index: Some(Box::new(ord('3'))),
                        body: Box::new(Node::Overline {
                            body: Box::new(ord('x')),
                        }),
                    },
                    ord('≘'),
                ],
                vec![Node::Underline {
                    body: Box::new(ord('y')),
                }],
            ],
            row_gaps: vec![],
            hlines_before_row: vec![vec![false], vec![true], vec![]],
            cols: Some(
                ["l", "|", "r"]
                    .map(|s| AlignSpec {
                        align_type: if s == "|" {
                            AlignType::Separator
                        } else {
                            AlignType::Align
                        },
                        align: Some(s.into()),
                        pregap: None,
                        postgap: None,
                    })
                    .into(),
            ),
            col_separation_type: None,
            hskip_before_and_after: None,
            add_jot: None,
            arraystretch: 1.,
        };
        // Array, one omitted cell, three specs, two vertical spans, two rows of rules,
        // and seven nodes across the three written cells.
        let nodes = [array];
        let mut budget = 16;
        validate_input(&nodes, &mut budget).unwrap();
        assert_eq!(budget, 0);
        assert!(validate_input(&nodes, &mut 15).is_err());

        let root = layout(&nodes, &LayoutOptions::default());
        // Five parts for the indexed radical, three for the relation, two for
        // the underlined letter, and four table rules.
        assert_eq!(output_cost(&root), Ok(14));
        assert_eq!(to_display_list(&root).items.len(), 14);
    }
}
