use crate::types::PathCommand;
use helixdraw_ir::{
    MathDraw as DisplayItem, MathLayout as DisplayList,
    font::math::{Faces, FontId},
};

use crate::layout_box::{BoxContent, LayoutBox, VBoxChildKind};
use crate::resource_limits::vertical_dash_count;
use crate::surd::surd_font_for_inner_height;

/// Unicode √ (U+221A), same glyph KaTeX uses for `\sqrt` surd.
const SURD_CHAR: u32 = 0x221A;

#[cfg(test)]
pub fn to_display_list(root: &LayoutBox) -> DisplayList {
    display_with_faces(root, None)
}

/// Convert a LayoutBox tree into a flat DisplayList with absolute coordinates.
///
/// The coordinate system:
/// - x increases to the right
/// - y increases downward (screen coordinates)
/// - The origin (0, 0) is at the top-left of the bounding box
/// - The baseline is at y = height
pub(super) fn display_with_faces(
    root: &LayoutBox,
    faces: Option<&Faces<'_>>,
) -> DisplayList {
    let mut items = Vec::new();
    let baseline_y = root.height;
    emit_box(root, 0.0, baseline_y, 1.0, &mut items);

    if items.is_empty() {
        return DisplayList {
            baseline: root.height,
            axis: crate::metrics::get_global_metrics(0).axis_height,
            items,
            width: root.width,
            height: root.height,
            depth: root.depth,
        };
    }

    // Compute visual bounding box from actual display items.
    // This handles cases like \smash (zero height/depth) and \mathllap (zero width)
    // where content extends beyond the nominal box dimensions.
    // Nested zero-width constructs keep their overflow outside the parent
    // advance. The drawing bounds include glyph and rectangle overhangs.
    let (min_x, max_x, min_y, max_y) = compute_visual_bounds(&items, faces);

    let mut width = root.width;
    let mut height = root.height;
    let mut depth = root.depth;
    let total_h = root.height + root.depth;

    // Expand vertical dimensions only when nominal total height is near-zero (e.g. \smash)
    if total_h < 0.01 {
        if min_y < -0.001 {
            let extra = -min_y;
            height += extra;
            for item in &mut items {
                shift_item_y(item, extra);
            }
        }
        let nominal_bottom = height + depth;
        let shifted_max_y = if min_y < -0.001 { max_y - min_y } else { max_y };
        if shifted_max_y > nominal_bottom + 0.001 {
            depth = shifted_max_y - height;
        }
    }

    // Expand horizontal dimensions when the root itself has near-zero nominal
    // width (e.g. a standalone \mathllap). Preserve negative child coordinates
    // when the parent has a non-zero advance.
    if root.width < 0.01 {
        if min_x < -0.001 {
            let extra = -min_x;
            width += extra;
            for item in &mut items {
                shift_item_x(item, extra);
            }
        }
        let shifted_max_x = if min_x < -0.001 { max_x - min_x } else { max_x };
        if shifted_max_x > width + 0.001 {
            width = shifted_max_x;
        }
    }

    // Filled paths (e.g. KaTeX `tallDelim` for `\vert`) can extend slightly above y=0 from
    // curve overshoot; the pixmap uses nominal height/depth only and would clip. Shift down and
    // grow depth when needed so all path ink fits. (Skip when `total_h < 0.01`: that case already
    // adjusted vertical bounds using the same `min_y`.)
    if total_h >= 0.01 && min_y < -0.001 {
        let extra = -min_y;
        height += extra;
        for item in &mut items {
            shift_item_y(item, extra);
        }
        let new_bottom = height + depth;
        let adjusted_max_y = max_y + extra;
        if adjusted_max_y > new_bottom + 0.001 {
            depth = adjusted_max_y - height;
        }
    }

    // Expand depth when content extends below the nominal bottom but nothing went above the top.
    // This handles e.g. \smash[b] which zeroes the layout depth while content still renders below
    // the baseline — the pixmap would otherwise be too short and clip the denominator.
    if total_h >= 0.01 && min_y >= -0.001 && max_y > height + depth + 0.001 {
        depth = max_y - height;
    }

    DisplayList {
        baseline: root.height,
        axis: crate::metrics::get_global_metrics(0).axis_height,
        items,
        width,
        height,
        depth,
    }
}

/// Iteratively emit DisplayItems for a LayoutBox at the given position.
///
/// `x`, `y` are the position of the box's baseline-left corner in absolute coordinates.
/// `scale` is the cumulative size multiplier (1.0 at root, 0.7 in script, 0.5 in scriptscript).
fn emit_box(
    root: &LayoutBox,
    root_x: f64,
    root_y: f64,
    root_scale: f64,
    items: &mut Vec<DisplayItem>,
) {
    enum EmitAction<'a> {
        Box {
            lbox: &'a LayoutBox,
            x: f64,
            y: f64,
            scale: f64,
        },
        Item(DisplayItem),
    }

    let mut pending = vec![EmitAction::Box {
        lbox: root,
        x: root_x,
        y: root_y,
        scale: root_scale,
    }];

    while let Some(action) = pending.pop() {
        let EmitAction::Box { lbox, x, y, scale } = action else {
            if let EmitAction::Item(item) = action {
                items.push(item);
            }
            continue;
        };

        match &lbox.content {
            BoxContent::HBox(children) => {
                let mut cur_x = x;
                let mut child_actions = Vec::with_capacity(children.len());
                for child in children {
                    child_actions.push(EmitAction::Box {
                        lbox: child,
                        x: cur_x,
                        y,
                        scale,
                    });
                    cur_x += child.width * scale;
                }
                pending.extend(child_actions.into_iter().rev());
            }

            BoxContent::VBox(children) => {
                let mut cur_y = y - lbox.height * scale;
                let mut child_actions = Vec::new();
                for child in children {
                    match &child.kind {
                        VBoxChildKind::Box(b) => {
                            cur_y += b.height * scale;
                            child_actions.push(EmitAction::Box {
                                lbox: b,
                                x: x + child.shift * scale,
                                y: cur_y,
                                scale,
                            });
                            cur_y += b.depth * scale;
                        }
                        VBoxChildKind::Kern(k) => {
                            cur_y += k * scale;
                        }
                    }
                }
                pending.extend(child_actions.into_iter().rev());
            }

            BoxContent::Glyph { font_id, char_code } => {
                items.push(DisplayItem::Glyph {
                    x,
                    y,
                    scale,
                    font: *font_id,
                    char_code: *char_code,
                    color: lbox.color,
                });
            }

            BoxContent::GlyphRun { glyphs } => {
                for glyph in glyphs {
                    items.push(DisplayItem::Glyph {
                        x: x + glyph.x * scale,
                        y,
                        scale,
                        font: glyph.font_id,
                        char_code: glyph.char_code,
                        color: lbox.color,
                    });
                }
            }

            BoxContent::Rule { thickness, raise } => {
                // Baseline at `y` (downward screen coords); bottom of ink is `raise` em above baseline.
                let cy = y - (raise + thickness / 2.0) * scale;
                items.push(DisplayItem::Line {
                    x,
                    y: cy,
                    width: lbox.width * scale,
                    thickness: thickness * scale,
                    color: lbox.color,
                    dashed: false,
                });
            }

            BoxContent::Fraction {
                numer,
                denom,
                numer_shift,
                denom_shift,
                bar_thickness,
                numer_scale: n_sc,
                denom_scale: d_sc,
            } => {
                let child_numer_scale = scale * n_sc;
                let child_denom_scale = scale * d_sc;

                if *bar_thickness > 0.0 {
                    let metrics = crate::metrics::get_global_metrics(0);
                    pending.push(EmitAction::Item(DisplayItem::Line {
                        x,
                        y: y - metrics.axis_height * scale,
                        width: lbox.width * scale,
                        thickness: bar_thickness * scale,
                        color: lbox.color,
                        dashed: false,
                    }));
                }
                let denom_x =
                    x + (lbox.width * scale - denom.width * child_denom_scale) / 2.0;
                pending.push(EmitAction::Box {
                    lbox: denom,
                    x: denom_x,
                    y: y + denom_shift * scale,
                    scale: child_denom_scale,
                });
                let numer_x =
                    x + (lbox.width * scale - numer.width * child_numer_scale) / 2.0;
                pending.push(EmitAction::Box {
                    lbox: numer,
                    x: numer_x,
                    y: y - numer_shift * scale,
                    scale: child_numer_scale,
                });
            }

            BoxContent::SupSub {
                base,
                sup,
                sub,
                sup_shift,
                sub_shift,
                sup_scale: ss,
                sub_scale: bs,
                center_scripts,
                italic_correction,
                sub_h_kern,
            } => {
                let base_x = if *center_scripts {
                    x + (lbox.width - base.width) * scale / 2.0
                } else {
                    x
                };
                let mut child_actions = Vec::with_capacity(3);
                child_actions.push(EmitAction::Box {
                    lbox: base,
                    x: base_x,
                    y,
                    scale,
                });
                if let Some(sup_box) = sup {
                    let child_scale = scale * ss;
                    let sup_x = if *center_scripts {
                        x + (lbox.width * scale - sup_box.width * child_scale) / 2.0
                    } else {
                        base_x + (base.width + italic_correction) * scale
                    };
                    child_actions.push(EmitAction::Box {
                        lbox: sup_box,
                        x: sup_x,
                        y: y - sup_shift * scale,
                        scale: child_scale,
                    });
                }
                if let Some(sub_box) = sub {
                    let child_scale = scale * bs;
                    let sub_x = if *center_scripts {
                        x + (lbox.width * scale - sub_box.width * child_scale) / 2.0
                    } else {
                        base_x + base.width * scale + sub_h_kern * scale
                    };
                    child_actions.push(EmitAction::Box {
                        lbox: sub_box,
                        x: sub_x,
                        y: y + sub_shift * scale,
                        scale: child_scale,
                    });
                }
                pending.extend(child_actions.into_iter().rev());
            }

            BoxContent::Radical {
                body,
                index,
                index_offset,
                index_scale,
                rule_thickness,
                inner_height,
            } => {
                let radical_width = lbox.width - index_offset - body.width;

                let surd_x = x + index_offset * scale;

                let index_action = if let Some(index_box) = index {
                    // Root index (scriptscript): KaTeX `htmlBuilder` builds a vlist with
                    // `positionType: "shift", positionData: -toShift` where
                    // `toShift = 0.6 * (body.height - body.depth)` and `body` is the sqrt
                    // inner+vlist (same height/depth as this radical box, excluding the index).
                    // That aligns the root span with the sqrt body on the math baseline, then
                    // shifts the glyph upward by `toShift` — not pinned to the top of the surd.
                    //
                    // Horizontal: KaTeX places the index at `\mkern 5mu` (5/18 em) from the LEFT
                    // of the surd glyph, matching `.sqrt > .root { margin-left: 5/18em }`.
                    // Using surd_x as the reference makes this scale correctly for all surd sizes
                    // and for nested radicals where each level has a different index_offset.
                    let to_shift = 0.6 * (lbox.height - lbox.depth);
                    let index_baseline_y = y - to_shift * scale;
                    let child_scale = scale * index_scale;
                    Some(EmitAction::Box {
                        lbox: index_box,
                        // The index starts at the root box, before the reserved offset.
                        x: x + (5.0 / 18.0) * scale,
                        y: index_baseline_y,
                        scale: child_scale,
                    })
                } else {
                    None
                };
                let surd_font = surd_font_for_inner_height(*inner_height);
                let gh = crate::metrics::get_char_metrics(surd_font, SURD_CHAR)
                    .map(|m| m.height)
                    .unwrap_or(lbox.height - rule_thickness);
                let surd_shift = lbox.height - rule_thickness - gh;
                let surd_y = y - surd_shift * scale;
                let surd_action = EmitAction::Item(DisplayItem::Glyph {
                    x: surd_x,
                    y: surd_y,
                    scale,
                    font: surd_font,
                    char_code: SURD_CHAR,
                    color: lbox.color,
                });

                // Vinculum: a horizontal rule extending the glyph's top bar over the body.
                // Center it on the glyph's top bar position.
                let line_center_y = surd_y - gh * scale + (rule_thickness * scale) / 2.0;
                let line_action = EmitAction::Item(DisplayItem::Line {
                    x: surd_x + radical_width * scale,
                    y: line_center_y,
                    width: body.width * scale,
                    thickness: rule_thickness * scale,
                    color: lbox.color,
                    dashed: false,
                });

                pending.push(EmitAction::Box {
                    lbox: body,
                    x: surd_x + radical_width * scale,
                    y,
                    scale,
                });
                pending.push(line_action);
                pending.push(surd_action);
                if let Some(action) = index_action {
                    pending.push(action);
                }
            }

            BoxContent::OpLimits {
                base,
                sup,
                sub,
                base_shift,
                sup_kern,
                sub_kern,
                slant,
                sup_scale: ss,
                sub_scale: bs,
            } => {
                let base_x = x + (lbox.width - base.width) * scale / 2.0;
                let mut child_actions = Vec::with_capacity(3);
                child_actions.push(EmitAction::Box {
                    lbox: base,
                    x: base_x,
                    y: y + base_shift * scale,
                    scale,
                });
                if let Some(sup_box) = sup {
                    let child_scale = scale * ss;
                    let sup_x = x
                        + (lbox.width * scale - sup_box.width * child_scale) / 2.0
                        + slant * scale / 2.0;
                    let sup_y = y
                        - (base.height - base_shift) * scale
                        - sup_kern * scale
                        - sup_box.depth * child_scale;
                    child_actions.push(EmitAction::Box {
                        lbox: sup_box,
                        x: sup_x,
                        y: sup_y,
                        scale: child_scale,
                    });
                }
                if let Some(sub_box) = sub {
                    let child_scale = scale * bs;
                    let sub_x = x
                        + (lbox.width * scale - sub_box.width * child_scale) / 2.0
                        - slant * scale / 2.0;
                    let sub_y = y
                        + (base.depth + base_shift) * scale
                        + sub_kern * scale
                        + sub_box.height * child_scale;
                    child_actions.push(EmitAction::Box {
                        lbox: sub_box,
                        x: sub_x,
                        y: sub_y,
                        scale: child_scale,
                    });
                }
                pending.extend(child_actions.into_iter().rev());
            }

            BoxContent::Accent {
                base,
                accent,
                clearance,
                skew,
                is_below,
                under_gap_em,
            } => {
                let accent_action = if *is_below {
                    let accent_x = x + (base.width - accent.width) * scale / 2.0;
                    let accent_y =
                        y + (base.depth + under_gap_em) * scale + accent.height * scale;
                    EmitAction::Box {
                        lbox: accent,
                        x: accent_x,
                        y: accent_y,
                        scale,
                    }
                } else {
                    let accent_x =
                        x + (base.width - accent.width) * scale / 2.0 + skew * scale;
                    // Position accent so its TOP is at (clearance + effective_accent_height) above baseline.
                    // For outline accents (height=0, depth=h), position at clearance above baseline.
                    // For glyph accents (height>0, depth=0), the visual mark is at the top of the glyph.
                    // Place the glyph so its top aligns with clearance + small_mark_height above baseline.
                    let is_outline_accent = accent.height <= 0.001;
                    let accent_y = if is_outline_accent {
                        y - clearance * scale - accent.depth * scale
                    } else {
                        // Glyph accent: position baseline so top of glyph = clearance above text baseline
                        // accent_y - accent.height = y - (lbox.height) where lbox.height = clearance + eff_h
                        // => accent_y = y - clearance - eff_h + accent.height
                        // Simpler: shift glyph so top is at y - clearance - small_gap
                        y - clearance * scale
                            + (accent.height - 0.35_f64.min(accent.height)) * scale
                    };
                    EmitAction::Box {
                        lbox: accent,
                        x: accent_x,
                        y: accent_y,
                        scale,
                    }
                };
                pending.push(accent_action);
                pending.push(EmitAction::Box {
                    lbox: base,
                    x,
                    y,
                    scale,
                });
            }

            BoxContent::LeftRight { left, right, inner } => {
                let inner_x = x + left.width * scale;
                let right_x = inner_x + inner.width * scale;
                pending.push(EmitAction::Box {
                    lbox: right,
                    x: right_x,
                    y,
                    scale,
                });
                pending.push(EmitAction::Box {
                    lbox: inner,
                    x: inner_x,
                    y,
                    scale,
                });
                pending.push(EmitAction::Box {
                    lbox: left,
                    x,
                    y,
                    scale,
                });
            }

            BoxContent::Array {
                cells,
                horizontal,
                vertical,
                rule_thickness,
            } => {
                let top = y - lbox.height * scale;
                let thickness = rule_thickness * scale;
                for &(center, dashed) in horizontal {
                    items.push(DisplayItem::Line {
                        x,
                        y: top + center * scale,
                        width: lbox.width * scale,
                        thickness,
                        color: lbox.color,
                        dashed,
                    });
                }
                for rule in vertical {
                    let left = x + rule.x * scale - thickness / 2.;
                    let start = top + rule.y * scale;
                    let mut rect = |offset: f64, height: f64| {
                        items.push(DisplayItem::Rect {
                            x: left,
                            y: start + offset * scale,
                            width: thickness,
                            height: height * scale,
                            color: lbox.color,
                        });
                    };
                    if rule.dashed {
                        let dash = 4.0 * rule_thickness;
                        for i in 0..vertical_dash_count(rule.height, *rule_thickness) {
                            let offset = i as f64 * 2. * dash;
                            rect(offset, dash.min((rule.height - offset).max(0.)));
                        }
                    } else {
                        rect(0., rule.height);
                    }
                }
                for cell in cells.iter().rev() {
                    pending.push(EmitAction::Box {
                        lbox: &cell.box_,
                        x: x + cell.x * scale,
                        y: top + cell.baseline_y * scale,
                        scale,
                    });
                }
            }
            BoxContent::Outline { commands, fill } => {
                let scaled: Vec<PathCommand> = commands
                    .iter()
                    .map(|c| c.map_points(|x, y| (x * scale, y * scale)))
                    .collect();
                items.push(DisplayItem::Path {
                    x,
                    y,
                    commands: scaled,
                    fill: *fill,
                    color: lbox.color,
                });
            }

            BoxContent::RaiseBox { body, shift } => {
                pending.push(EmitAction::Box {
                    lbox: body,
                    x,
                    y: y - shift * scale,
                    scale,
                });
            }

            BoxContent::Scaled { body, child_scale } => {
                pending.push(EmitAction::Box {
                    lbox: body,
                    x,
                    y,
                    scale: scale * child_scale,
                });
            }

            BoxContent::Angl {
                path_commands,
                body,
            } => {
                let scaled: Vec<PathCommand> = path_commands
                    .iter()
                    .map(|c| c.map_points(|x, y| (x * scale, y * scale)))
                    .collect();
                items.push(DisplayItem::Path {
                    x,
                    y,
                    commands: scaled,
                    fill: false,
                    color: lbox.color,
                });
                pending.push(EmitAction::Box {
                    lbox: body,
                    x,
                    y,
                    scale,
                });
            }

            BoxContent::Overline {
                body,
                rule_thickness,
                offset,
            } => {
                let rule_center_y = y - (body.height + offset) * scale;
                pending.push(EmitAction::Item(DisplayItem::Line {
                    x,
                    y: rule_center_y,
                    width: lbox.width * scale,
                    thickness: rule_thickness * scale,
                    color: lbox.color,
                    dashed: false,
                }));
                pending.push(EmitAction::Box {
                    lbox: body,
                    x,
                    y,
                    scale,
                });
            }

            BoxContent::Underline {
                body,
                rule_thickness,
                offset,
            } => {
                let rule_center_y = y + (body.depth + offset) * scale;
                pending.push(EmitAction::Item(DisplayItem::Line {
                    x,
                    y: rule_center_y,
                    width: lbox.width * scale,
                    thickness: rule_thickness * scale,
                    color: lbox.color,
                    dashed: false,
                }));
                pending.push(EmitAction::Box {
                    lbox: body,
                    x,
                    y,
                    scale,
                });
            }

            BoxContent::Composite { children, rules } => {
                let top_y = y - lbox.height * scale;
                for rule in rules.iter().rev() {
                    pending.push(EmitAction::Item(DisplayItem::Line {
                        x: x + rule.x * scale,
                        y: top_y + rule.y * scale,
                        width: rule.width * scale,
                        thickness: rule.thickness * scale,
                        color: lbox.color,
                        dashed: rule.dashed,
                    }));
                }
                for child in children.iter().rev() {
                    pending.push(EmitAction::Box {
                        lbox: &child.box_,
                        x: x + child.x * scale,
                        y: top_y + child.baseline_y * scale,
                        scale,
                    });
                }
            }

            BoxContent::Kern | BoxContent::Empty => {}
        }
    }
}

/// Compute the visual bounding box from line, rect, and path items (paths only when
/// coordinates are within a sane em range — skips huge KaTeX `viewBox` artifacts).
/// Returns (min_x, max_x, min_y, max_y) in em coordinates.
fn compute_visual_bounds(
    items: &[DisplayItem],
    faces: Option<&Faces<'_>>,
) -> (f64, f64, f64, f64) {
    let mut min_x = f64::MAX;
    let mut max_x = f64::MIN;
    let mut min_y = f64::MAX;
    let mut max_y = f64::MIN;

    for item in items {
        match item {
            // Compute glyph extent from font metrics so edge cases like \smash
            // (zero nominal height) and \mathllap (zero nominal width) are
            // correctly sized: the pixmap is dimensioned from nominal bounds,
            // but smashed/llap boxes have near-zero nominal dimensions.
            DisplayItem::Glyph {
                x,
                y,
                scale,
                font,
                char_code,
                ..
            } => {
                if *font == FontId::CjkRegular
                    && let Some([left, bottom, right, top]) =
                        faces.and_then(|f| f.glyph_bounds(*font, *char_code))
                {
                    min_x = min_x.min(x + left * scale);
                    max_x = max_x.max(x + right * scale);
                    min_y = min_y.min(y - top * scale);
                    max_y = max_y.max(y - bottom * scale);
                    continue;
                }
                let (w, h, d) = crate::metrics::get_char_metrics(*font, *char_code)
                    .map(|m| (m.width, m.height, m.depth))
                    .unwrap_or((0.0, 0.0, 0.0));
                min_x = min_x.min(*x);
                max_x = max_x.max(x + w * scale);
                min_y = min_y.min(y - h * scale);
                max_y = max_y.max(y + d * scale);
            }
            DisplayItem::Line {
                x,
                y,
                width,
                thickness,
                ..
            } => {
                min_x = min_x.min(*x);
                max_x = max_x.max(x + width);
                min_y = min_y.min(y - thickness / 2.0);
                max_y = max_y.max(y + thickness / 2.0);
            }
            DisplayItem::Rect {
                x,
                y,
                width,
                height,
                ..
            } => {
                min_x = min_x.min(*x);
                max_x = max_x.max(x + width);
                min_y = min_y.min(*y);
                max_y = max_y.max(y + height);
            }
            // Paths in document em space (delimiters, accents): include bbox so tall `tallDelim`
            // curves are not clipped at the pixmap edge. Skip astronomical KaTeX coords (e.g. \phase).
            DisplayItem::Path {
                x: px,
                y: py,
                commands,
                ..
            } => {
                const MAX_EM: f64 = 50.0;
                for cmd in commands {
                    let mut consider = |cx: f64, cy: f64| {
                        if cx.abs() <= MAX_EM && cy.abs() <= MAX_EM {
                            let abs_x = px + cx;
                            let abs_y = py + cy;
                            min_x = min_x.min(abs_x);
                            max_x = max_x.max(abs_x);
                            min_y = min_y.min(abs_y);
                            max_y = max_y.max(abs_y);
                        }
                    };
                    match cmd {
                        PathCommand::MoveTo { x: cx, y: cy }
                        | PathCommand::LineTo { x: cx, y: cy } => {
                            consider(*cx, *cy);
                        }
                        PathCommand::CubicTo {
                            x1,
                            y1,
                            x2,
                            y2,
                            x,
                            y,
                        } => {
                            consider(*x1, *y1);
                            consider(*x2, *y2);
                            consider(*x, *y);
                        }
                        PathCommand::QuadTo { x1, y1, x, y } => {
                            consider(*x1, *y1);
                            consider(*x, *y);
                        }
                        PathCommand::Close => {}
                    }
                }
            }
        }
    }

    (min_x, max_x, min_y, max_y)
}

fn shift_item_y(item: &mut DisplayItem, dy: f64) {
    match item {
        DisplayItem::Glyph { y, .. } => *y += dy,
        DisplayItem::Line { y, .. } => *y += dy,
        DisplayItem::Rect { y, .. } => *y += dy,
        DisplayItem::Path { y, .. } => *y += dy,
    }
}

fn shift_item_x(item: &mut DisplayItem, dx: f64) {
    match item {
        DisplayItem::Glyph { x, .. } => *x += dx,
        DisplayItem::Line { x, .. } => *x += dx,
        DisplayItem::Rect { x, .. } => *x += dx,
        DisplayItem::Path { x, .. } => *x += dx,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use helixdraw_ir::{Rgba, font::math::FontId};
    const INK: Rgba = Rgba::rgb(0., 0.25, 0.5);

    #[test]
    fn curve_controls_are_included_without_extreme_off_canvas_coordinates() {
        let path = DisplayItem::Path {
            x: 2.,
            y: -1.,
            fill: true,
            color: INK,
            commands: vec![
                PathCommand::MoveTo { x: 0., y: 0. },
                PathCommand::QuadTo {
                    x1: -2.,
                    y1: 5.,
                    x: 1.,
                    y: 1.,
                },
                PathCommand::CubicTo {
                    x1: 3.,
                    y1: -4.,
                    x2: 1.,
                    y2: 1.,
                    x: 2.,
                    y: 2.,
                },
                PathCommand::LineTo { x: 400., y: 0. },
                PathCommand::Close,
            ],
        };
        assert_eq!(compute_visual_bounds(&[path], None), (0., 5., -5., 4.));
    }

    #[test]
    fn relocating_a_composite_shifts_all_item_origins_but_not_the_local_path() {
        let items = [
            DisplayItem::Glyph {
                x: 0.,
                y: 0.,
                scale: 0.5,
                font: FontId::MainRegular,
                char_code: 'g' as u32,
                color: INK,
            },
            DisplayItem::Line {
                x: 1.,
                y: 0.,
                width: 3.,
                thickness: 0.5,
                dashed: true,
                color: INK,
            },
            DisplayItem::Rect {
                x: 3.,
                y: 2.,
                width: 1.,
                height: 2.,
                color: INK,
            },
            DisplayItem::Path {
                x: 0.,
                y: -2.,
                commands: vec![PathCommand::MoveTo { x: -1., y: -1. }],
                fill: false,
                color: INK,
            },
        ];
        assert_eq!(compute_visual_bounds(&items, None), (-1., 4., -3., 4.));
        for original in items {
            let mut moved = original.clone();
            let (x0, x1, y0, y1) =
                compute_visual_bounds(std::slice::from_ref(&original), None);
            shift_item_x(&mut moved, 4.);
            shift_item_y(&mut moved, -2.);
            assert_eq!(
                compute_visual_bounds(std::slice::from_ref(&moved), None),
                (x0 + 4., x1 + 4., y0 - 2., y1 - 2.)
            );
            shift_item_x(&mut moved, -4.);
            shift_item_y(&mut moved, 2.);
            assert_eq!(moved, original);
        }
    }

    #[test]
    fn an_inkless_box_retains_its_requested_metrics() {
        let root = LayoutBox {
            width: 2.,
            height: 0.75,
            depth: 0.25,
            content: BoxContent::Empty,
            color: INK,
        };
        let list = to_display_list(&root);
        assert!(list.items.is_empty());
        assert_eq!(
            (list.width, list.baseline, list.height, list.depth),
            (2., 0.75, 0.75, 0.25)
        );
    }

    #[test]
    fn zero_width_and_smashed_roots_recover_only_the_ink_they_need() {
        use crate::{
            LayoutOptions,
            engine::layout,
            node::{Node, Overlap},
            tests::ord,
        };
        let opts = LayoutOptions::default();
        let g = ord('g');
        let plain = layout(std::slice::from_ref(&g), &opts);
        let phantom = layout(
            &[Node::Phantom {
                body: vec![g.clone()],
            }],
            &opts,
        );
        let vertical = layout(
            &[Node::VPhantom {
                body: Box::new(g.clone()),
            }],
            &opts,
        );
        for (b, width) in [(phantom, plain.width), (vertical, 0.)] {
            let list = to_display_list(&b);
            assert!(list.items.is_empty());
            assert_eq!(
                (list.width, list.height, list.depth),
                (width, plain.height, plain.depth)
            );
        }
        let smashed = Node::Smash {
            body: Box::new(g),
            smash_height: true,
            smash_depth: true,
        };
        for alignment in [Overlap::Left, Overlap::Center, Overlap::Right] {
            let root = layout(
                &[Node::Lap {
                    alignment,
                    body: Box::new(smashed.clone()),
                }],
                &opts,
            );
            assert_eq!((root.width, root.height, root.depth), (0., 0., 0.));
            let list = to_display_list(&root);
            assert_eq!(list.baseline, 0.);
            // A left overlap moves the origin by the full advance, including
            // the italic correction. The other two only need the glyph width.
            let metrics =
                crate::metrics::get_char_metrics(FontId::MathItalic, 'g' as u32)
                    .unwrap();
            let width = if alignment == Overlap::Left {
                plain.width
            } else {
                metrics.width
            };
            assert!((list.width - width).abs() < 1e-6, "{alignment:?}");
            assert!((list.height - plain.height).abs() < 1e-6);
            assert!((list.depth - plain.depth).abs() < 1e-6);
            let [DisplayItem::Glyph { x, y, .. }] = list.items[..] else {
                panic!()
            };
            assert!(x.abs() < 1e-6 && (y - list.height).abs() < 1e-6);
        }
    }

    #[test]
    fn each_radical_rule_starts_at_its_body_with_or_without_an_index() {
        use crate::{
            LayoutOptions,
            engine::layout,
            node::Node,
            tests::{group, ord},
        };
        let opts = LayoutOptions::default();
        let body_width = layout(&[ord('9')], &opts).width;
        for (index, digits) in [(None, 0), (Some(ord('3')), 1), (Some(group("1234")), 4)]
        {
            let node = Node::Sqrt {
                body: Box::new(ord('9')),
                index: index.map(Box::new),
            };
            let list = to_display_list(&layout(&[node], &opts));
            let [
                index @ ..,
                DisplayItem::Glyph {
                    char_code: SURD_CHAR,
                    x: surd,
                    ..
                },
                DisplayItem::Line {
                    x: bar,
                    y: bar_y,
                    width,
                    thickness,
                    ..
                },
                DisplayItem::Glyph {
                    x: body,
                    y: baseline,
                    ..
                },
            ] = list.items.as_slice()
            else {
                panic!("unexpected radical layout")
            };
            assert_eq!(index.len(), digits);
            assert!(surd < body && bar_y < baseline && *thickness > 0.);
            assert_eq!(bar, body);
            assert_eq!(*width, body_width);
            assert!((bar + width - list.width).abs() < 1e-6);
            for item in index {
                let DisplayItem::Glyph { x, y, scale, .. } = item else {
                    panic!()
                };
                assert!(x < body && y < baseline);
                assert_eq!(*scale, 0.5);
            }
        }
    }

    #[test]
    fn script_cells_shrink_while_explicit_arrays_keep_text_sized_rules() {
        use crate::{
            LayoutOptions,
            engine::layout,
            node::{AlignSpec, AlignType, Node, StyleStr},
            tests::ord,
        };
        let table = |explicit| Node::Array {
            body: vec![vec![ord('1')], vec![ord('2')]],
            row_gaps: vec![],
            cols: Some(
                ["|", "c", ":"]
                    .map(|s| AlignSpec {
                        align_type: if s == "c" {
                            AlignType::Align
                        } else {
                            AlignType::Separator
                        },
                        align: Some(s.into()),
                        pregap: None,
                        postgap: None,
                    })
                    .into(),
            ),
            hlines_before_row: vec![vec![false], vec![true], vec![]],
            col_separation_type: None,
            hskip_before_and_after: Some(explicit),
            add_jot: None,
            arraystretch: 1.,
        };
        let opts = LayoutOptions::default();
        for (explicit, pen) in [(true, 0.04), (false, 0.02)] {
            let scaled = Node::Styling {
                style: StyleStr::Scriptscript,
                body: vec![table(explicit)],
            };
            let list = to_display_list(&layout(&[scaled], &opts));
            let mut cells = Vec::new();
            let mut rules = Vec::new();
            let mut bars = Vec::new();
            for item in &list.items {
                match *item {
                    DisplayItem::Glyph { x, y, scale, .. } => {
                        assert_eq!(scale, 0.5);
                        cells.push((x, y));
                    }
                    DisplayItem::Line {
                        width,
                        thickness,
                        dashed,
                        y,
                        ..
                    } => {
                        assert_eq!(width, list.width);
                        assert!((thickness - pen).abs() < 1e-8);
                        rules.push((y, dashed));
                    }
                    DisplayItem::Rect {
                        x,
                        y,
                        width,
                        height,
                        ..
                    } => {
                        assert!((width - pen).abs() < 1e-8);
                        bars.push((x, y, height));
                    }
                    _ => panic!(),
                }
            }
            let [(top, false), (mid, true)] = rules[..] else {
                panic!("{rules:?}")
            };
            assert_eq!(cells.len(), 2);
            assert!(top < cells[0].1 && cells[0].1 < mid && mid < cells[1].1);
            assert_eq!(cells[0].0, cells[1].0);
            // Each row spans 30 pen widths and starts a fresh run of four dashes.
            assert_eq!(bars.len(), 10);
            for (border, start) in bars.as_chunks::<5>().0.iter().zip([top, mid]) {
                let (left, y, h) = border[0];
                assert!(left < cells[0].0);
                assert!((y - start - pen / 2.).abs() < 1e-6);
                for (i, &(x, start, len)) in border[1..].iter().enumerate() {
                    assert!(x > cells[0].0 && (len - 4. * pen).abs() < 1e-8);
                    assert!((start - y - i as f64 * 8. * pen).abs() < 1e-7);
                    assert!(start + len <= y + h + 1e-7);
                }
            }
        }
    }
}
