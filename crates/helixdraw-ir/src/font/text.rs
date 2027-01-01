use std::fmt;
use std::sync::{Arc, OnceLock};

use ttf_parser::{Face as TtfFace, GlyphId};

/// Advance taken for an ASCII character the face has no glyph for, in em.
///
/// A Latin letter is a little over half an em; a face with no glyph for one is
/// being asked about text from somewhere else. Guessing narrow is the safe
/// direction: an ASCII run that comes out short leaves air, where the ideograph
/// default of 1 em would double it.
const ASCII_ADVANCE: f32 = 0.55;

/// Printable ASCII from Noto Sans SC. Missing CJK characters use a
/// one-em advance for measurement.
const BUILTIN: &[u8] = include_bytes!("../../assets/fonts/NotoSansSC-ascii.ttf");

/// The same characters, cut at weight 700 — what a `bold` run is measured in
/// when the caller gave no bold face.
///
/// Both cuts come out of one variable font, so this is not a second typeface:
/// it is the same family at a different point on its weight axis, which is what
/// a renderer draws when it is asked for bold and has the family. The numbers
/// matter: bold letters are genuinely wider — 13% over a line of prose, twelve
/// pixels at size 16 — which is enough that a guessed width would put the next
/// colour in the wrong place.
///
/// Noto Sans SC has no leaning cut of its own; the one a `cut="italic"` run falls
/// back to is [`BUILTIN_ITALIC`].
const BUILTIN_BOLD: &[u8] =
    include_bytes!("../../assets/fonts/NotoSansSC-ascii-bold.ttf");

/// Arimo Italic matches the ASCII advances of Arial Italic. Chinese
/// characters in italic runs stay in the upright CJK face.
const BUILTIN_ITALIC: &[u8] =
    include_bytes!("../../assets/fonts/Arimo-ascii-italic.ttf");

/// That face at weight 700, the last resort for `cut="bold-italic"`.
const BUILTIN_BOLD_ITALIC: &[u8] =
    include_bytes!("../../assets/fonts/Arimo-ascii-bold-italic.ttf");

/// The serif face, cut the same way: `face="serif"` is measured in this one.
///
/// Noto Serif SC is the same family's other end — a book face beside a screen
/// face — so a figure that names a serif gets the companion of the face it
/// would otherwise have been set in, not an unrelated typeface. It is its own
/// file because the advances are its own: serif letters are narrower than sans
/// ones at the same size, and a run measured in the wrong one lands its
/// neighbours in the wrong place.
const BUILTIN_SERIF: &[u8] = include_bytes!("../../assets/fonts/NotoSerifSC-ascii.ttf");

/// That face at weight 700, for `face="serif"` with `cut="bold"`.
const BUILTIN_SERIF_BOLD: &[u8] =
    include_bytes!("../../assets/fonts/NotoSerifSC-ascii-bold.ttf");

/// The leaning serif: Tinos Italic, which is Times New Roman Italic advance for
/// advance. Same reason as [`BUILTIN_ITALIC`]: a book face that is asked to
/// lean changes to the face designed for it, and stays the width it measured.
const BUILTIN_SERIF_ITALIC: &[u8] =
    include_bytes!("../../assets/fonts/Tinos-ascii-italic.ttf");

/// That face at weight 700, for `face="serif"` with `cut="bold-italic"`.
const BUILTIN_SERIF_BOLD_ITALIC: &[u8] =
    include_bytes!("../../assets/fonts/Tinos-ascii-bold-italic.ttf");

/// A face to measure text in: its bytes plus the vertical metrics.
///
/// A family that publishes its weights as separate files can be carried whole:
/// the bold and leaning faces are optional siblings, and a run's cut picks
/// between them. Cloning shares the bytes; a face never copies a file.
#[derive(Clone)]
pub struct Font {
    bytes: Arc<[u8]>,
    upm: f32,
    ascent: f32,
    descent: f32,
    x_height: f32,
    /// The file the same family ships for `cut="bold"`, when the caller gave one.
    bold: Option<Arc<Font>>,
    /// The file the same family ships for `cut="italic"`, when the caller gave one.
    italic: Option<Arc<Font>>,
    /// The family the name table gives, for a preview to ask the system for.
    family: Option<Arc<str>>,
    /// The OS/2 weight class, 100 to 900 (400 when the table is missing).
    weight: u16,
    /// Whether the face is set leaning.
    leaning: bool,
    /// Whether the bytes are the crate's own embeddings rather than a caller's.
    builtin: bool,
}

impl fmt::Debug for Font {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Font")
            .field("bytes", &self.bytes.len())
            .field("upm", &self.upm)
            .field("ascent", &self.ascent)
            .field("descent", &self.descent)
            .field("x_height", &self.x_height)
            .finish()
    }
}

impl Font {
    /// Reads a TrueType or OpenType face from `bytes`.
    ///
    /// Copies the bytes into a shared buffer and reads vertical metrics and
    /// face metadata. Glyph advances are looked up when a character is measured.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let face = TtfFace::parse(bytes, 0).map_err(|error| error.to_string())?;
        let upm = f32::from(face.units_per_em());
        if upm <= 0.0 {
            return Err("the face has no units per em".to_string());
        }
        Ok(Self {
            bytes: Arc::from(bytes),
            upm,
            ascent: f32::from(face.ascender()) / upm,
            descent: -f32::from(face.descender()) / upm,
            x_height: read_x_height(&face, upm),
            bold: None,
            italic: None,
            family: read_family(&face).map(Arc::from),
            weight: face.weight().to_number(),
            leaning: face.is_italic(),
            builtin: false,
        })
    }

    /// Attach a companion face for bold text.
    pub fn with_bold(mut self, bold: Font) -> Self {
        self.bold = Some(Arc::new(bold));
        self
    }

    /// Attach a companion face for italic text.
    pub fn with_italic(mut self, italic: Font) -> Self {
        self.italic = Some(Arc::new(italic));
        self
    }

    /// The built-in face, for figures and tests that bring no font of their own.
    pub fn builtin() -> &'static Font {
        static FONT: OnceLock<Font> = OnceLock::new();
        FONT.get_or_init(|| embedded(BUILTIN))
    }

    /// [`Font::builtin`] as a shared handle, for a figure's default.
    pub fn builtin_arc() -> Arc<Font> {
        static FONT: OnceLock<Arc<Font>> = OnceLock::new();
        FONT.get_or_init(|| Arc::new(Font::builtin().clone()))
            .clone()
    }

    /// The built-in face's bold cut, for runs set in `bold`.
    pub fn builtin_bold() -> &'static Font {
        static FONT: OnceLock<Font> = OnceLock::new();
        FONT.get_or_init(|| embedded(BUILTIN_BOLD))
    }

    /// The built-in serif face, for `face="serif"`.
    pub fn builtin_serif() -> &'static Font {
        static FONT: OnceLock<Font> = OnceLock::new();
        FONT.get_or_init(|| embedded(BUILTIN_SERIF))
    }

    /// That face at weight 700.
    pub fn builtin_serif_bold() -> &'static Font {
        static FONT: OnceLock<Font> = OnceLock::new();
        FONT.get_or_init(|| embedded(BUILTIN_SERIF_BOLD))
    }

    /// The leaning cut, for `cut="italic"`.
    pub fn builtin_italic() -> &'static Font {
        static FONT: OnceLock<Font> = OnceLock::new();
        FONT.get_or_init(|| embedded(BUILTIN_ITALIC))
    }

    /// That face at weight 700, the last resort for `cut="bold-italic"`.
    pub fn builtin_bold_italic() -> &'static Font {
        static FONT: OnceLock<Font> = OnceLock::new();
        FONT.get_or_init(|| embedded(BUILTIN_BOLD_ITALIC))
    }

    /// The leaning serif, for `face="serif"` with `cut="italic"`.
    pub fn builtin_serif_italic() -> &'static Font {
        static FONT: OnceLock<Font> = OnceLock::new();
        FONT.get_or_init(|| embedded(BUILTIN_SERIF_ITALIC))
    }

    /// That face at weight 700.
    pub fn builtin_serif_bold_italic() -> &'static Font {
        static FONT: OnceLock<Font> = OnceLock::new();
        FONT.get_or_init(|| embedded(BUILTIN_SERIF_BOLD_ITALIC))
    }

    fn glyph_advance(&self, ch: char) -> Option<f32> {
        let face = face(self)?;
        glyph_advance(&face, self.upm, ch)
    }

    /// Advance width of one character, in em.
    ///
    /// The face's own number when it has a glyph; otherwise the ASCII guess or
    /// one em.
    pub fn advance(&self, ch: char) -> f32 {
        self.advance_in(face(self).as_ref(), ch)
    }

    /// Whether `ch` has a glyph with an advance from the font itself.
    pub fn measured(&self, ch: char) -> bool {
        self.glyph_advance(ch).is_some()
    }

    /// How wide `text` is when it is set at `size`, in logical pixels.
    ///
    /// The sum of advances: no kerning.
    pub fn width(&self, text: &str, size: f32) -> f32 {
        self.extend_em(face(self).as_ref(), 0., text) * size
    }

    pub(crate) fn extend_em(
        &self,
        face: Option<&TtfFace<'_>>,
        start: f32,
        text: &str,
    ) -> f32 {
        text.chars()
            .fold(start, |em, ch| em + self.advance_in(face, ch))
    }

    pub(crate) fn advance_in(&self, face: Option<&TtfFace<'_>>, ch: char) -> f32 {
        face.and_then(|face| glyph_advance(face, self.upm, ch))
            .unwrap_or_else(|| fallback_advance(ch))
    }

    /// Distance from the baseline up to the top of the line, in em.
    pub fn ascent(&self) -> f32 {
        self.ascent
    }

    /// Distance from the baseline down to the bottom of the line, in em.
    pub fn descent(&self) -> f32 {
        self.descent
    }

    /// Height of a lower-case `x`, in em: what `1ex` is worth in this face.
    ///
    /// The face's own number from `OS/2`, which is where a typesetter keeps it;
    /// a face too old to carry one answers half the ascent, the stand-in used
    /// wherever the number is unknown. It is not the same as half the line
    /// height: `mid` is a word about lower-case letters, and what hangs below
    /// the baseline has nothing to do with where their tops are.
    pub fn x_height(&self) -> f32 {
        self.x_height
    }

    /// Half the drop from the ascent to the descent, in em.
    pub fn half(&self) -> f32 {
        (self.ascent - self.descent) * 0.5
    }
}

/// Advance in em for a glyph already resolved by the caller. Use the same
/// estimate as [`Font::advance`] if the face lacks a horizontal advance.
pub fn glyph_width(face: &TtfFace<'_>, id: GlyphId, ch: char) -> f32 {
    advance_by_id(face, f32::from(face.units_per_em()), id)
        .unwrap_or_else(|| fallback_advance(ch))
}

fn fallback_advance(ch: char) -> f32 {
    if ch.is_ascii() { ASCII_ADVANCE } else { 1.0 }
}

fn glyph_advance(face: &TtfFace<'_>, upm: f32, ch: char) -> Option<f32> {
    advance_by_id(face, upm, face.glyph_index(ch)?)
}

fn advance_by_id(face: &TtfFace<'_>, upm: f32, id: GlyphId) -> Option<f32> {
    Some(f32::from(face.glyph_hor_advance(id)?) / upm)
}

/// The face's x-height in em, or half its ascent when the face does not say.
///
/// `OS/2` carries `sxHeight` from version 2 on; a face without it is old enough
/// that nothing else in it is a better answer. Zero is treated as unknown too:
/// a table that is present but empty is not a measurement.
fn read_x_height(face: &TtfFace<'_>, upm: f32) -> f32 {
    match face.x_height() {
        Some(h) if h > 0 => f32::from(h) / upm,
        _ => f32::from(face.ascender()) / upm * 0.5,
    }
}

/// One of the crate's own faces, marked so a preview leaves it on the stack.
fn embedded(bytes: &'static [u8]) -> Font {
    let mut font =
        Font::from_bytes(bytes).expect("a built-in face is a valid TrueType font");
    font.builtin = true;
    font
}

/// The family name a preview can ask the system for.
///
/// The typographic family (`name` 16) groups the weights; without it the legacy
/// family (1) does. An English record (language `0x409`) wins over a localized
/// one, because that is the name CSS pages usually use; a face with no name
/// table answers `None` and the caller keeps its fallback stack.
fn read_family(face: &TtfFace<'_>) -> Option<String> {
    let mut best: Option<(bool, bool, String)> = None;
    for name in face.names() {
        if (name.name_id != 1 && name.name_id != 16) || !name.is_unicode() {
            continue;
        }
        let Some(value) = name.to_string() else {
            continue;
        };
        let rank = (name.name_id == 16, name.language_id == 0x409);
        if best
            .as_ref()
            .is_none_or(|(typographic, english, _)| rank > (*typographic, *english))
        {
            best = Some((rank.0, rank.1, value));
        }
    }
    best.map(|(_, _, value)| value)
}

/// Advance width of one character in the built-in face, in em.
pub fn advance(ch: char) -> f32 {
    Font::builtin().advance(ch)
}

/// Whether the built-in face has a glyph for `ch`.
pub fn measured(ch: char) -> bool {
    Font::builtin().measured(ch)
}

/// How wide a run is in the built-in face when it is set at `size`, in pixels.
pub fn text_width(text: &str, size: f32) -> f32 {
    Font::builtin().width(text, size)
}

/// Distance from the baseline up to the top of the line, in em.
pub fn ascent() -> f32 {
    Font::builtin().ascent()
}

/// Distance from the baseline down to the bottom of the line, in em.
pub fn descent() -> f32 {
    Font::builtin().descent()
}

/// Height of a lower-case `x` in the built-in face, in em.
pub fn x_height() -> f32 {
    Font::builtin().x_height()
}

/// Which cut of the prose face a run is set in: its weight, and whether it leans.
///
/// Two axes, four values. `bold italic` is a real combination and a writer will
/// ask for it, so it is spelled as one value rather than as two flags that can
/// drift apart: every place that asks "how wide is this" asks the cut.
///
/// Both axes change the face, and both change the room the words take. `bold`
/// is the same family at another point on its weight axis; `italic` is another
/// family, because the upright ones here have no face that leans. A leaning run
/// therefore has its own advances, and is measured in the face it will be drawn
/// in — see `BUILTIN_ITALIC` for why it is a different typeface and why that
/// is the same answer a book gives.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Cut {
    /// Upright, regular weight: everything a figure said before this existed.
    #[default]
    Plain,
    /// A second face, wider than the upright one.
    Bold,
    /// The face designed for leaning: another typeface, not a slant.
    Italic,
    /// Both: the leaning face's bold cut.
    BoldItalic,
}

impl Cut {
    /// The cut made of these two answers.
    pub fn new(bold: bool, italic: bool) -> Self {
        match (bold, italic) {
            (false, false) => Cut::Plain,
            (true, false) => Cut::Bold,
            (false, true) => Cut::Italic,
            (true, true) => Cut::BoldItalic,
        }
    }

    /// Parse a supported cut name.
    pub fn from_word(word: &str) -> Option<Self> {
        match word {
            "plain" => Some(Cut::Plain),
            "bold" => Some(Cut::Bold),
            "italic" => Some(Cut::Italic),
            "bold-italic" => Some(Cut::BoldItalic),
            _ => None,
        }
    }

    /// Whether the words are set heavier than the prose around them.
    pub fn bold(self) -> bool {
        matches!(self, Cut::Bold | Cut::BoldItalic)
    }

    /// Whether the words lean.
    pub fn italic(self) -> bool {
        matches!(self, Cut::Italic | Cut::BoldItalic)
    }

    /// The face these words are set in.
    ///
    /// Plain text keeps whatever face the figure brought. A bold or leaning run
    /// takes the file the same family ships for that cut, if the caller gave
    /// one — most CJK families publish each weight as its own file, so the
    /// caller is the only one who knows which weight "bold" means. Without it
    /// the crate's own face answers, which is what an ASCII figure wants.
    ///
    /// `bold-italic` has no file of its own: it leans in the italic face, or
    /// stands upright in the bold one when that is all there is. Making a
    /// leaning face bolder would mean drawing a second set of outlines.
    pub(crate) fn face(self, font: &Font) -> &Font {
        match (self.bold(), self.italic()) {
            (false, false) => font,
            (true, false) => {
                font.bold.as_deref().unwrap_or_else(|| Font::builtin_bold())
            }
            (false, true) => font
                .italic
                .as_deref()
                .unwrap_or_else(|| Font::builtin_italic()),
            (true, true) => font
                .italic
                .as_deref()
                .or(font.bold.as_deref())
                .unwrap_or_else(|| Font::builtin_bold_italic()),
        }
    }
}

/// The faces a figure's text can be set in.
///
/// The first is the UI face the caller brings; the other two are the crate's
/// own, because they are the two a *diagram* needs and a caller's face is the
/// wrong answer for both. A monospaced face has every glyph the same width —
/// digits under a tick that do not wander when the number changes are half of
/// what an axis is. A serif face is a book face: the words in a box that is
/// being quoted from somewhere else read as a quotation, which is what TikZ's
/// `\itshape` and `\ttfamily` are asked for in the tutorial that draws a
/// grammar diagram.
///
/// Only `Ui` comes from the figure's own font. `Mono` is a table of constants;
/// `Serif` is the companion cut of the same family, measured from its own file
/// because serif advances are not the sans ones.
///
/// A leaning run is measured in another face, but only for width. Ascent and
/// descent stay the upright face's: the spacing of a line belongs to the
/// paragraph the run sits in, so a leaning word does not make its neighbours
/// stand further apart.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Face {
    /// The UI face: prose, labels, names.
    #[default]
    Ui,
    /// The monospaced face: numbers, residues, ids.
    Mono,
    /// The serif face: quoted words, the names a book sets in roman.
    Serif,
}
impl Face {
    /// The face a written word names, or `None` for any other word.
    pub fn from_word(word: &str) -> Option<Self> {
        match word {
            "sans" => Some(Face::Ui),
            "mono" => Some(Face::Mono),
            "serif" => Some(Face::Serif),
            _ => None,
        }
    }

    /// The word a face is written with.
    pub fn word(self) -> &'static str {
        match self {
            Face::Ui => "sans",
            Face::Mono => "mono",
            Face::Serif => "serif",
        }
    }
}

impl Face {
    /// Fixed cell width in em, shared with the SVG monospace stack.
    /// The embedded Liberation Mono outlines round it to whole font units.
    pub(crate) const MONO_ADVANCE: f32 = 0.600;
    /// Ascent of the fixed grid in em.
    const MONO_ASCENT: f32 = 0.935;
    /// Descent of the fixed grid in em.
    const MONO_DESCENT: f32 = 0.265;

    /// How wide `text` is at `size` in this cut, in logical pixels.
    pub fn width(self, font: &Font, cut: Cut, text: &str, size: f32) -> f32 {
        match file(self, font, cut) {
            Some(file) => file.width(text, size),
            None => text.chars().count() as f32 * Self::MONO_ADVANCE * size,
        }
    }

    /// Advance of one character, in em.
    pub fn advance(self, font: &Font, ch: char) -> f32 {
        match self {
            Face::Ui => font.advance(ch),
            Face::Mono => Self::MONO_ADVANCE,
            Face::Serif => Font::builtin_serif().advance(ch),
        }
    }

    /// Half the drop from the ascent to the descent, in em.
    ///
    /// How far the middle of a line sits above its baseline — the one number a
    /// drawing needs to put a word's centre on a line rather than guessing.
    /// `anchor="center"` is this shift, and a figure that centres two runs of
    /// different sizes on one line asks for the number instead.
    pub fn half(self, font: &Font) -> f32 {
        (self.ascent(font) - self.descent(font)) * 0.5
    }

    /// Distance from the baseline up to the top of the line, in em.
    pub fn ascent(self, font: &Font) -> f32 {
        match self {
            Face::Ui => font.ascent(),
            Face::Mono => Self::MONO_ASCENT,
            Face::Serif => Font::builtin_serif().ascent(),
        }
    }

    /// Height of a lower-case `x`, in em: what a `mid` anchor is measured from.
    ///
    /// The monospaced face has no file here — its numbers are this table — so
    /// it answers with the same stand-in a face without `OS/2` gets, half its
    /// ascent. The two faces that do have files answer from their own.
    pub fn x_height(self, font: &Font) -> f32 {
        match self {
            Face::Ui => font.x_height(),
            Face::Mono => Self::MONO_ASCENT * 0.5,
            Face::Serif => Font::builtin_serif().x_height(),
        }
    }

    /// Distance from the baseline down to the bottom of the line, in em.
    pub fn descent(self, font: &Font) -> f32 {
        match self {
            Face::Ui => font.descent(),
            Face::Mono => Self::MONO_DESCENT,
            Face::Serif => Font::builtin_serif().descent(),
        }
    }
}

/// Compare the complete family before sharing embedded PDF fonts.
pub fn same_faces(font: &Font, other: &Font) -> bool {
    fn same(a: &Option<Arc<Font>>, b: &Option<Arc<Font>>) -> bool {
        match (a, b) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y) || same_faces(x, y),
            (None, None) => true,
            _ => false,
        }
    }
    (Arc::ptr_eq(&font.bytes, &other.bytes) || font.bytes == other.bytes)
        && font.builtin == other.builtin
        && same(&font.bold, &other.bold)
        && same(&font.italic, &other.italic)
}

/// Parse the first face of the supplied font, or return `None` on failure.
pub fn face(font: &Font) -> Option<TtfFace<'_>> {
    TtfFace::parse(&font.bytes, 0).ok()
}

/// The face's own file, for a writer that embeds it.
pub fn bytes(font: &Font) -> &[u8] {
    &font.bytes
}

/// The family the name table gives, for a preview to ask the system for.
pub fn family(font: &Font) -> Option<&str> {
    font.family.as_deref()
}

/// The OS/2 weight class, 100 to 900 (400 when the table is missing).
pub fn weight(font: &Font) -> u16 {
    font.weight
}

/// Whether the face is set leaning.
pub fn is_italic(font: &Font) -> bool {
    font.leaning
}

/// Whether the bytes came with the crate rather than from the caller.
pub fn is_builtin(font: &Font) -> bool {
    font.builtin
}

/// Mono uses a fixed grid. Its drawing depends on the output format.
pub fn file(kind: Face, font: &Font, cut: Cut) -> Option<&Font> {
    match kind {
        Face::Ui => Some(cut.face(font)),
        Face::Mono => None,
        Face::Serif => Some(match (cut.bold(), cut.italic()) {
            (false, false) => Font::builtin_serif(),
            (true, false) => Font::builtin_serif_bold(),
            (false, true) => Font::builtin_serif_italic(),
            (true, true) => Font::builtin_serif_bold_italic(),
        }),
    }
}

/// Return the file used for glyph outlines, including the bundled ASCII
/// outlines for the fixed-width grid of [`Face::Mono`].
pub fn outline_bytes(kind: Face, font: &Font, cut: Cut) -> &[u8] {
    if let Some(file) = file(kind, font, cut) {
        return bytes(file);
    }
    // The monospaced outlines use the same fixed grid as the text metrics.
    match cut {
        Cut::Plain => include_bytes!("../../assets/fonts/HxsMono-ascii.ttf"),
        Cut::Bold => include_bytes!("../../assets/fonts/HxsMono-ascii-bold.ttf"),
        Cut::Italic => include_bytes!("../../assets/fonts/HxsMono-ascii-italic.ttf"),
        Cut::BoldItalic => {
            include_bytes!("../../assets/fonts/HxsMono-ascii-bold-italic.ttf")
        }
    }
}

/// Parse the selected face at its default variation coordinates for measurement.
pub fn metrics_font(kind: Face, font: &Font, cut: Cut) -> Result<TtfFace<'_>, String> {
    TtfFace::parse(outline_bytes(kind, font, cut), 0)
        .map_err(|_| format!("cannot read {kind:?} {cut:?} font"))
}

/// Select outlines for drawing. A plain bundled variable face uses weight
/// 400, which can differ from the file's default weight.
pub fn outline_font(kind: Face, font: &Font, cut: Cut) -> Result<TtfFace<'_>, String> {
    let mut face = metrics_font(kind, font, cut)?;
    // The bundled Noto faces start at 100 and 200. Match CSS normal.
    if cut == Cut::Plain
        && file(kind, font, cut).is_some_and(is_builtin)
        && face.is_variable()
    {
        face.set_variation(ttf_parser::Tag::from_bytes(b"wght"), 400.)
            .ok_or("cannot select regular font weight")?;
    }
    Ok(face)
}

#[test]
fn regular_outline_uses_the_css_normal_weight() {
    for face in [Face::Ui, Face::Serif] {
        let font = Font::builtin();
        let mut expected =
            TtfFace::parse(outline_bytes(face, font, Cut::Plain), 0).unwrap();
        expected
            .set_variation(ttf_parser::Tag::from_bytes(b"wght"), 400.)
            .unwrap();
        let actual = outline_font(face, font, Cut::Plain).unwrap();
        assert_eq!(
            actual.variation_coordinates(),
            expected.variation_coordinates()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_round_trip_and_all_cuts_provide_printable_ascii_outlines() {
        let font = Font::builtin();
        for face in [Face::Ui, Face::Serif, Face::Mono] {
            assert_eq!(Face::from_word(face.word()), Some(face));
            for word in ["plain", "bold", "italic", "bold-italic"] {
                let cut = Cut::from_word(word).unwrap();
                assert_eq!(cut, Cut::new(cut.bold(), cut.italic()));
                let outline = outline_font(face, font, cut).unwrap();
                for ch in ' '..='~' {
                    let id = outline
                        .glyph_index(ch)
                        .unwrap_or_else(|| panic!("{face:?} {cut:?} {ch}"));
                    assert!(outline.glyph_hor_advance(id).unwrap() > 0);
                    if ch != ' ' {
                        assert!(
                            outline.glyph_bounding_box(id).is_some(),
                            "{face:?} {cut:?} {ch}"
                        );
                    }
                }
            }
        }
        assert_eq!(Face::from_word("unknown"), None);
        assert_eq!(Cut::from_word("thin"), None);
    }

    #[test]
    fn missing_characters_use_distinct_advances_and_do_not_count_as_measured() {
        assert!(Font::from_bytes(&BUILTIN[..16]).is_err());
        let f = Font::builtin_arc();
        assert!(is_builtin(&f) && measured('A'));
        assert!(!measured('中') && !f.measured('\0'));
        assert_eq!(advance('中'), 1.);
        assert_eq!(f.advance('\0'), 0.55);
        assert_eq!(text_width("A中", 10.), (advance('A') + 1.) * 10.);
        assert_eq!(
            (ascent(), descent(), x_height()),
            (f.ascent(), f.descent(), f.x_height())
        );
        let ttf = face(&f).unwrap();
        assert_eq!(glyph_width(&ttf, GlyphId(u16::MAX), '中'), 1.);
        assert_eq!(glyph_width(&ttf, GlyphId(u16::MAX), 'A'), 0.55);
    }

    #[test]
    fn equality_includes_attached_cuts_and_builtin_status() {
        let make = || Font::from_bytes(BUILTIN).unwrap();
        let a = make();
        let b = make();
        assert!(same_faces(&a, &b));
        assert!(!same_faces(&a, Font::builtin()));
        let a = a.with_italic(Font::builtin_italic().clone());
        assert!(!same_faces(&a, &b));
        let b = b.with_italic(Font::builtin_italic().clone());
        assert!(same_faces(&a, &b));
        assert!(is_italic(Cut::BoldItalic.face(&b)));
        assert!(family(&a).is_some());
        let b = b.with_bold(Font::builtin_bold().clone());
        assert!(!same_faces(&a, &b));
        assert_eq!(weight(Cut::Bold.face(&b)), 700);
    }
}
