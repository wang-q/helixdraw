pub mod math_style;
pub use helixdraw_ir::{MathPath as PathCommand, Rgba as Color};
pub use math_style::MathStyle;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_outlines_use_the_shared_ir_coordinates_and_color() {
        use crate::layout_box::{BoxContent, LayoutBox};
        use helixdraw_ir::{MathDraw, MathPath};
        let color = Color::rgb(0.1, 0.2, 0.3);
        let mark = LayoutBox {
            width: 1.,
            height: 1.,
            depth: 0.,
            color,
            content: BoxContent::Outline {
                commands: vec![
                    PathCommand::MoveTo { x: 0., y: -1. },
                    PathCommand::LineTo { x: 1., y: 0. },
                ],
                fill: false,
            },
        };
        let scale = MathStyle::Text.superscript().size_multiplier();
        let scaled = LayoutBox {
            width: scale,
            height: scale,
            depth: 0.,
            color,
            content: BoxContent::Scaled {
                body: Box::new(mark),
                child_scale: scale,
            },
        };
        let list = crate::to_display::to_display_list(&scaled);
        let [
            MathDraw::Path {
                commands,
                color: ink,
                ..
            },
        ] = list.items.as_slice()
        else {
            panic!()
        };
        assert_eq!(color, *ink);
        assert_eq!(
            commands,
            &[
                MathPath::MoveTo { x: 0., y: -0.7 },
                MathPath::LineTo { x: 0.7, y: 0. }
            ]
        );
    }
}
