//! Per-call layout state. Kept separate from the public options so callers do
//! not retain caches or have to initialize implementation-specific fields.
use std::{cell::RefCell, collections::HashMap, ops::Deref, rc::Rc};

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

#[derive(Clone, Default)]
pub(crate) struct ScopedOptions {
    options: LayoutOptions,
    delimiters: Rc<RefCell<HashMap<DelimiterKey, f64>>>,
}

impl Deref for ScopedOptions {
    type Target = LayoutOptions;
    fn deref(&self) -> &Self::Target {
        &self.options
    }
}

impl ScopedOptions {
    pub(crate) fn new(options: LayoutOptions) -> Self {
        Self {
            options,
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
