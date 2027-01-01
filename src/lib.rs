//! Two-dimensional graphics and typesetting with a shared drawing representation.
//!
//! Use [ir] for drawing instructions and fonts, [typeset] for resolved text and
//! formulas, and [geometry] to measure the resulting items. Pass an [ir::Drawing]
//! to [render] for output. The `png` feature enables PNG and terminal previews.
//!
//! # Build a page
//!
//! 1. Resolve text and formula nodes with [typeset::fragment::typeset].
//!    Position their items with [ir::layout::map_row_points].
//! 2. Collect [ir::Item] values in paint order. Coordinates are logical
//!    pixels, with the y axis pointing up. Use [geometry::bounds_of] to
//!    include the strokes and arrowheads in the frame.
//! 3. Borrow the items and font in an [ir::Drawing]. Reuse it with
//!    [render::svg::to_svg_with_options] and [render::pdf::to_pdf].
//!
//! # A disk with its area
//!
//! This example places the caption on the right, centers it vertically
//! against the disk and adds a description to the resulting SVG.
#![doc = concat!("\n```rust\n", include_str!("../examples/area.rs"), "\n```\n")]
#![forbid(unsafe_code)]

// Give each guide its own doctest location without repeating it in the API index.
#[cfg(doctest)]
mod guides {
    #[doc = include_str!("../README.md")]
    mod readme {}
    #[doc = include_str!("../docs/DRAWING.md")]
    mod drawing {}
    #[doc = include_str!("../docs/TYPESETTING.md")]
    mod typesetting {}
    #[doc = include_str!("../docs/OUTPUT.md")]
    mod output {}
    #[cfg(feature = "png")]
    #[doc = include_str!("../docs/RASTER.md")]
    mod raster {}
}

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
