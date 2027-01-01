use crate::layout_box::{BoxContent, LayoutBox};
use helixdraw_ir::layout::LineExtents;

/// Lay out boxes horizontally: x accumulates, take max height/depth.
///
/// This corresponds to TeX's \hbox operation: children are placed
/// side by side from left to right. The resulting box's height is
/// the maximum child height, and its depth is the maximum child depth.
pub fn make_hbox(children: Vec<LayoutBox>) -> LayoutBox {
    let mut width = 0.0_f64;
    let mut line = LineExtents::default();

    for child in &children {
        width += child.width;
        line.include(child.height, child.depth);
    }

    LayoutBox {
        width,
        height: line.up,
        depth: line.down,
        content: BoxContent::HBox(children),
        color: crate::types::Color::rgb(0., 0., 0.),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_negative_kern_can_move_the_pen_back_before_the_origin() {
        let b = make_hbox(vec![
            LayoutBox::new_rule(1., 2., 0., 2., 0.),
            LayoutBox::new_kern(-3.),
        ]);
        assert_eq!((b.width, b.height, b.depth), (-2., 2., 0.));
        assert!(matches!(b.content,BoxContent::HBox(children) if children.len()==2));
        let empty = make_hbox(vec![]);
        assert_eq!((empty.width, empty.height, empty.depth), (0., 0., 0.));
    }
}
