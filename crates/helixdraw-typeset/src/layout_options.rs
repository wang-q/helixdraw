use crate::metrics::{MathConstants, get_global_metrics};
use crate::types::Color;
use crate::types::math_style::MathStyle;

/// Layout options passed through the layout tree.
#[derive(Debug, Clone)]
pub struct LayoutOptions {
    pub style: MathStyle,
    pub color: Color,
    /// When set (e.g. in align/aligned), cap relation spacing to this many mu for consistency.
    pub align_relation_spacing: Option<f64>,
    /// When inside \\left...\\right, the stretch height for \\middle delimiters (second pass only).
    pub leftright_delim_height: Option<f64>,
    /// Extra horizontal kern between glyphs (em), e.g. for custom text tracking.
    pub inter_glyph_kern_em: f64,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            style: MathStyle::Display,
            color: Color::rgb(0., 0., 0.),
            align_relation_spacing: None,
            leftright_delim_height: None,
            inter_glyph_kern_em: 0.0,
        }
    }
}

impl LayoutOptions {
    pub fn metrics(&self) -> &'static MathConstants {
        get_global_metrics(self.style.size_index())
    }

    pub fn size_multiplier(&self) -> f64 {
        self.style.size_multiplier()
    }

    pub fn with_style(&self, style: MathStyle) -> Self {
        Self {
            style,
            color: self.color,
            align_relation_spacing: self.align_relation_spacing,
            leftright_delim_height: self.leftright_delim_height,
            inter_glyph_kern_em: self.inter_glyph_kern_em,
        }
    }

    pub fn with_color(&self, color: Color) -> Self {
        Self {
            style: self.style,
            color,
            align_relation_spacing: self.align_relation_spacing,
            leftright_delim_height: self.leftright_delim_height,
            inter_glyph_kern_em: self.inter_glyph_kern_em,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_the_style_and_color_preserves_context_without_changing_the_parent() {
        let parent = LayoutOptions {
            align_relation_spacing: Some(0.2),
            leftright_delim_height: Some(2.),
            inter_glyph_kern_em: -0.02,
            ..LayoutOptions::default()
        };
        let ink = Color::rgb(1., 0., 0.);
        let child = parent.with_color(ink).with_style(MathStyle::ScriptCramped);
        assert_eq!(child.size_multiplier(), 0.7);
        assert_eq!(child.color, ink);
        assert_eq!(child.align_relation_spacing, Some(0.2));
        assert_eq!(child.leftright_delim_height, Some(2.));
        assert_eq!(child.inter_glyph_kern_em, -0.02);
        assert_ne!(child.metrics().quad, parent.metrics().quad);
        assert_eq!(parent.style, MathStyle::Display);
        assert_ne!(parent.color, ink);
    }
}
