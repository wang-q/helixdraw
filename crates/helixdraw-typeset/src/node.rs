//! Inputs to mathematical layout. Nodes contain resolved glyphs and geometry,
//! without token locations, macro definitions or parser control nodes.

pub use helixdraw_ir::font::math::FontId;

/// Shape of an extensible relation with labels above and below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrow {
    /// Single shaft pointing right (→).
    Right,
    /// Single shaft pointing left (←).
    Left,
    /// Single shaft with heads at both ends (↔).
    Both,
    /// Double shaft pointing right (⇒).
    DoubleRight,
    /// Double shaft pointing left (⇐).
    DoubleLeft,
    /// Double shaft with heads at both ends (⇔).
    DoubleBoth,
    /// Leftward harpoon with its barb above the shaft (↼).
    LeftHarpoonUp,
    /// Leftward harpoon with its barb below the shaft (↽).
    LeftHarpoonDown,
    /// Rightward harpoon with its barb above the shaft (⇀).
    RightHarpoonUp,
    /// Rightward harpoon with its barb below the shaft (⇁).
    RightHarpoonDown,
    /// Two parallel strokes without arrowheads.
    Equal,
    /// Two heads at the left end (↞).
    TwoHeadLeft,
    /// Two heads at the right end (↠).
    TwoHeadRight,
    /// Rightward harpoon above a leftward harpoon (⇌).
    RightLeftHarpoons,
    /// Leftward harpoon above a rightward harpoon (⇋).
    LeftRightHarpoons,
    /// Long rightward harpoon above a short leftward harpoon.
    RightEquilibrium,
    /// Short rightward harpoon above a long leftward harpoon.
    LeftEquilibrium,
    /// Leftward arrow with a hook at the right end (↩).
    HookLeft,
    /// Rightward arrow with a hook at the left end (↪).
    HookRight,
    /// Rightward arrow with a vertical bar at the tail (↦).
    MapsTo,
    /// Closely spaced opposing arrows for a to-and-from relation.
    ToFrom,
    /// Rightward arrow above a leftward arrow (⇄).
    RightLeft,
}

/// Where a zero-width box draws its contents relative to the current position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlap {
    /// End the box at the current position and extend left.
    Left,
    /// Center the box on the current position.
    Center,
    /// Start the box at the current position and extend right.
    Right,
}

/// Math uses italic correction in glyph advances.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Use mathematical glyph selection and include italic correction.
    Math,
    /// Use text advances without adding italic correction.
    Text,
}

/// Local style override.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleStr {
    /// Display formula with full-size operators where available.
    Display,
    /// Inline formula at the surrounding text size.
    Text,
    /// First level of superscripts and subscripts.
    Script,
    /// Nested scripts at the smallest math style.
    Scriptscript,
}

/// Atom family: determines spacing behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtomFamily {
    /// Binary operator, such as `+` between two terms.
    Bin,
    /// Closing delimiter, such as `)`.
    Close,
    /// Grouped subexpression with inner spacing.
    Inner,
    /// Opening delimiter, such as `(`.
    Open,
    /// Punctuation, such as a comma separating terms.
    Punct,
    /// Relation, such as equality.
    Rel,
}

/// Absolute lengths use points. Relative lengths depend on the active font.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Measurement {
    /// Multiple of the current em.
    Em(f64),
    /// Multiple of the active font's x-height.
    Ex(f64),
    /// Math units, with 18 mu per math quad.
    Mu(f64),
    /// Points converted using the active metrics' points per em.
    Pt(f64),
}

impl Measurement {
    pub(crate) fn is_finite(self) -> bool {
        match self {
            Self::Em(n) | Self::Ex(n) | Self::Mu(n) | Self::Pt(n) => n.is_finite(),
        }
    }
}

/// Column alignment spec for array environments.
#[derive(Debug, Clone)]
pub struct AlignSpec {
    /// Whether this entry consumes a column or draws a separator.
    pub align_type: AlignType,
    /// `l`, `c` (default) or `r` for a column, `|` or `:` for a solid or dashed rule.
    pub align: Option<String>,
    /// Override the space before the column in em.
    pub pregap: Option<f64>,
    /// Override the space after the column in em.
    pub postgap: Option<f64>,
}

/// Role of one entry in an array's column specification.
#[derive(Debug, Clone)]
pub enum AlignType {
    /// Align a column of cells.
    Align,
    /// Insert a vertical rule without consuming a cell.
    Separator,
}

/// A resolved character and its glyph treatment.
#[derive(Debug, Clone, Copy)]
pub struct Glyph {
    /// Unicode character before mapping to a font slot.
    pub ch: char,
    /// Glyph treatment requested by the caller.
    pub variant: Variant,
}

impl Glyph {
    /// Keep `ch` unchanged and select [`Variant::Normal`].
    pub const fn new(ch: char) -> Self {
        Self {
            ch,
            variant: Variant::Normal,
        }
    }
}

/// Treatment for symbols whose appearance depends on more than the code point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// Select the face from the character and [`Mode`].
    Normal,
    /// Prefer the bundled AMS symbol face.
    Ams,
    /// Use the short vertical relation bar.
    ShortMid,
    /// Scale the circular glyph to the AMS square's metrics.
    WhiteCircle,
}

/// One mathematical layout element. Child lists are in reading order.
#[derive(Debug, Clone)]
pub enum Node {
    /// A symbol with an explicit spacing family.
    Atom {
        /// Glyph selection and advance convention.
        mode: Mode,
        /// Spacing class used between neighboring atoms.
        family: AtomFamily,
        /// Character and any face override.
        glyph: Glyph,
    },
    /// An ordinary symbol, such as a variable or digit.
    Ord {
        /// Select math or text treatment for this glyph.
        mode: Mode,
        /// Resolved character and variant.
        glyph: Glyph,
    },
    /// A single glyph with operator spacing.
    OpToken {
        /// Select math or text treatment for this glyph.
        mode: Mode,
        /// Operator character to draw at the current size.
        glyph: Glyph,
    },
    /// A word space measured in the regular font.
    Space,
    /// Group an expression into one ordinary atom.
    OrdGroup {
        /// Children laid out together with their internal spacing.
        body: Vec<Node>,
    },
    /// Attach scripts to a nucleus. Operators can place them above and below.
    SupSub {
        /// Nucleus, or `None` for scripts on an empty base.
        base: Option<Box<Node>>,
        /// Superscript or upper limit.
        sup: Option<Box<Node>>,
        /// Subscript or lower limit.
        sub: Option<Box<Node>>,
    },
    /// Fraction with optional rule and surrounding delimiters.
    GenFrac {
        /// Reserve a minimum numerator height and depth for a continued fraction.
        /// Without delimiters, also omit the trailing null delimiter space.
        continued: bool,
        /// Expression above the fraction axis.
        numer: Box<Node>,
        /// Expression below the fraction axis.
        denom: Box<Node>,
        /// Draw the fraction rule. When false, `bar_size` is ignored.
        has_bar_line: bool,
        /// Left delimiter, with `.` denoting an invisible delimiter.
        left_delim: Option<String>,
        /// Right delimiter, with `.` denoting an invisible delimiter.
        right_delim: Option<String>,
        /// Thickness of the rule, defaulting to the font's rule thickness.
        bar_size: Option<Measurement>,
    },
    /// Radical with an optional root index.
    Sqrt {
        /// Radicand under the bar.
        body: Box<Node>,
        /// Small expression at the upper left. Omit for a square root.
        index: Option<Box<Node>>,
    },
    /// Accent above a base. The cedilla label `\c` selects a mark below.
    Accent {
        /// Character used for a glyph accent.
        mark: char,
        /// Resolved accent name used to select special shapes and positioning.
        label: String,
        /// Request a contour fitted to the base width when available.
        is_stretchy: Option<bool>,
        /// Apply the base character's skew when positioning the mark.
        is_shifty: Option<bool>,
        /// Expression that receives the accent.
        base: Box<Node>,
    },
    /// Accent placed below the base.
    AccentUnder {
        /// Character used for a glyph accent.
        mark: char,
        /// Resolved name identifying the accent shape.
        label: String,
        /// Request a contour fitted to the base width when available.
        is_stretchy: Option<bool>,
        /// Retained in the input. Under-accents always disable skew correction.
        is_shifty: Option<bool>,
        /// Expression above the accent.
        base: Box<Node>,
    },
    /// Large symbol, expression or named operator with optional stacked limits.
    Op {
        /// Allow stacked limits in display style.
        limits: bool,
        /// When `limits` is true, also stack limits outside display style.
        always_handle_sup_sub: Option<bool>,
        /// Keep the base on its original baseline without axis centering.
        suppress_base_shift: Option<bool>,
        /// Use `name` to select a large operator glyph, ignoring `body`.
        symbol: bool,
        /// Resolved symbol such as `∑` or, without a body, an upright operator name.
        name: Option<String>,
        /// Custom expression for a nonsymbolic operator.
        body: Option<Vec<Node>>,
    },
    /// An upright operator name composed from resolved nodes.
    OperatorName {
        /// Characters and groups making up the name.
        body: Vec<Node>,
        /// Allow stacked limits in display style and when `limits` is set.
        always_handle_sup_sub: bool,
        /// Also stack limits in inline style if `always_handle_sup_sub` is true.
        limits: bool,
    },
    /// Override the math alphabet for a subtree.
    Font {
        /// An explicit face, or None to restore the default mathematical alphabet.
        font: Option<FontId>,
        /// Expression affected by the font choice.
        body: Box<Node>,
    },
    /// Lay out a group in a specific math style.
    Styling {
        /// Style that replaces the surrounding style inside this group.
        style: StyleStr,
        /// Nodes evaluated in the specified style.
        body: Vec<Node>,
    },
    /// Delimiter at one of the four fixed math sizes.
    DelimSizing {
        /// Size level from 1 (smallest) through 4 (largest).
        size: u8,
        /// Spacing class, for example `mopen` or `mclose`.
        mclass: String,
        /// Resolved delimiter symbol.
        delim: String,
    },
    /// A pair of delimiters sized to the enclosed expression.
    LeftRight {
        /// Enclosed nodes, optionally including [`Self::Middle`] separators.
        body: Vec<Node>,
        /// Left delimiter. Use `.` for an invisible side.
        left: String,
        /// Right delimiter. Use `.` for an invisible side.
        right: String,
    },
    /// Interior delimiter sized with the surrounding [`Self::LeftRight`] pair.
    Middle {
        /// Separator symbol, for example `|`.
        delim: String,
    },
    /// Horizontal rule above an expression.
    Overline {
        /// Expression whose width determines the bar length.
        body: Box<Node>,
    },
    /// Horizontal rule beneath an expression.
    Underline {
        /// Expression whose width determines the bar length.
        body: Box<Node>,
    },
    /// Filled rule with its bottom edge on the baseline before shifting.
    Rule {
        /// Raise the rule by this amount. Negative values lower it.
        shift: Option<Measurement>,
        /// Horizontal extent of the ink and advance.
        width: Measurement,
        /// Vertical extent of the ink.
        height: Measurement,
    },
    /// Insert space with no ink or vertical extent.
    Kern {
        /// Signed horizontal advance. Negative values move the next item left.
        dimension: Measurement,
    },
    /// Reserve the full dimensions of an expression without painting it.
    Phantom {
        /// Nodes to measure for width, height and depth.
        body: Vec<Node>,
    },
    /// Reserve vertical space only, with zero horizontal advance and no ink.
    VPhantom {
        /// Expression that supplies the height and depth.
        body: Box<Node>,
    },
    /// Paint the original contents while suppressing selected vertical metrics.
    Smash {
        /// Visible expression, with its original horizontal advance.
        body: Box<Node>,
        /// Report zero height above the baseline.
        smash_height: bool,
        /// Report zero depth below the baseline.
        smash_depth: bool,
    },
    /// Override the spacing class seen by surrounding atoms.
    MClass {
        /// One of `mord`, `mop`, `mbin`, `mrel`, `mopen`, `mclose`, `mpunct` or
        /// `minner`. Unknown strings use ordinary spacing.
        mclass: String,
        /// Expression to treat as a single atom for external spacing.
        body: Vec<Node>,
    },
    /// Rows of mathematical cells with optional separators and alignment.
    Array {
        /// Cells in row-major order. Use [`Self::OrdGroup`] for a multi-node cell.
        body: Vec<Vec<Node>>,
        /// Extra space after each row. Missing entries add no gap.
        row_gaps: Vec<Option<Measurement>>,
        /// Rules at each row boundary, starting at the top and ending at the
        /// bottom. Each flag selects a dashed (`true`) or solid (`false`) rule.
        hlines_before_row: Vec<Vec<bool>>,
        /// Columns and intervening rules in order. Unspecified columns are centered.
        cols: Option<Vec<AlignSpec>>,
        /// Use `small` for compact padding or `align` and `alignat` for zero
        /// default padding. Other values use the regular array spacing.
        col_separation_type: Option<String>,
        /// Include outer column padding and use text-sized row struts and gaps.
        hskip_before_and_after: Option<bool>,
        /// Add three points of separation between successive rows.
        add_jot: Option<bool>,
        /// Multiplier for the standard 12-point row strut.
        arraystretch: f64,
    },
    /// End the current line of a multiline expression.
    Cr {
        /// Extra vertical space before the next line.
        size: Option<Measurement>,
    },
    /// An empty element with no ink, dimensions or spacing class.
    Internal {},
    /// Horizontal brace or bracket spanning a base expression.
    HorizBrace {
        /// A name ending in `bracket` selects a bracket instead of a brace.
        label: String,
        /// Place the decoration above the base when true, below it otherwise.
        is_over: bool,
        /// Expression whose width the decoration spans.
        base: Box<Node>,
    },
    /// Enclose or strike through a mathematical expression.
    Enclose {
        /// Resolved decoration name, for example `\slashed` or `\centernot`.
        label: String,
        /// Expression to decorate.
        body: Box<Node>,
    },
    /// Overlay a visible expression without advancing the horizontal position.
    Lap {
        /// Position relative to the zero-width anchor.
        alignment: Overlap,
        /// Expression to draw at the selected offset.
        body: Box<Node>,
    },
    /// Choose one expression for the current style, including cramped styles.
    MathChoice {
        /// Displayed formula branch.
        display: Vec<Node>,
        /// Inline formula branch.
        text: Vec<Node>,
        /// First-level script branch.
        script: Vec<Node>,
        /// Nested script branch.
        scriptscript: Vec<Node>,
    },
    /// Center an expression vertically on the current math axis.
    VCenter {
        /// Box whose combined height and depth is preserved.
        body: Box<Node>,
    },
    /// Extensible relation with an upper label and an optional lower label.
    XArrow {
        /// Shaft and head design.
        kind: Arrow,
        /// Label above the shaft.
        body: Box<Node>,
        /// Label below the shaft, if present.
        below: Option<Box<Node>>,
    },
    /// Simulate bold by overlaying a second copy shifted 0.02 em to the right.
    Pmb {
        /// Spacing class with the same names as [`Self::MClass`].
        mclass: String,
        /// Expression drawn twice with its original advance.
        body: Vec<Node>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_glyphs_preserve_the_codepoint_without_inferring_a_variant() {
        for ch in ['|', '○', '𝑥', 'λ', '中'] {
            let glyph = Glyph::new(ch);
            assert_eq!(glyph.ch, ch);
            assert_eq!(glyph.variant, Variant::Normal);
        }
    }

    #[test]
    fn all_length_units_allow_signed_finite_distances() {
        use Measurement::*;
        for unit in [Em, Mu, Ex, Pt] {
            for n in [-1., 0., 0.125, f64::MAX] {
                assert!(unit(n).is_finite());
            }
            for n in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
                assert!(!unit(n).is_finite());
            }
        }
    }
}
