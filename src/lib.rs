//! Two-dimensional graphics and typesetting with a shared drawing representation.
//!
//! Use [ir] for drawing instructions and fonts, [typeset] for resolved text and
//! formulas, and [geometry] to measure the resulting items. Pass an [ir::Drawing]
//! to [render] for output. The `png` feature enables PNG and terminal previews.
#![forbid(unsafe_code)]
#![cfg_attr(doctest, doc = include_str!("../README.md"))]

pub use helixdraw_geometry as geometry;
pub use helixdraw_ir as ir;
pub use helixdraw_render as render;
pub use helixdraw_typeset as typeset;
