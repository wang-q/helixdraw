#![doc = include_str!("../README.md")]

mod contours;
mod engine;
pub mod fragment;
mod hbox;
mod layout_box;
mod layout_options;
mod metrics;
pub mod node;
mod resource_limits;
mod scoped_options;
mod spacing;
mod stacked_delim;
mod surd;
mod to_display;
mod types;
mod vbox;

pub use helixdraw_ir::font::math::{
    font_bytes, font_data, font_face, ttf_file, vertical,
};
pub use helixdraw_ir::{MathLayout as Prepared, Typeset};

#[cfg(test)]
use engine::layout;
use helixdraw_ir::font::{Font, math::Faces};
use helixdraw_ir::{MathStyle, Rgba};
use layout_options::LayoutOptions;
use node::Node;
use resource_limits::validate_layout;
#[cfg(test)]
use to_display::to_display_list;
use types::MathStyle as Engine;

/// Validate and lay out resolved nodes once, without generating SVG or pixel geometry.
/// Use [`fragment::typeset`] to measure wide fallback glyphs with a drawing font.
pub fn prepare(nodes: &[Node], ink: Rgba, style: MathStyle) -> Result<Prepared, String> {
    let mut remaining = resource_limits::MAX_LAYOUT_OUTPUT_ITEMS;
    prepare_with_budget(nodes, ink, style, &mut remaining, None)
}

fn prepare_with_budget(
    nodes: &[Node],
    ink: Rgba,
    style: MathStyle,
    remaining: &mut usize,
    font: Option<&Font>,
) -> Result<Prepared, String> {
    resource_limits::validate_input(nodes, remaining)?;
    // The engine's `Text` is TeX's text style, which is the one an inline
    // formula gets. Spelling the mapping here rather than re-exporting the
    // engine's enum keeps the rest of the crate from learning eight style names
    // it never uses.
    let engine = match style {
        MathStyle::Display => Engine::Display,
        MathStyle::Inline => Engine::Text,
    };
    let opts = LayoutOptions::default().with_style(engine).with_color(ink);
    let drawing = font.map(|font| scoped_options::DrawingGlyphs {
        faces: Faces::new(font),
        missing: Default::default(),
    });
    let result = engine::layout_with_font_source(nodes, &opts, drawing.as_ref());
    if let Some(&ch) = drawing.as_ref().and_then(|drawing| drawing.missing.get()) {
        return Err(format!(
            "The drawing font has no outline for formula glyph `{ch}` (U+{:04X})",
            ch as u32
        ));
    }
    validate_layout(&result)?;
    Ok(to_display::display_with_faces(
        &result,
        drawing.as_ref().map(|d| &d.faces),
    ))
}

/// Measures a formula and cuts it into drawable pieces.
///
/// The size must be finite and nonnegative. Returns an error if the measured
/// box or any drawing instruction would overflow in logical pixels.
pub fn typeset(
    nodes: &[Node],
    size: f32,
    ink: Rgba,
    style: MathStyle,
) -> Result<Typeset, String> {
    if !size.is_finite() || size < 0. {
        return Err("Expected a finite nonnegative formula size".into());
    }
    let layout = prepare(nodes, ink, style)?;
    if !layout.geometry_is_finite(size) {
        return Err("Formula geometry exceeds the supported range".into());
    }
    Ok(layout.typeset(size))
}

#[cfg(test)]
mod tests;
