//! Per-call layout state. Kept separate from the public options so callers do
//! not retain caches or have to initialize implementation-specific fields.
use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    ops::Deref,
    rc::Rc,
};

use helixdraw_ir::font::math::{Faces, FontId};

use crate::node::Node;
use crate::types::math_style::MathStyle;

use crate::LayoutOptions;

#[derive(Debug, PartialEq, Eq, Hash)]
pub(crate) struct DelimiterKey {
    content: String,
    style: MathStyle,
    color: [u32; 4],
    align_relation_spacing: Option<u64>,
    inter_glyph_kern_em: u64,
}

/// One font lookup cache and one diagnostic for all styles in a formula.
pub(crate) struct DrawingGlyphs<'a> {
    pub(crate) faces: Faces<'a>,
    pub(crate) missing: OnceCell<char>,
}

impl DrawingGlyphs<'_> {
    pub(crate) fn measure(&self, ch: char) -> Option<(f64, f64, f64)> {
        let font = FontId::CjkRegular;
        let face = self.faces.face(font, ch)?;
        let advance = face.glyph_hor_advance(face.glyph_index(ch)?)?;
        let [_, bottom, _, top] = self.faces.glyph_bounds(font, ch as u32)?;
        Some((
            f64::from(advance) / f64::from(face.units_per_em()),
            top.max(0.),
            (-bottom).max(0.),
        ))
    }
}

#[derive(Clone, Default)]
pub(crate) struct ScopedOptions<'a> {
    options: LayoutOptions,
    pub(crate) drawing: Option<&'a DrawingGlyphs<'a>>,
    delimiters: Rc<RefCell<HashMap<DelimiterKey, f64>>>,
}

impl Deref for ScopedOptions<'_> {
    type Target = LayoutOptions;
    fn deref(&self) -> &Self::Target {
        &self.options
    }
}

impl<'a> ScopedOptions<'a> {
    pub(crate) fn new(
        options: LayoutOptions,
        drawing: Option<&'a DrawingGlyphs<'a>>,
    ) -> Self {
        Self {
            options,
            drawing,
            ..Self::default()
        }
    }

    pub(crate) fn with_style(&self, style: MathStyle) -> Self {
        Self {
            options: self.options.with_style(style),
            ..self.clone()
        }
    }

    pub(crate) fn with_middle_height(&self, height: Option<f64>) -> Self {
        let mut result = self.clone();
        result.options.leftright_delim_height = height;
        result
    }

    pub(crate) fn delimiter_key(
        &self,
        body: &[Node],
        left: &str,
        right: &str,
    ) -> DelimiterKey {
        // The layout pass also visits temporary nodes, so addresses cannot identify a subtree.
        let LayoutOptions {
            style,
            color,
            align_relation_spacing,
            leftright_delim_height: _,
            inter_glyph_kern_em,
        } = &self.options;
        DelimiterKey {
            content: format!("{body:?} {left:?} {right:?}"),
            style: *style,
            color: [color.r, color.g, color.b, color.a].map(f32::to_bits),
            align_relation_spacing: align_relation_spacing.map(f64::to_bits),
            inter_glyph_kern_em: inter_glyph_kern_em.to_bits(),
        }
    }

    pub(crate) fn cached_delimiter_height(&self, key: &DelimiterKey) -> Option<f64> {
        self.delimiters.borrow().get(key).copied()
    }

    pub(crate) fn cache_delimiter_height(&self, key: DelimiterKey, height: f64) {
        // Retain measurements, not copies of public owned subtrees. Reusing
        // the first-pass result prevents exponential nested middle measurement
        // without retaining a large expanded tree at every enclosing scope.
        self.delimiters.borrow_mut().insert(key, height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn middle_height_is_local_to_one_pass_but_siblings_reuse_its_cache() {
        let opts = ScopedOptions::default();
        let key = |o: &ScopedOptions| o.delimiter_key(&[Node::Space], "(", ")");
        let second = opts.with_middle_height(Some(3.));
        opts.cache_delimiter_height(key(&opts), 2.5);
        assert_eq!(second.leftright_delim_height, Some(3.));
        assert_eq!(opts.leftright_delim_height, None);
        assert_eq!(second.cached_delimiter_height(&key(&second)), Some(2.5));
        assert_eq!(
            ScopedOptions::default().cached_delimiter_height(&key(&opts)),
            None
        );
        let smaller = opts.with_style(MathStyle::Script);
        assert_eq!(smaller.cached_delimiter_height(&key(&smaller)), None);
        assert_eq!(
            opts.cached_delimiter_height(&opts.delimiter_key(&[], "(", ")")),
            None
        );
        assert_eq!(
            opts.cached_delimiter_height(&opts.delimiter_key(&[Node::Space], "[", "]")),
            None
        );
    }
}
