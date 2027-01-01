use crate::layout_box::{BoxContent, LayoutBox, VBoxChild, VBoxChildKind};

/// Lay out boxes vertically: stack top-to-bottom.
///
/// The first child sits at the top. The baseline of the resulting
/// vbox is at `depth` below the top of the first child.
///
/// `baseline_index`: which child's baseline becomes the vbox baseline.
/// If None, the baseline is at the bottom of the last child.
pub fn make_vbox(children: Vec<VBoxChild>) -> LayoutBox {
    if children.is_empty() {
        return LayoutBox::new_empty();
    }

    let mut width = 0.0_f64;
    let mut total_height = 0.0_f64;

    for child in &children {
        match &child.kind {
            VBoxChildKind::Box(b) => {
                width = width.max(b.width);
                total_height += b.height + b.depth;
            }
            VBoxChildKind::Kern(k) => {
                total_height += k;
            }
        }
    }

    // Default: baseline at the bottom of the last element
    let height = total_height;
    let depth = 0.0;

    LayoutBox {
        width,
        height,
        depth,
        content: BoxContent::VBox(children),
        color: crate::types::Color::rgb(0., 0., 0.),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vertical_stack_accumulates_depth_and_signed_kerns_above_its_baseline() {
        let child = |b| VBoxChild {
            kind: VBoxChildKind::Box(Box::new(b)),
            shift: 0.,
        };
        let b = make_vbox(vec![
            child(LayoutBox::new_rule(1., 2., 0.5, 0.5, 1.)),
            VBoxChild {
                kind: VBoxChildKind::Kern(-0.25),
                shift: 0.,
            },
            child(LayoutBox::new_rule(2., 1., 0.25, 0.25, 0.)),
        ]);
        assert_eq!((b.width, b.height, b.depth), (2., 3.5, 0.));
        assert!(matches!(b.content,BoxContent::VBox(children) if children.len()==3));
        assert!(matches!(make_vbox(vec![]).content, BoxContent::Empty));
    }
}
