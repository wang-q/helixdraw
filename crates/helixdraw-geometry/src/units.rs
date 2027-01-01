//! Lengths use 60 logical pixels per centimetre, or 152.4 per inch.

/// One TeX point in logical pixels.
///
/// TeX's point is 1/72.27 of an inch and an inch is 2.54cm, so a point is
/// `60 × 2.54 ÷ 72.27` = 2.1088 pixels. PGF writes the named line widths, the
/// dash patterns, the decoration segments and the size of the two drawn arrow
/// heads in points; they all come through here.
pub const PT: f32 = 60.0 * 2.54 / 72.27;

/// One millimetre in logical pixels: sixty to the centimetre.
pub const MM: f32 = 6.0;
