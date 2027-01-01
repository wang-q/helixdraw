//! Two-dimensional graphics and typesetting with a shared drawing representation.
//!
//! Use [ir] for drawing instructions and fonts, [typeset] for resolved text and
//! formulas, and [geometry] to measure the resulting items. Pass an [ir::Drawing]
//! to [render] for output. The `png` feature enables PNG and terminal previews.
#![forbid(unsafe_code)]
#![cfg_attr(doctest, doc = include_str!("../README.md"))]
#![cfg_attr(doctest, doc = include_str!("../docs/OUTPUT.md"))]
#![cfg_attr(all(doctest, feature = "png"), doc = include_str!("../docs/RASTER.md"))]
#![cfg_attr(doctest, doc = include_str!("../docs/TYPESETTING.md"))]
#![cfg_attr(doctest, doc = include_str!("../docs/DRAWING.md"))]

pub use helixdraw_geometry as geometry;
pub use helixdraw_ir as ir;
pub use helixdraw_render as render;
pub use helixdraw_typeset as typeset;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_four_modules_share_the_same_parsed_math_faces() {
        for name in ["Main-Regular", "Math-Italic", "Size4-Regular"] {
            let face = ir::font::math::font_face(name).unwrap();
            for lookup in [
                typeset::font_face,
                geometry::font::math::font_face,
                render::ir::font::math::font_face,
            ] {
                assert!(std::ptr::eq(face, lookup(name).unwrap()), "{name}");
            }
        }
    }
}
