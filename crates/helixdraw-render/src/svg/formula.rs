//! SVG paths use unrounded em coordinates until the final conversion to pixels.
use crate::ir::{
    MathDraw as DisplayItem, MathLayout as DisplayList, MathPath as PathCommand,
    Rgba as Color,
    font::math::{Faces, FontId, glyph_slot},
};
use std::fmt::Write;

/// A typeset formula, ready to be dropped into an SVG document.
pub struct Fragment {
    /// Inner markup: paths, text and rules, in the fragment's own viewport.
    pub body: String,
    /// That viewport, as `left`, `top`, `width`, `height` in logical pixels.
    ///
    /// The units are the figure's own — a formula is laid out at its final size,
    /// never scaled on the way in — so a writer only has to move this corner to
    /// the place the caller asked for. The engine's `width`/`height` attributes
    /// are not used for this: they are the same numbers printed with fewer
    /// decimals, and taking the rounded one would invent a scale of 0.99996.
    pub view_box: [f32; 4],
    /// Nominal ascent for inline layout, in pixels. A smashed formula can
    /// reserve zero ascent while its viewport still contains visible ink.
    /// Use `MathLayout::metrics(size).ascent` for the baseline in that viewport.
    pub ascent: f32,
}

#[derive(Clone, Copy)]
struct Scale {
    em: f64,
    stroke_width: f32,
}

/// Render already laid out formula commands at a given pixel size.
pub fn formula_fragment(list: &DisplayList, size: f32) -> Fragment {
    let mut body = String::new();
    write_body(&mut body, list, size, &Faces::default());
    let (left, right) = list.horizontal_overhang();
    let rounded = |n: f64| {
        format!("{:.6}", n * f64::from(size))
            .parse::<f32>()
            .unwrap()
    };
    Fragment {
        body,
        view_box: [
            rounded(-left),
            0.,
            rounded(left + list.width + right),
            rounded(list.height + list.depth),
        ],
        ascent: list.baseline as f32 * size,
    }
}

pub(super) fn write_body(
    body: &mut String,
    list: &DisplayList,
    size: f32,
    faces: &Faces<'_>,
) {
    let em = f64::from(size);
    let context = Scale {
        em,
        stroke_width: size * DisplayItem::OUTLINE_WIDTH,
    };
    for item in &list.items {
        match item {
            DisplayItem::Glyph {
                x,
                y,
                scale,
                font,
                char_code,
                color,
            } => {
                if *scale <= 0. {
                    continue;
                }
                let ch = glyph_slot(*font, *char_code);
                let face = faces.face(*font, ch);
                let px = (*x * em) as f32;
                let py = (*y * em) as f32;
                let size = (*scale * em) as f32;
                let path = face.and_then(|f| outline(f, ch, px, py, size));
                if let Some(path) = path {
                    emit_path(body, &path, color);
                } else if !system_glyph(body, ch, px, py, size, color, list.axis as f32)
                {
                    emit_glyph_text(
                        body,
                        GlyphEmit {
                            x: *x,
                            y: *y,
                            scale: *scale,
                            font: *font,
                            char_code: *char_code,
                            color,
                        },
                        context,
                    );
                }
            }
            DisplayItem::Line {
                x,
                y,
                width,
                thickness,
                color,
                dashed,
            } => emit_line(body, *x, *y, *width, *thickness, color, *dashed, context),
            DisplayItem::Rect {
                x,
                y,
                width,
                height,
                color,
            } => emit_rect(body, *x, *y, *width, *height, color, context),
            DisplayItem::Path {
                x,
                y,
                commands,
                fill,
                color,
            } => emit_path_item(body, *x, *y, commands, *fill, color, context),
        }
    }
}

struct Outline {
    first: (f32, f32),
    out: String,
    x: f32,
    y: f32,
    scale: f32,
}
impl Outline {
    fn point(&mut self, x: f32, y: f32) {
        fmt_num_to(&mut self.out, (self.x + x * self.scale) as f64);
        self.out.push(' ');
        fmt_num_to(&mut self.out, (self.y - y * self.scale) as f64);
        self.out.push(' ');
    }
}
impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        if !self.out.is_empty() {
            self.out.push(' ')
        }
        self.first = (x, y);
        self.out.push('M');
        self.point(x, y)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.out.push('L');
        self.point(x, y)
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.out.push('Q');
        self.point(a, b);
        self.point(x, y)
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.out.push('C');
        self.point(a, b);
        self.point(c, d);
        self.point(x, y)
    }
    fn close(&mut self) {
        self.line_to(self.first.0, self.first.1);
        self.out.push('Z')
    }
}
fn outline(
    face: &ttf_parser::Face,
    ch: char,
    x: f32,
    y: f32,
    em: f32,
) -> Option<String> {
    let mut builder = Outline {
        first: (0., 0.),
        out: String::new(),
        x,
        y,
        scale: em / f32::from(face.units_per_em()),
    };
    face.outline_glyph(face.glyph_index(ch)?, &mut builder)?;
    Some(builder.out)
}

/// Append `n` formatted with the legacy `fmt_num` semantics directly to `out`
/// (6 fractional digits, trailing zeros and dot trimmed; `-0` is preserved),
/// without any intermediate allocation.
fn fmt_num_to(out: &mut String, n: f64) {
    use std::fmt::Write;
    let start = out.len();
    let _ = write!(out, "{n:.6}");
    // Reproduce `s.trim_end_matches('0').trim_end_matches('.')` on the tail.
    let bytes = out.as_bytes();
    let mut end = out.len();
    while end > start + 1 && bytes[end - 1] == b'0' {
        end -= 1;
    }
    if end > start && bytes[end - 1] == b'.' {
        end -= 1;
    }
    out.truncate(end);
    // Legacy safety net: empty or bare `-` becomes `0`.
    if end == start || &out[start..end] == "-" {
        out.truncate(start);
        out.push('0');
    }
}

fn color_to_svg_into(out: &mut String, c: &Color) {
    use std::fmt::Write;
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = normalized_alpha(c.a);
    let _ = write!(out, "rgba({r},{g},{b},{a})");
}
fn normalized_alpha(alpha: f32) -> f32 {
    if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// Append `ch` with XML text escaping directly to `out`.
fn push_escaped_char(out: &mut String, ch: char) {
    match ch {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        _ => out.push(ch),
    }
}

/// Position and style for a glyph without an available outline.
struct GlyphEmit<'a> {
    x: f64,
    y: f64,
    scale: f64,
    font: FontId,
    char_code: u32,
    color: &'a Color,
}
fn katex_face(font: FontId) -> (&'static str, &'static str, &'static str) {
    match font {
        FontId::MainRegular => ("KaTeX_Main", "normal", "normal"),
        FontId::MainBold => ("KaTeX_Main", "bold", "normal"),
        FontId::MainItalic => ("KaTeX_Main", "normal", "italic"),
        FontId::MainBoldItalic => ("KaTeX_Main", "bold", "italic"),
        FontId::MathItalic => ("KaTeX_Math", "normal", "italic"),
        FontId::MathBoldItalic => ("KaTeX_Math", "bold", "italic"),
        FontId::AmsRegular => ("KaTeX_AMS", "normal", "normal"),
        FontId::CaligraphicRegular => ("KaTeX_Caligraphic", "normal", "normal"),
        FontId::FrakturRegular => ("KaTeX_Fraktur", "normal", "normal"),
        FontId::FrakturBold => ("KaTeX_Fraktur", "bold", "normal"),
        FontId::SansSerifRegular => ("KaTeX_SansSerif", "normal", "normal"),
        FontId::SansSerifBold => ("KaTeX_SansSerif", "bold", "normal"),
        FontId::SansSerifItalic => ("KaTeX_SansSerif", "normal", "italic"),
        FontId::ScriptRegular => ("KaTeX_Script", "normal", "normal"),
        FontId::TypewriterRegular => ("KaTeX_Typewriter", "normal", "normal"),
        FontId::Size1Regular => ("KaTeX_Size1", "normal", "normal"),
        FontId::Size2Regular => ("KaTeX_Size2", "normal", "normal"),
        FontId::Size3Regular => ("KaTeX_Size3", "normal", "normal"),
        FontId::Size4Regular => ("KaTeX_Size4", "normal", "normal"),
        FontId::CjkRegular => ("sans-serif", "normal", "normal"),
    }
}
fn emit_glyph_text(out: &mut String, g: GlyphEmit<'_>, context: Scale) {
    let opts = context;

    let ch = char::from_u32(g.char_code).unwrap_or('\u{fffd}');
    let (family, weight, style) = katex_face(g.font);
    let fs = g.scale * opts.em;
    use std::fmt::Write;
    let _ = write!(out, r#"<text x=""#);
    fmt_num_to(out, (g.x) * opts.em);
    let _ = write!(out, r#"" y=""#);
    fmt_num_to(out, (g.y) * opts.em);
    let _ = write!(out, r#"" font-family="{family}" font-size=""#);
    fmt_num_to(out, fs);
    let _ = write!(
        out,
        r#"" font-weight="{weight}" font-style="{style}" fill=""#
    );
    color_to_svg_into(out, g.color);
    out.push('"');
    let _ = write!(out, r#" dominant-baseline="alphabetic">"#);
    push_escaped_char(out, ch);
    let _ = write!(out, "</text>");
}

#[allow(clippy::too_many_arguments)]
fn emit_line(
    out: &mut String,
    x: f64,
    y: f64,
    width: f64,
    thickness: f64,
    color: &Color,
    dashed: bool,
    context: Scale,
) {
    let opts = context;

    let em = opts.em;
    let x0 = (x) * opts.em;
    let yc = (y) * opts.em;
    let t = (thickness * em).max(1e-6);
    let w = width * em;
    use std::fmt::Write;
    if dashed {
        let _ = write!(out, r#"<line x1=""#);
        fmt_num_to(out, x0);
        let _ = write!(out, r#"" y1=""#);
        fmt_num_to(out, yc);
        let _ = write!(out, r#"" x2=""#);
        fmt_num_to(out, x0 + w);
        let _ = write!(out, r#"" y2=""#);
        fmt_num_to(out, yc);
        let _ = write!(out, r#"" stroke=""#);
        color_to_svg_into(out, color);
        out.push('"');
        let _ = write!(out, r#" stroke-width=""#);
        fmt_num_to(out, t);
        let _ = write!(out, r#"" stroke-dasharray=""#);
        fmt_num_to(out, t * f64::from(DisplayItem::DASH_FACTOR));
        let _ = write!(out, r#" "#);
        fmt_num_to(out, t * f64::from(DisplayItem::DASH_FACTOR));
        let _ = write!(out, r#""/>"#);
    } else {
        let y0 = yc - t / 2.0;
        let _ = write!(out, r#"<rect x=""#);
        fmt_num_to(out, x0);
        let _ = write!(out, r#"" y=""#);
        fmt_num_to(out, y0);
        let _ = write!(out, r#"" width=""#);
        fmt_num_to(out, w);
        let _ = write!(out, r#"" height=""#);
        fmt_num_to(out, t);
        let _ = write!(out, r#"" fill=""#);
        color_to_svg_into(out, color);
        out.push('"');
        let _ = write!(out, "/>");
    }
}

fn emit_rect(
    out: &mut String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    color: &Color,
    context: Scale,
) {
    let opts = context;

    let em = opts.em;
    let x0 = (x) * opts.em;
    let y0 = (y) * opts.em;
    let w = width * em;
    let h = height * em;
    use std::fmt::Write;
    let _ = write!(out, r#"<rect x=""#);
    fmt_num_to(out, x0);
    let _ = write!(out, r#"" y=""#);
    fmt_num_to(out, y0);
    let _ = write!(out, r#"" width=""#);
    fmt_num_to(out, w);
    let _ = write!(out, r#"" height=""#);
    fmt_num_to(out, h);
    let _ = write!(out, r#"" fill=""#);
    color_to_svg_into(out, color);
    out.push('"');
    let _ = write!(out, "/>");
}

fn path_data(out: &mut String, x: f64, y: f64, em: f64, commands: &[PathCommand]) {
    let emit = |out: &mut String, verb, args: &[f64]| {
        out.push(verb);
        for (i, &value) in args.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            fmt_num_to(out, value);
        }
    };
    for (i, cmd) in commands.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        match cmd.map_points(|dx, dy| (x + dx * em, y + dy * em)) {
            PathCommand::MoveTo { x, y } => emit(out, 'M', &[x, y]),
            PathCommand::LineTo { x, y } => emit(out, 'L', &[x, y]),
            PathCommand::CubicTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => emit(out, 'C', &[x1, y1, x2, y2, x, y]),
            PathCommand::QuadTo { x1, y1, x, y } => emit(out, 'Q', &[x1, y1, x, y]),
            PathCommand::Close => out.push('Z'),
        }
    }
}

fn emit_path_item(
    out: &mut String,
    x: f64,
    y: f64,
    commands: &[PathCommand],
    fill: bool,
    color: &Color,
    context: Scale,
) {
    if commands.is_empty() {
        return;
    }
    // Subpaths share a winding number and a single application of opacity.
    out.push_str(r#"<path d=""#);
    path_data(out, x * context.em, y * context.em, context.em, commands);
    if fill {
        out.push_str(r#"" fill=""#);
        color_to_svg_into(out, color);
        out.push_str(r#"" fill-rule="nonzero" stroke="none"/>"#);
    } else {
        let pen = DisplayItem::outline_stroke(*color, context.stroke_width);
        out.push_str(r#"" fill="none" stroke=""#);
        color_to_svg_into(out, &pen.color);
        out.push_str(r#"" stroke-width=""#);
        fmt_num_to(out, f64::from(pen.width));
        out.push('"');
        super::line_ends(out, &pen, super::fmt);
        out.push_str("/>");
    }
}

fn emit_path(out: &mut String, path: &str, color: &Color) {
    write!(out, r#"<path d="{path}" fill=""#).unwrap();
    color_to_svg_into(out, color);
    out.push_str(r#"" fill-rule="nonzero" stroke="none"/>"#);
}

#[cfg(target_family = "wasm")]
fn system_glyph(
    _: &mut String,
    _: char,
    _: f32,
    _: f32,
    _: f32,
    _: &Color,
    _: f32,
) -> bool {
    false
}

// Only inspect installed fonts when a formula uses a missing character.
// Keep their bytes for the lifetime of the process and keep them out of the IR.
#[cfg(not(target_family = "wasm"))]
fn system_glyph(
    out: &mut String,
    ch: char,
    x: f32,
    y: f32,
    em: f32,
    color: &Color,
    axis: f32,
) -> bool {
    use std::sync::LazyLock;
    type SystemFace = Option<(Vec<u8>, u32)>;
    fn load(candidates: &[(&str, u32)]) -> SystemFace {
        candidates.iter().find_map(|&(path, index)| {
            let data = std::fs::read(path).ok()?;
            ttf_parser::Face::parse(&data, index).ok()?;
            Some((data, index))
        })
    }
    static CJK: LazyLock<SystemFace> = LazyLock::new(|| {
        load(&[
            ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
            ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 2),
            ("/System/Library/Fonts/PingFang.ttc", 0),
            (r"C:\Windows\Fonts\msyh.ttc", 0),
        ])
    });
    static EMOJI: LazyLock<SystemFace> = LazyLock::new(|| {
        load(&[
            ("/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf", 0),
            ("/usr/share/fonts/opentype/noto/NotoColorEmoji.ttf", 0),
            ("/usr/share/fonts/noto/NotoColorEmoji.ttf", 0),
            ("/System/Library/Fonts/Apple Color Emoji.ttc", 0),
            (r"C:\Windows\Fonts\seguiemj.ttf", 0),
        ])
    });
    let emoji = matches!(ch as u32,0x1f000..=0x1faff|0x2600..=0x27bf);
    let order = if emoji {
        [&EMOJI, &CJK]
    } else {
        [&CJK, &EMOJI]
    };
    for candidate in order {
        let Some((bytes, index)) = candidate.as_ref() else {
            continue;
        };
        let Ok(face) = ttf_parser::Face::parse(bytes, *index) else {
            continue;
        };
        let Some(id) = face.glyph_index(ch) else {
            continue;
        };
        let request = if cfg!(target_os = "macos") {
            2. * em
        } else {
            em
        };
        if let Some(bitmap) = face.glyph_raster_image(id, request.round() as u16)
            && bitmap.format == ttf_parser::RasterImageFormat::PNG
        {
            let ppm = f32::from(bitmap.pixels_per_em.max(1));
            let width = f32::from(bitmap.width);
            let height = f32::from(bitmap.height);
            let mut scale = em / ppm;
            if width / ppm > 1.01 {
                scale *= ppm / width
            }
            let left = x + f32::from(bitmap.x) * scale;
            let mut top = y - (f32::from(bitmap.y) + height) * scale;
            let center = (f32::from(bitmap.y) + height / 2.) / ppm;
            top += (center - axis) * em;
            out.push_str(r#"<image href="data:image/png;base64,"#);
            super::base64::base64(bitmap.data, out);
            for (name, value) in [
                ("x", left),
                ("y", top),
                ("width", width * scale),
                ("height", height * scale),
            ] {
                write!(out, r#"" {name}=""#).unwrap();
                fmt_num_to(out, f64::from(value));
            }
            let alpha = normalized_alpha(color.a);
            if alpha < 1. {
                out.push_str(r#"" opacity=""#);
                fmt_num_to(out, f64::from(alpha));
            }
            out.push_str(r#"" preserveAspectRatio="none"/>"#);
            return true;
        }
        let advance = f32::from(face.glyph_hor_advance(id).unwrap_or_default())
            / f32::from(face.units_per_em());
        let size = if emoji && advance > 1.01 {
            em / advance
        } else {
            em
        };
        if let Some(path) = outline(&face, ch, x, y, size) {
            emit_path(out, &path, color);
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_commands_share_one_scale_and_offset() {
        use PathCommand::*;
        let mut out = String::new();
        path_data(
            &mut out,
            -2.,
            1.,
            4.,
            &[
                MoveTo { x: 0., y: 0. },
                LineTo { x: 1., y: 0. },
                QuadTo {
                    x1: 1.,
                    y1: 1.,
                    x: 2.,
                    y: 2.,
                },
                CubicTo {
                    x1: 0.,
                    y1: 0.,
                    x2: 0.25,
                    y2: 0.5,
                    x: 1.,
                    y: -1.,
                },
                Close,
            ],
        );
        assert_eq!(out, "M-2 1 L2 1 Q2 5 6 9 C-2 1 -1 3 2 -3 Z");
    }

    #[test]
    fn formula_text_fallback_escapes_content_and_keeps_the_cut() {
        let mut out = String::new();
        let color = Color::with_alpha(2., -1., 0.5, 0.25);
        for (ch, escaped) in [
            ('<', "&lt;"),
            ('>', "&gt;"),
            ('&', "&amp;"),
            ('"', "&quot;"),
            ('中', "中"),
        ] {
            out.clear();
            emit_glyph_text(
                &mut out,
                GlyphEmit {
                    x: 0.5,
                    y: 1.,
                    scale: 0.75,
                    font: FontId::MathBoldItalic,
                    char_code: ch as u32,
                    color: &color,
                },
                Scale {
                    em: 16.,
                    stroke_width: 1.,
                },
            );
            assert!(
                out.contains(r#"x="8" y="16" font-family="KaTeX_Math" font-size="12""#)
            );
            assert!(out.contains(
                r#"font-weight="bold" font-style="italic" fill="rgba(255,0,128,0.25)""#
            ));
            assert!(out.ends_with(&format!(">{escaped}</text>")));
        }
    }

    #[test]
    fn fragment_extent_includes_overhang_and_preserves_the_nominal_ascent() {
        let color = Color::rgb(0., 0., 0.);
        let list = DisplayList {
            baseline: 0.5,
            axis: 0.25,
            width: 2.,
            height: 0.75,
            depth: 0.25,
            items: vec![
                DisplayItem::Rect {
                    x: -0.25,
                    y: 0.125,
                    width: 2.75,
                    height: 0.5,
                    color,
                },
                DisplayItem::Glyph {
                    x: 0.,
                    y: 0.,
                    scale: 0.,
                    font: FontId::MainRegular,
                    char_code: 65,
                    color,
                },
                DisplayItem::Path {
                    x: 0.,
                    y: 0.,
                    commands: vec![],
                    fill: true,
                    color,
                },
            ],
        };
        let out = formula_fragment(&list, 16.);
        assert_eq!(out.view_box, [-4., 0., 44., 16.]);
        assert_eq!(out.ascent, 8.);
        assert_eq!(list.metrics(16.).ascent, 12.);
        assert_eq!(
            out.body,
            r#"<rect x="-4" y="2" width="44" height="8" fill="rgba(0,0,0,1)"/>"#
        );
    }

    #[test]
    fn missing_cjk_and_emoji_have_one_visible_representation_per_glyph() {
        let color = Color::with_alpha(1., 0., 0., 0.5);
        for ch in ['文', '🌱', '\u{0378}'] {
            let list = DisplayList {
                baseline: 0.75,
                axis: 0.25,
                width: 1.,
                height: 0.75,
                depth: 0.25,
                items: vec![DisplayItem::Glyph {
                    x: 0.,
                    y: 0.75,
                    scale: 1.,
                    font: FontId::CjkRegular,
                    char_code: ch as u32,
                    color,
                }],
            };
            let frag = formula_fragment(&list, 16.);
            assert_eq!(frag.view_box, [0., 0., 16., 16.]);
            // Installed fonts vary. Preserve the original scalar when neither
            // a bitmap nor an outline is available.
            let body = frag.body;
            if body.starts_with("<image ") {
                assert!(
                    body.contains("data:image/png;base64,")
                        && body.contains("opacity=\"0.5\"")
                );
            } else {
                assert!(body.contains("rgba(255,0,0,0.5)"));
                if body.starts_with("<text ") {
                    assert!(body.ends_with(&format!(">{ch}</text>")));
                    assert!(body.contains("font-family=\"sans-serif\""));
                } else {
                    assert!(body.starts_with("<path d=\"M"));
                }
            }
            assert_eq!(
                body.matches("<path ").count()
                    + body.matches("<image ").count()
                    + body.matches("<text ").count(),
                1
            );
        }
    }

    #[test]
    fn text_fallback_keeps_the_family_and_cut_of_every_embedded_math_face() {
        use FontId::*;
        for id in [
            MainRegular,
            MainItalic,
            MainBold,
            MainBoldItalic,
            MathItalic,
            MathBoldItalic,
            AmsRegular,
            CaligraphicRegular,
            FrakturRegular,
            FrakturBold,
            SansSerifRegular,
            SansSerifBold,
            SansSerifItalic,
            ScriptRegular,
            TypewriterRegular,
            Size1Regular,
            Size2Regular,
            Size3Regular,
            Size4Regular,
        ] {
            let (family, cut) = id.as_str().split_once('-').unwrap();
            let (name, weight, style) = katex_face(id);
            assert_eq!(name, format!("KaTeX_{family}"));
            assert_eq!(
                weight,
                if cut.contains("Bold") {
                    "bold"
                } else {
                    "normal"
                }
            );
            assert_eq!(
                style,
                if cut.contains("Italic") {
                    "italic"
                } else {
                    "normal"
                }
            );
        }
        assert_eq!(katex_face(CjkRegular), ("sans-serif", "normal", "normal"));
    }

    #[test]
    fn svg_rules_share_a_centerline_while_only_dashed_rules_use_a_stroke() {
        let color = Color::with_alpha(1., 0., 0., 0.5);
        let scale = Scale {
            em: 16.,
            stroke_width: 0.64,
        };
        let mut out = String::new();
        for dashed in [false, true] {
            emit_line(&mut out, 0.5, 0.75, 1.25, 0.125, &color, dashed, scale);
        }
        assert_eq!(
            out,
            concat!(
                r#"<rect x="8" y="11" width="20" height="2" fill="rgba(255,0,0,0.5)"/>"#,
                r#"<line x1="8" y1="12" x2="28" y2="12" stroke="rgba(255,0,0,0.5)" stroke-width="2" stroke-dasharray="6 6"/>"#,
            )
        );
        out.clear();
        emit_path_item(
            &mut out,
            0.,
            0.,
            &[
                PathCommand::MoveTo { x: 1., y: 1. },
                PathCommand::LineTo { x: 2., y: 2. },
            ],
            false,
            &color,
            scale,
        );
        assert!(
            out.contains(
                r#"fill="none" stroke="rgba(255,0,0,0.5)" stroke-width="0.64""#
            )
        );
        assert!(
            out.contains(r#"stroke-linecap="round""#)
                && out.contains(r#"stroke-linejoin="round""#)
        );
    }
}
