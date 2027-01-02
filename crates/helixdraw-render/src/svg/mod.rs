//! SVG and HTML output for resolved drawings.
//!
//! Text uses a system font stack by default. Callers may also embed fonts,
//! include subsets, or convert text to outlines.

use super::{FADE_SOLID, ball_stops};
use crate::scatter::{Batch, Scatter};
use helixdraw_ir::font as fonts;
use std::borrow::Cow;
mod base64;
mod embed;
mod outline;
mod subset;

/// Embed only the TrueType glyphs used by selectable text.
pub fn to_svg_with_subsets(fig: Drawing<'_>) -> Result<String, String> {
    let mut fonts = embed::Fonts::default();
    fonts.subsets = Some(Vec::new());
    write_svg(fig, TextMode::Embed(fonts))
}

/// Wrap an SVG with embedded TrueType subsets in an HTML page.
pub fn to_html_with_subsets(fig: Drawing<'_>, title: &str) -> Result<String, String> {
    html(title, to_svg_with_subsets(fig)?)
}

use crate::font::{Cut, Face, Font};
use crate::geom;
use crate::ir::{
    Anchor, Arrow, Bounds, Cap, Drawing, Fading, FillRule, Item, Join, P, Paint,
    PaintPass, Rgba, Seg, Stroke, Style, Tile,
};
mod formula;
use crate::tips;
use crate::units::{MM, PT};
pub use formula::{Fragment, formula_fragment};

const FONT_STACK: &str =
    "Noto Sans SC, Source Han Sans SC, PingFang SC, Segoe UI, sans-serif";
/// The stack a leaning run is drawn with: a face that has an italic cut, first.
///
/// Noto Sans SC has none, and a browser asked to lean it invents an oblique
/// while resvg sets the run upright. Arial does have one, and Arimo — the face
/// the run was measured in — has the same advances, so naming Arial first puts
/// the letters where they were measured. Chinese characters have no glyph in
/// Arial, fall through to the CJK families, and stay upright, which is what a
/// Chinese text does with a leaning phrase.
const FONT_STACK_ITALIC: &str = "Arial, Arimo, Liberation Sans, Helvetica, \
                                 Noto Sans SC, Source Han Sans SC, PingFang SC, Segoe UI, \
                                 sans-serif";
/// The monospaced stack: the first face with a glyph wins.
const MONO_STACK: &str = "Fira Mono, DejaVu Sans Mono, ui-monospace, monospace";
/// The serif stack: the faces a box that quotes a book would be set in.
const SERIF_STACK: &str =
    "Noto Serif SC, Source Han Serif SC, Songti SC, Georgia, serif";
/// That stack with a face that has an italic cut in front, on the same argument
/// as [`FONT_STACK_ITALIC`]: Tinos Italic is Times New Roman Italic's advances.
const SERIF_STACK_ITALIC: &str = "Times New Roman, Tinos, Liberation Serif, \
                                  Noto Serif SC, Source Han Serif SC, Songti SC, Georgia, \
                                  serif";

/// Options shared by standalone SVG and inline HTML output.
#[derive(Clone, Copy, Debug, Default)]
pub struct SvgOptions {
    /// Replace text with paths and report missing glyphs.
    pub outline_text: bool,
}

/// Writes an SVG. Reports non-finite geometry, invalid XML text, failed
/// scatter exports and missing glyphs when outlining text.
pub fn to_svg_with_options(
    fig: Drawing<'_>,
    options: SvgOptions,
) -> Result<String, String> {
    let mode = if options.outline_text {
        TextMode::Outline(Default::default())
    } else {
        TextMode::System
    };
    write_svg(fig, mode)
}

/// Writes selectable SVG text with each used TTF or OTF file embedded in full.
pub fn to_svg_with_fonts(fig: Drawing<'_>) -> Result<String, String> {
    write_svg(fig, TextMode::Embed(Default::default()))
}

enum TextMode {
    System,
    Outline(outline::Outlines),
    Embed(embed::Fonts),
}

struct Writer {
    next_mask: usize,
    mode: TextMode,
    scatter: Scatter,
}

// The source-map API returns static diagnostics. Keep the original detail
// for the other entry points without treating every failure as invalid text.
enum WriteError {
    Xml(String),
    Output(Cow<'static, str>),
}

impl From<String> for WriteError {
    fn from(message: String) -> Self {
        Self::Output(message.into())
    }
}

impl WriteError {
    fn detail(self) -> String {
        match self {
            Self::Xml(message) => message,
            Self::Output(message) => message.into_owned(),
        }
    }

    fn summary(self) -> &'static str {
        match self {
            Self::Xml(_) => "invalid XML character in SVG text",
            Self::Output(Cow::Borrowed(message)) => message,
            Self::Output(Cow::Owned(_)) => "SVG export failed",
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Scope<'a> {
    children: Option<&'a [helixdraw_ir::SourceOrigin]>,
    clip: super::ClipBounds,
}

pub(crate) fn glyph(
    file: &ttf_parser::Face<'_>,
    face: Face,
    cut: Cut,
    ch: char,
) -> Result<ttf_parser::GlyphId, String> {
    file.glyph_index(ch).filter(|id| id.0 != 0).ok_or_else(|| {
        format!(
            "SVG writer: the {face:?} {cut:?} face has no glyph for `{ch}` (U+{:04X})",
            ch as u32
        )
    })
}

/// Writes a figure as an SVG document.
///
/// Output width and height are each at least one logical pixel. The caller must
/// supply valid IR; this writer does not return validation diagnostics.
///
/// # Panics
/// Panics on non-finite geometry, invalid XML text or a failed scatter export. Use
/// [`to_svg_with_options`] for unchecked IR.
pub fn to_svg(fig: Drawing<'_>) -> String {
    write_svg(fig, TextMode::System)
        .expect("expected a valid drawing and supported output options")
}

/// Give the whole figure a single accessible name, including outlined text.
///
/// Pass an unlabeled SVG or HTML document emitted by this module. The same
/// operation works with source maps, embedded fonts and print dimensions.
/// The page title and the contents of the SVG are preserved.
pub fn with_alt(mut document: String, alt: &str) -> Result<String, String> {
    crate::ir::check_text(alt)?;
    if alt.trim().is_empty() {
        return Err("SVG alternative text must not be empty".into());
    }
    let Some((_, svg)) =
        document.split_once(r#"<svg xmlns="http://www.w3.org/2000/svg""#)
    else {
        return Err("Expected an SVG or HTML document generated by HelixDraw".into());
    };
    let Some((root, _)) = svg.split_once('>') else {
        return Err("Incomplete SVG opening tag".into());
    };
    if root.contains(" aria-label=") {
        return Err("SVG already has alternative text".into());
    }
    // Character references prevent XML attribute whitespace normalization.
    let label = escape(alt).replace('\n', "&#10;").replace('\t', "&#9;");
    let end = document.len() - svg.len() + root.len();
    document.insert_str(end, &format!(r#" role="img" aria-label="{label}""#));
    Ok(document)
}

/// Writes an SVG with source-line attributes on each IR item.
///
/// `origins` must have one entry per top-level item in `fig`, and each clip
/// origin must have one child per item inside that clip. The ordinary
/// [`to_svg`] output remains unchanged and carries no source attributes.
pub fn to_svg_with_source_map(
    fig: Drawing<'_>,
    origins: &[helixdraw_ir::SourceOrigin],
) -> Result<String, &'static str> {
    if origins.len() != fig.items.len() {
        return Err("source map length must match the figure item count");
    }
    if !source_map_matches(fig.items, origins) {
        return Err("source map must match the items inside each clip");
    }
    write_document(fig, Some(origins), TextMode::System, false, |_, _| Ok(()))
        .map_err(WriteError::summary)
}

fn source_map_matches(items: &[Item], origins: &[helixdraw_ir::SourceOrigin]) -> bool {
    items.len() == origins.len()
        && items.iter().zip(origins).all(|(item, origin)| match item {
            Item::Opacity { items, .. } | Item::Clip { items, .. } => {
                source_map_matches(items, &origin.children)
            }
            _ => origin.children.is_empty(),
        })
}

fn write_origin_group(out: &mut String, origin: &helixdraw_ir::SourceOrigin) {
    out.push_str(&format!("<g data-hxs-line=\"{}\"", origin.line));
    if let Some(copy) = origin.each_copy {
        out.push_str(&format!(" data-hxs-each-copy=\"{copy}\""));
    }
    if let Some(call) = origin.usepic {
        out.push_str(&format!(" data-hxs-usepic-line=\"{}\"", call.line));
        if let Some(copy) = call.each_copy {
            out.push_str(&format!(" data-hxs-usepic-each-copy=\"{copy}\""));
        }
    }
    out.push_str(">\n");
}

/// Keep the viewBox in logical units and express the viewport in millimetres.
#[cfg(feature = "png")]
pub fn to_print_svg(
    fig: Drawing<'_>,
    images: &[(usize, &super::raster::Raster)],
) -> Result<String, String> {
    print_svg(fig, images, TextMode::System)
}

/// Print physical dimensions and embed the glyphs used by selectable labels.
#[cfg(feature = "png")]
pub fn to_print_svg_with_subsets(
    fig: Drawing<'_>,
    images: &[(usize, &super::raster::Raster)],
) -> Result<String, String> {
    let mut fonts = embed::Fonts::default();
    fonts.subsets = Some(Vec::new());
    print_svg(fig, images, TextMode::Embed(fonts))
}
#[cfg(feature = "png")]
fn print_svg(
    fig: Drawing<'_>,
    images: &[(usize, &super::raster::Raster)],
    mode: TextMode,
) -> Result<String, String> {
    if !fig.bounds.is_finite() || fig.size().0 <= 0. || fig.size().1 <= 0. {
        return Err("Invalid print bounds".into());
    }
    if images.iter().any(|(i, _)| *i > fig.items.len()) {
        return Err("Invalid raster index".into());
    }
    write_document(fig, None, mode, true, |index, out| {
        for (id, (_, r)) in images.iter().enumerate().filter(|(_, (i, _))| *i == index) {
            if let Some(clip) = r.clip {
                let (w, h) = clip.size();
                out.push_str(&format!(r#"<clipPath id="raster{id}"><rect x="{}" y="{}" width="{w}" height="{h}"/></clipPath><g clip-path="url(#raster{id})">"#,clip.min.x,-clip.max.y));
            }
            write_image(out, r)?;
            if r.clip.is_some() {
                out.push_str("</g>");
            }
        }
        Ok(())
    }).map_err(WriteError::detail)
}
#[cfg(feature = "png")]
fn write_image(out: &mut String, r: &super::raster::Raster) -> Result<(), String> {
    let [a, b, c, d, e, f] = r.matrix;
    let (b, c, f) = (-b, -c, -f);
    let sampling = if r.smooth { "auto" } else { "pixelated" };
    let bounds = r.bounds;
    let (w, h) = bounds.size();
    out.push_str(&format!(r#"<image transform="matrix({a} {b} {c} {d} {e} {f})" image-rendering="{sampling}" preserveAspectRatio="none" x="{}" y="{}" width="{w}" height="{h}" href="data:image/png;base64,"#,bounds.min.x,-bounds.max.y));
    base64::base64(&r.pixels.encode_png().map_err(|e| e.to_string())?, out);
    out.push_str("\"/>\n");
    Ok(())
}

fn write_svg(fig: Drawing<'_>, mode: TextMode) -> Result<String, String> {
    write_document(fig, None, mode, false, |_, _| Ok(())).map_err(WriteError::detail)
}
fn write_document(
    fig: Drawing<'_>,
    origins: Option<&[helixdraw_ir::SourceOrigin]>,
    mode: TextMode,
    print: bool,
    mut insert: impl FnMut(usize, &mut String) -> Result<(), String>,
) -> Result<String, WriteError> {
    if !fig.bounds.is_finite() || !fig.items.iter().all(Item::geometry_is_finite) {
        return Err(WriteError::Output("SVG writer: non-finite geometry".into()));
    }
    let xlink = if matches!(mode, TextMode::Outline(_)) {
        r#" xmlns:xlink="http://www.w3.org/1999/xlink""#
    } else {
        ""
    };
    let mut writer = Writer {
        next_mask: 0,
        mode,
        scatter: Scatter::default(),
    };
    let b = fig.bounds;
    let (w, h) = ((b.max.x - b.min.x).max(1.0), (b.max.y - b.min.y).max(1.0));
    let (width, height) = if print {
        (
            format!("{}mm", fig.size().0 / MM),
            format!("{}mm", fig.size().1 / MM),
        )
    } else {
        (w.to_string(), h.to_string())
    };
    let mut out = String::new();
    let mut defs = String::new();
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\"{xlink} viewBox=\"{} {} {} {}\" width=\"{width}\" height=\"{height}\">\n",
        fmt(b.min.x),
        fmt(-b.max.y),
        fmt(w),
        fmt(h)
    ));
    for (index, item) in fig.items.iter().enumerate() {
        insert(index, &mut out)?;
        if let Some(origins) = origins {
            let origin = &origins[index];
            write_origin_group(&mut out, origin);
            write_item(
                &mut out,
                item,
                Scope {
                    children: Some(&origin.children),
                    ..Default::default()
                },
                fig.font,
                &mut defs,
                &mut writer,
            )?;
            out.push_str("</g>\n");
        } else {
            write_item(
                &mut out,
                item,
                Scope::default(),
                fig.font,
                &mut defs,
                &mut writer,
            )?;
        }
    }
    insert(fig.items.len(), &mut out)?;
    // Shadings are named where they are used and defined once, above the
    // drawing: a `<linearGradient>` is written as it is met, and a document
    // that defined none gets no `<defs>` at all, so every figure drawn before
    // shades existed keeps its bytes.
    match writer.mode {
        TextMode::Outline(cache) => defs.push_str(&cache.defs),
        TextMode::Embed(fonts) => fonts.write(fig.font, &mut defs)?,
        TextMode::System => {}
    }
    if !defs.is_empty() {
        let at = out.find(">\n").map(|i| i + 2).unwrap_or(0);
        out.insert_str(at, &format!("<defs>\n{defs}</defs>\n"));
    }
    out.push_str("</svg>\n");
    Ok(out)
}

/// Writes a figure into a page whose background is the palette's `bg`, so the
/// browser preview uses the figure's background colour.
///
/// # Panics
/// Panics on non-finite geometry, invalid XML text in the figure or title,
/// or a failed scatter export. Use [`to_html_with_options`] for diagnostics.
pub fn to_html(fig: Drawing<'_>, title: &str) -> String {
    to_html_with_options(fig, title, SvgOptions::default())
        .expect("expected a valid drawing and supported output options")
}

/// Writes an HTML page using the given SVG options.
pub fn to_html_with_options(
    fig: Drawing<'_>,
    title: &str,
    options: SvgOptions,
) -> Result<String, String> {
    html(title, to_svg_with_options(fig, options)?)
}

/// Writes an HTML page with the same full font files as [`to_svg_with_fonts`].
pub fn to_html_with_fonts(fig: Drawing<'_>, title: &str) -> Result<String, String> {
    html(title, to_svg_with_fonts(fig)?)
}

fn html(title: &str, mut svg: String) -> Result<String, String> {
    crate::ir::check_text(title)?;
    let bg = crate::palette::get("bg")
        .unwrap_or(Rgba::rgb(0.0, 0.0, 0.0))
        .hex();
    let header = format!(
        "<!doctype html>\n<meta charset=\"utf-8\">\n<title>{}</title>\n\
         <style>\n  body {{ margin: 0; background: {bg}; display: grid; place-items: center; min-height: 100vh; }}\n  \
         svg {{ max-width: 96vw; max-height: 96vh; }}\n</style>\n",
        escape(title)
    );
    svg.insert_str(0, &header);
    Ok(svg)
}

/// Writes one item, behind a mask when its style asked for a fading.
///
/// A fading is a ramp over the *whole* item, stroke and tips included, so the
/// item is written into a holding string first and wrapped once. The ramp is
/// fitted to the item's own box — the ink box, which is the path's box grown by
/// half a line width when something is stroked, exactly the box PGF fits a
/// fading over (`pgfcoretransparency.code.tex:176-206`).
fn write_item(
    out: &mut String,
    item: &Item,
    scope: Scope<'_>,
    font: &Font,
    defs: &mut String,
    writer: &mut Writer,
) -> Result<(), WriteError> {
    let Some(style) = item.style() else {
        return write_ink(out, item, scope, font, defs, false, writer);
    };
    let path = if style.arrow == Arrow::No {
        None
    } else {
        geom::resolve(item)
    };
    let Some(fade) = style.fading else {
        write_ink(out, item, scope, font, defs, false, writer)?;
        if let Some(path) = path {
            for head in tips::arrowheads(&path, style) {
                arrowhead(out, head);
            }
        }
        return Ok(());
    };
    let (bounds, heads) = crate::faded_ink(item, font, path.as_ref());
    let Some(b) = bounds else {
        return write_ink(out, item, scope, font, defs, false, writer);
    };
    let mut body = String::new();
    write_ink(&mut body, item, scope, font, defs, false, writer)?;
    for head in heads {
        arrowhead(&mut body, head);
    }
    let n = writer.next_mask;
    writer.next_mask += 1;
    let (mask, gradient) = masked(fade, b, &format!("mask{n}"), &format!("mask{n}g"));
    defs.push_str(&gradient);
    defs.push_str(&mask);
    out.push_str(&format!("<g mask=\"url(#mask{n})\">\n{body}</g>\n"));
    Ok(())
}

fn write_ink(
    out: &mut String,
    item: &Item,
    scope: Scope<'_>,
    font: &Font,
    defs: &mut String,
    clipping: bool,
    writer: &mut Writer,
) -> Result<(), WriteError> {
    let put_shape = |out: &mut String,
                     tag: &str,
                     geometry: &str,
                     style: &Style,
                     defs: &mut String| {
        if clipping && style.fillrule == FillRule::EvenOdd {
            put(
                out,
                tag,
                &format!("{geometry} clip-rule=\"evenodd\""),
                style,
                defs,
            );
        } else {
            put(out, tag, geometry, style, defs);
        }
    };
    match item {
        Item::Markers(batch) => {
            match writer
                .scatter
                .export(batch, font, scope.clip)
                .map_err(WriteError::Output)?
            {
                Batch::Paths(paths) => {
                    for path in paths {
                        write_item(out, &path, Scope::default(), font, defs, writer)?;
                    }
                }
                #[cfg(feature = "png")]
                Batch::Image(image) => {
                    if let Some(image) = image {
                        write_image(out, &image)?;
                    }
                }
            }
        }
        // A clip is a region and what shows through it. The region is written
        // into `<clipPath>` as the ordinary element it is: SVG reads the raw
        // geometry of a clip's children and ignores their ink, so the same
        // writer serves both and a region cannot drift from the shape it names.
        Item::Opacity { items, .. } | Item::Clip { items, .. } => {
            let mut clip = scope.clip;
            if let Item::Opacity { opacity, .. } = item {
                out.push_str(&format!("<g opacity=\"{opacity}\">\n"));
            } else if let Item::Clip { region, .. } = item {
                clip = clip.within(item, font, 0.);
                let n = defs.matches("<clipPath").count() + 1;
                let mut held = String::new();
                // A clip reads its child's geometry and ignores its ink, so the
                // region goes out unadorned: a mask has no place inside a
                // `<clipPath>`.
                write_ink(
                    &mut held,
                    region,
                    Scope::default(),
                    font,
                    &mut String::new(),
                    true,
                    writer,
                )?;
                defs.push_str(&format!(
                    "<clipPath id=\"clip{n}\">\n{held}</clipPath>\n"
                ));
                out.push_str(&format!("<g clip-path=\"url(#clip{n})\">\n"));
            }
            for (index, inner) in items.iter().enumerate() {
                match scope.children.and_then(|list| list.get(index)) {
                    Some(origin) => {
                        write_origin_group(out, origin);
                        write_item(
                            out,
                            inner,
                            Scope {
                                children: Some(&origin.children),
                                clip,
                            },
                            font,
                            defs,
                            writer,
                        )?;
                        out.push_str("</g>\n");
                    }
                    None => write_item(
                        out,
                        inner,
                        Scope {
                            children: None,
                            clip,
                        },
                        font,
                        defs,
                        writer,
                    )?,
                }
            }
            out.push_str("</g>\n");
        }
        Item::Line { pts, closed, style } => {
            if pts.len() < 2 {
                return Ok(());
            }
            let fmt = path_format(pts.iter().copied().chain(closed.then_some(pts[0])));
            let mut d = format!("M {} {}", fmt(pts[0].x), fmt(-pts[0].y));
            for p in &pts[1..] {
                d.push_str(&format!(" L {} {}", fmt(p.x), fmt(-p.y)));
            }
            if *closed {
                d.push_str(" Z");
            }
            put_shape(out, "path", &format!("d=\"{d}\""), style, defs);
        }
        Item::Path { subpaths, style } => {
            if subpaths.iter().all(|sub| sub.segs.is_empty()) {
                return Ok(());
            }
            // One `M` per subpath: the pen lifts between them, and a `Z` closes
            // the subpath it ends rather than the whole `d`.
            let mut d = String::new();
            for sub in subpaths {
                if sub.segs.is_empty() {
                    continue;
                }
                let points = sub
                    .segs
                    .iter()
                    .flat_map(|seg| match *seg {
                        Seg::Line(p) => [Some(p), None, None],
                        Seg::Curve { c1, c2, to } => [Some(c1), Some(c2), Some(to)],
                    })
                    .flatten();
                let fmt = path_format(
                    std::iter::once(sub.start)
                        .chain(points)
                        .chain(sub.closed.then_some(sub.start)),
                );
                d.push_str(&format!("M {} {}", fmt(sub.start.x), fmt(-sub.start.y)));
                for seg in &sub.segs {
                    match seg {
                        Seg::Line(to) => {
                            d.push_str(&format!(" L {} {}", fmt(to.x), fmt(-to.y)));
                        }
                        Seg::Curve { c1, c2, to } => {
                            d.push_str(&format!(
                                " C {} {}, {} {}, {} {}",
                                fmt(c1.x),
                                fmt(-c1.y),
                                fmt(c2.x),
                                fmt(-c2.y),
                                fmt(to.x),
                                fmt(-to.y)
                            ));
                        }
                    }
                }
                if sub.closed {
                    d.push_str(" Z");
                }
            }
            put_shape(out, "path", &format!("d=\"{d}\""), style, defs);
        }
        Item::Curve {
            p0,
            c1,
            c2,
            p3,
            style,
        } => {
            let fmt = path_format([*p0, *c1, *c2, *p3]);
            let d = format!(
                "M {} {} C {} {}, {} {}, {} {}",
                fmt(p0.x),
                fmt(-p0.y),
                fmt(c1.x),
                fmt(-c1.y),
                fmt(c2.x),
                fmt(-c2.y),
                fmt(p3.x),
                fmt(-p3.y)
            );
            put_shape(out, "path", &format!("d=\"{d}\""), style, defs);
        }
        Item::Arc {
            center,
            r,
            from,
            to,
            style,
        } => {
            // Signed: a negative turn runs the other way, which is sweep-flag 1
            // in a frame whose y is flipped (see `fmt(-y)` below).
            let delta = to - from;
            let large = usize::from(delta.abs() > 180.0);
            let sweep = usize::from(delta < 0.0);
            let a0 = from.to_radians();
            let a1 = to.to_radians();
            let p0 = P::new(center.x + r * a0.cos(), center.y + r * a0.sin());
            let p1 = P::new(center.x + r * a1.cos(), center.y + r * a1.sin());
            let fmt = path_format([p0, p1]);
            let d = format!(
                "M {} {} A {} {} 0 {large} {sweep} {} {}",
                fmt(p0.x),
                fmt(-p0.y),
                length(*r),
                length(*r),
                fmt(p1.x),
                fmt(-p1.y)
            );
            put_shape(out, "path", &format!("d=\"{d}\""), style, defs);
        }
        Item::Wedge {
            center,
            inner,
            outer,
            from,
            to,
            style,
        } => {
            let delta = to - from;
            let large = usize::from(delta.abs() > 180.0);
            let sweep = usize::from(delta < 0.0);
            let at = |degrees: f32, r: f32| {
                let a = degrees.to_radians();
                (center.x + r * a.cos(), -(center.y + r * a.sin()))
            };
            let (ox0, oy0) = at(*from, *outer);
            let (ox1, oy1) = at(*to, *outer);
            let (ix0, iy0) = at(*from, *inner);
            let (ix1, iy1) = at(*to, *inner);
            let fmt = path_format([
                P::new(ox0, oy0),
                P::new(ox1, oy1),
                P::new(ix1, iy1),
                P::new(ix0, iy0),
                P::new(ox0, oy0),
            ]);
            let radius = |r: f32| {
                if outer - inner <= 0.01 {
                    r.to_string()
                } else {
                    length(r)
                }
            };
            // Two arcs of different radii, joined by the two radial edges. The
            // outer one runs with the angle (same sweep flag as `Arc`); the
            // inner one runs back, so its flag flips.
            let d = format!(
                "M {} {} A {r} {r} 0 {large} {sweep} {} {} L {} {} A {ri} {ri} 0 {large} {back} {} {} Z",
                fmt(ox0),
                fmt(oy0),
                fmt(ox1),
                fmt(oy1),
                fmt(ix1),
                fmt(iy1),
                fmt(ix0),
                fmt(iy0),
                r = radius(*outer),
                ri = radius(*inner),
                back = 1 - sweep
            );
            put_shape(out, "path", &format!("d=\"{d}\""), style, defs);
        }
        Item::Rect {
            min,
            max,
            radius,
            style,
        } => {
            put_shape(
                out,
                "rect",
                &format!(
                    "x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\"",
                    fmt(min.x),
                    fmt(-max.y),
                    length(max.x - min.x),
                    length(max.y - min.y),
                    length(*radius)
                ),
                style,
                defs,
            );
        }
        Item::Circle { center, r, style } => {
            put_shape(
                out,
                "circle",
                &format!(
                    "cx=\"{}\" cy=\"{}\" r=\"{}\"",
                    fmt(center.x),
                    fmt(-center.y),
                    length(*r)
                ),
                style,
                defs,
            );
        }
        Item::Ellipse {
            center,
            rx,
            ry,
            style,
        } => {
            put_shape(
                out,
                "ellipse",
                &format!(
                    "cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"",
                    fmt(center.x),
                    fmt(-center.y),
                    length(*rx),
                    length(*ry)
                ),
                style,
                defs,
            );
        }
        Item::Text {
            pos,
            anchor,
            text,
            size,
            color,
            face,
            cut,
            rotate,
            ..
        } => {
            crate::ir::check_text(text).map_err(WriteError::Xml)?;
            // A label that fails a width check can use `size=0` to hide
            // itself. Omit the invisible element entirely.
            if *size <= 0.0 {
                return Ok(());
            }
            // A face the caller handed in is named ahead of the stack, so a
            // browser that has it draws the cut the layout measured; without
            // one the stack, the cut's weight and the italic stack are all
            // there is. Mono and serif are always the crate's own faces.
            let drawn = match face {
                Face::Ui => fonts::file(Face::Ui, font, *cut)
                    .filter(|drawn| !fonts::is_builtin(drawn)),
                Face::Mono | Face::Serif => None,
            };
            let placed = item.text_placement(font).unwrap();
            let turn = if *rotate == 0.0 {
                String::new()
            } else {
                format!(
                    " transform=\"rotate({} {} {})\"",
                    fmt(-*rotate),
                    fmt(placed.center.x),
                    fmt(-placed.center.y)
                )
            };
            let family = match &mut writer.mode {
                TextMode::Outline(cache) => {
                    return cache
                        .write(out, item, font, &turn, &placed)
                        .map_err(WriteError::from);
                }
                TextMode::Embed(fonts) => fonts.register(font, *face, *cut, text)?,
                TextMode::System => {
                    let stack = match (face, cut.italic()) {
                        (Face::Ui, false) => FONT_STACK,
                        (Face::Ui, true) => FONT_STACK_ITALIC,
                        (Face::Mono, _) => MONO_STACK,
                        (Face::Serif, false) => SERIF_STACK,
                        (Face::Serif, true) => SERIF_STACK_ITALIC,
                    };
                    match drawn.and_then(fonts::family) {
                        Some(name) => format!("{name}, {stack}"),
                        None => stack.to_string(),
                    }
                }
            };
            crate::ir::check_text(&family).map_err(WriteError::Xml)?;
            // CSS fallback and variable font instances can have different
            // advances. Anchor even standalone ticks to the measured width:
            // otherwise a leading minus may fall outside the viewport.
            let fit = if text.chars().nth(1).is_some() {
                format!(
                    " textLength=\"{}\" lengthAdjust=\"spacing\"",
                    length(placed.width)
                )
            } else {
                String::new()
            };
            // A run set heavier or leaning says so. With a face of the
            // caller's the weight and the slant are the file's own — a CJK
            // family's "bold" may be a Medium at 500 — and a plain run of a
            // custom face names it too, so a preview shows the cut the PDF
            // embeds. Without one the stack's own cuts answer: 700 and
            // italic, and a plain run writes neither attribute, which keeps
            // the bytes of every built-in figure as they were.
            let heaviness = match drawn {
                Some(drawn) => {
                    let mut out = String::new();
                    if fonts::weight(drawn) != 400 {
                        out.push_str(&format!(
                            " font-weight=\"{}\"",
                            fonts::weight(drawn)
                        ));
                    }
                    if fonts::is_italic(drawn) {
                        out.push_str(" font-style=\"italic\"");
                    }
                    out
                }
                None => match (cut.bold(), cut.italic()) {
                    (false, false) => String::new(),
                    (bold, italic) => {
                        let mut out = String::new();
                        if bold {
                            out.push_str(" font-weight=\"700\"");
                        }
                        if italic {
                            out.push_str(" font-style=\"italic\"");
                        }
                        out
                    }
                },
            };
            let space =
                if text.starts_with(' ') || text.ends_with(' ') || text.contains("  ") {
                    " white-space=\"pre\""
                } else {
                    ""
                };
            out.push_str(&format!(
                "<text x=\"{}\" y=\"{}\"{turn}{fit}{space} font-family=\"{}\" font-size=\"{}\"{heaviness} fill=\"{}\" text-anchor=\"{}\">{}</text>\n",
                fmt(pos.x),
                fmt(-pos.y),
                escape(&family),
                length(*size),
                color.hex(),
                anchor_name(*anchor),
                escape(text)
            ));
        }
        Item::Math {
            pos,
            rotate,
            anchor,
            size,
            parts,
            metrics,
            ..
        } => {
            if *size <= 0.0 {
                return Ok(());
            }
            let placed = metrics.place(*pos, *anchor);
            let turn = if *rotate == 0.0 {
                String::new()
            } else {
                let c = placed.center;
                format!("rotate({} {} {}) ", fmt(-*rotate), fmt(c.x), fmt(-c.y))
            };
            out.push_str(&format!(
                "<g transform=\"{turn}translate({} {})\">",
                fmt(placed.origin.x),
                fmt(-placed.origin.y - parts.metrics(*size).ascent),
            ));
            formula::write_body(out, parts, *size, &crate::font::math::Faces::new(font));
            out.push_str("</g>\n");
        }
        Item::Point { .. } => {
            if let Some((pos, ink)) = item.dot() {
                out.push_str(&format!(
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{}\"/>\n",
                    fmt(pos.x),
                    fmt(-pos.y),
                    Item::DOT_RADIUS,
                    ink.hex()
                ));
            }
        }
    }
    Ok(())
}

/// Write one arrowhead in page coordinates.
fn arrowhead(out: &mut String, tip: tips::Arrowhead) {
    let cmds = tip.commands;
    let fmt = path_format(
        cmds.iter()
            .flat_map(|cmd| match *cmd {
                tips::Placed::Move(p) | tips::Placed::Line(p) => [Some(p), None, None],
                tips::Placed::Curve(a, b, p) => [Some(a), Some(b), Some(p)],
                tips::Placed::Close => [None; 3],
            })
            .flatten(),
    );
    let put = |d: &mut String, tag: &str, p: P| {
        d.push_str(&format!(" {tag} {} {}", fmt(p.x), fmt(-p.y)));
    };
    let mut d = String::new();
    for cmd in &cmds {
        match cmd {
            tips::Placed::Move(p) => put(&mut d, "M", *p),
            tips::Placed::Line(p) => put(&mut d, "L", *p),
            tips::Placed::Curve(a, b, p) => {
                put(&mut d, "C", *a);
                put(&mut d, "", *b);
                put(&mut d, "", *p);
            }
            tips::Placed::Close => d.push_str(" Z"),
        }
    }
    let d = d.trim_start();
    let mut attrs = String::new();
    match tip.fill {
        Some(c) => attrs.push_str(&format!(" fill=\"{}\"", c.hex())),
        None => attrs.push_str(" fill=\"none\""),
    }
    if let Some(pen) = tip.stroke {
        stroke_attrs(&mut attrs, &pen, fmt);
    }
    out.push_str(&format!("<path d=\"{d}\"{attrs}/>\n"));
}

fn put(out: &mut String, tag: &str, geom: &str, style: &Style, defs: &mut String) {
    for pass in style.paint_passes() {
        out.push_str(&format!("<{tag} {geom} {}/>\n", paint(&pass, defs)));
    }
}

/// The `<mask>` and the gradient that fills it, for a fading fitted over the box
/// `b`.
///
/// A mask is the only syntax that reaches a stroke as well as a fill, which is
/// what `path fading` does in TikZ (`tikz.code.tex:2247-2261`): the item is
/// drawn as usual and the mask decides how much of it survives. White keeps
/// ink, black drops it — SVG reads the mask's luminance unless told otherwise.
///
/// A straight ramp is opaque at the far side, gone at the near one, and half
/// faded across the middle of the box. That is what the library's stops come to
/// once PGF has fitted them: the 0bp..100bp fading picture is stretched so that
/// the box lands on 25bp..75bp, its flat quarters fall outside the box, and what
/// is left over the box is a straight line from nothing to everything
/// (`pgfcoretransparency.code.tex:176-206`). `angle` turns the whole ramp about
/// the middle of the box, in the box's own frame rather than in a circle, which
/// is what makes a turned fading run diagonally across a wide box. The circular
/// ones are fitted the same way, which is what puts their 25bp circle on the
/// box's edge.
fn masked(fade: Fading, b: Bounds, id: &str, gid: &str) -> (String, String) {
    // PGF's own floor on a box with no extent, so that a fading over a straight
    // line has a direction to run in (`pgfcoretransparency.code.tex:186-192`).
    let w = (b.max.x - b.min.x).max(0.2);
    let h = (b.max.y - b.min.y).max(0.2);
    let (cx, cy) = ((b.min.x + b.max.x) * 0.5, -(b.min.y + b.max.y) * 0.5);
    let gradient = match fade {
        Fading::Side { side, angle } => {
            // Which way the ink thins out, first in the figure's frame (where
            // the angle is counter-clockwise), then in the writer's, where y
            // points down.
            let (dx, dy) = side.toward();
            let (sin, cos) = angle.to_radians().sin_cos();
            let (ux, uy) = (dx * cos - dy * sin, -(dx * sin + dy * cos));
            // The far end of the ramp and the near one. The gradient is measured
            // in the box's own axes, so a step `u` across the box is
            // `(w·ux, h·uy)` on paper.
            let (hx, hy) = (0.5 * w * ux, 0.5 * h * uy);
            let (x0, y0) = (fmt(cx - hx), fmt(cy - hy));
            let (x1, y1) = (fmt(cx + hx), fmt(cy + hy));
            format!(
                "<linearGradient id=\"{gid}\" gradientUnits=\"userSpaceOnUse\" \
                 x1=\"{x0}\" y1=\"{y0}\" x2=\"{x1}\" y2=\"{y1}\">\
                 <stop offset=\"0\" stop-color=\"#ffffff\"/>\
                 <stop offset=\"1\" stop-color=\"#000000\"/></linearGradient>\n"
            )
        }
        // The circular ones: the fading picture's disc is the box's inscribed
        // ellipse, so the ramp runs out from the middle along both half-axes at
        // once. SVG has no ellipse for a radial gradient, but it has the
        // transform that turns a circle into one.
        Fading::Circle { solid } => {
            radial_ramp(gid, cx, cy, w, h, &[(0.0, true), (solid, true)])
        }
        // The ring: opaque at `solid`, gone at the edge, and gone again on the
        // way in — the library's three inner stops (21.25bp, 23.125bp, 25bp)
        // over its 25bp radius.
        Fading::Ring { solid } => {
            let mid = 0.5 * (solid + 1.0);
            radial_ramp(
                gid,
                cx,
                cy,
                w,
                h,
                &[(0.0, false), (solid, false), (mid, true)],
            )
        }
    };
    // The region is the box with half its larger side added all round, and the
    // rect in it is the same: the ramp is pinned to the box by the gradient's
    // own two ends, so a rect larger than the box paints nothing new — but a
    // stroke's half-width and a tip's barbs reach past the ink box, and the
    // region is what drops everything outside it. The two-pixel floor keeps a
    // flat box (a straight line's) from clipping its own stroke.
    let m = (0.5 * w.max(h)).max(2.0);
    let (rx, ry) = (b.min.x - m, -b.max.y - m);
    let (rw, rh) = (w + 2.0 * m, h + 2.0 * m);
    let mask = format!(
        "<mask id=\"{id}\" maskUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" \
         width=\"{}\" height=\"{}\">\
         <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"url(#{gid})\"/>\
         </mask>\n",
        fmt(rx),
        fmt(ry),
        length(rw),
        length(rh),
        fmt(rx),
        fmt(ry),
        length(rw),
        length(rh)
    );
    (mask, gradient)
}

/// A radial ramp inside a mask: white where the ink stays, black where it goes.
///
/// The stops are fractions of the box's half-width, so the gradient is written
/// in its own unit circle (`r="1"`) and the `gradientTransform` hands that
/// circle the box's two half-axes. A circular fading is therefore an ellipse on
/// a box that is not square, which is what PGF's fit does to it.
fn radial_ramp(
    gid: &str,
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    stops: &[(f32, bool)],
) -> String {
    let mut out = format!(
        "<radialGradient id=\"{gid}\" gradientUnits=\"userSpaceOnUse\" \
         cx=\"0\" cy=\"0\" r=\"1\" gradientTransform=\"translate({} {}) scale({} {})\">",
        fmt(cx),
        fmt(cy),
        length(0.5 * w),
        length(0.5 * h)
    );
    for (at, kept) in stops {
        out.push_str(&format!(
            "<stop offset=\"{}\" stop-color=\"{}\"/>",
            fmt(*at),
            if *kept { "#ffffff" } else { "#000000" }
        ));
    }
    out.push_str("<stop offset=\"1\" stop-color=\"#000000\"/></radialGradient>\n");
    out
}

fn paint(style: &PaintPass, defs: &mut String) -> String {
    let mut attrs = String::new();
    match style.fill {
        Some(Paint::Solid(c)) => attrs.push_str(&format!("fill=\"{}\"", c.hex())),
        Some(Paint::Shade { top, bottom, angle }) => {
            // The gradient's axis inside the shape's own box: SVG's y grows
            // downwards, so zero degrees runs from the upper edge, where `top`
            // goes, to the lower one. The ends reach far enough out to cover the
            // box along that direction, which is why they are not always on its
            // edges: 45 degrees puts them on two opposite corners.
            let (x1, y1, x2, y2) = shade_line(angle);
            let id = format!("shade{}", defs.matches("<linearGradient").count());
            defs.push_str(&format!(
                "<linearGradient id=\"{id}\" x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\">\
                 <stop offset=\"0\" stop-color=\"{}\"/>\
                 <stop offset=\"1\" stop-color=\"{}\"/></linearGradient>\n",
                top.hex(),
                bottom.hex()
            ));
            attrs.push_str(&format!("fill=\"url(#{id})\""));
        }
        // A radial ramp: the middle of the box one colour, its edge the other.
        // `r="0.5"` in the shape's own box puts the outer circle on the edge
        // midpoints, which is where PGF's 25bp stop lands, and a box that is not
        // square stretches the circle into an ellipse the same way.
        Some(Paint::Radial { center, edge }) => {
            let id = format!("radial{}", defs.matches("<radialGradient").count());
            defs.push_str(&format!(
                "<radialGradient id=\"{id}\" cx=\"0.5\" cy=\"0.5\" r=\"0.5\">\
                 <stop offset=\"0\" stop-color=\"{}\"/>\
                 <stop offset=\"1\" stop-color=\"{}\"/></radialGradient>\n",
                center.hex(),
                edge.hex()
            ));
            attrs.push_str(&format!("fill=\"url(#{id})\""));
        }
        // The ball: five stops of one colour, lit from up and to the left. The
        // light sits at (-10bp, 10bp) of a 50bp radius, so it is a fifth of the
        // half-box out from the middle both ways; the stops are the declared
        // radii over that 50bp (`tikz.code.tex:639-645`).
        Some(Paint::Ball(color)) => {
            let id = format!("radial{}", defs.matches("<radialGradient").count());
            let mut stops = String::new();
            for (at, stop) in ball_stops(color) {
                stops.push_str(&format!(
                    "<stop offset=\"{}\" stop-color=\"{}\"/>",
                    fmt(at),
                    stop.hex()
                ));
            }
            defs.push_str(&format!(
                "<radialGradient id=\"{id}\" cx=\"0.5\" cy=\"0.5\" r=\"1\" \
                 fx=\"0.3\" fy=\"0.3\">{stops}</radialGradient>\n"
            ));
            attrs.push_str(&format!("fill=\"url(#{id})\""));
        }
        // A pattern is a paint server too: one `<pattern>` per use, named as it
        // is written, the way the gradients above are.
        Some(Paint::Pattern { tile, color }) => {
            let id = format!("pat{}", defs.matches("<pattern ").count());
            defs.push_str(&pattern_def(&id, tile, color));
            attrs.push_str(&format!("fill=\"url(#{id})\""));
        }
        // A fade is the one radial paint here: solid over the middle of the
        // shape's box, thinned to nothing at its edge. No `gradientUnits`, so
        // the box it is measured in is the element's own, which is what PGF's
        // fading is stretched over as well.
        Some(Paint::Fade(c)) => {
            let id = format!("fade{}", defs.matches("<radialGradient").count());
            let hex = c.hex();
            defs.push_str(&format!(
                "<radialGradient id=\"{id}\" cx=\"0.5\" cy=\"0.5\" r=\"0.5\">\
                 <stop offset=\"0\" stop-color=\"{hex}\"/>\
                 <stop offset=\"{}\" stop-color=\"{hex}\"/>\
                 <stop offset=\"1\" stop-color=\"{hex}\" stop-opacity=\"0\"/>\
                 </radialGradient>\n",
                fmt(FADE_SOLID)
            ));
            attrs.push_str(&format!("fill=\"url(#{id})\""));
        }
        None => attrs.push_str("fill=\"none\""),
    }
    // Only a fill counts boundaries, so only a fill carries the rule. `nonzero`
    // is SVG's default and TikZ's; `evenodd` is TikZ's `even odd rule`.
    if style.fill.is_some() && style.fillrule == FillRule::EvenOdd {
        attrs.push_str(" fill-rule=\"evenodd\"");
    }
    if let Some(pen) = style.stroke {
        stroke_attrs(&mut attrs, &pen, fmt);
    }
    attrs
}

fn stroke_attrs(attrs: &mut String, style: &Stroke, fmt: fn(f32) -> String) {
    attrs.push_str(&format!(
        " stroke=\"{}\" stroke-width=\"{}\"",
        style.color.hex(),
        length(style.width)
    ));
    if let Some(dash) = style.dash {
        // `stroke-dasharray` takes the same alternating list, in the same
        // units, so the numbers go across as they are. An odd count means
        // something different to SVG — it repeats the list twice to make it
        // even — which is why `Dash` refuses one.
        let parts: Vec<String> = dash.parts().iter().map(|p| length(*p)).collect();
        attrs.push_str(&format!(" stroke-dasharray=\"{}\"", parts.join(" ")));
        // `dash phase` says how far into the pattern the path starts, which
        // is what SVG's offset counts from too, so the number is not
        // negated: TikZ's 10pt and SVG's 10 put the same 10-length first
        // dash on the path.
        if style.dashphase != 0.0 {
            attrs.push_str(&format!(
                " stroke-dashoffset=\"{}\"",
                length(style.dashphase)
            ));
        }
    }
    line_ends(attrs, style, fmt);
}

fn line_ends(attrs: &mut String, style: &Stroke, fmt: fn(f32) -> String) {
    match style.cap {
        // The cap only closes the two ends. A corner is a join, which is a
        // different question (`line join` in TikZ) and has its own answer
        // below. `butt` is SVG's default, written nowhere for the same
        // reason as the join type; TikZ calls the third one `rect`, SVG
        // `square`, and both mean half a width past the point.
        Cap::Butt => {}
        Cap::Round => attrs.push_str(" stroke-linecap=\"round\""),
        Cap::Rect => attrs.push_str(" stroke-linecap=\"square\""),
    }
    match style.join {
        // The join is SVG's default `miter` too, so the type is written
        // nowhere; the ceiling on the spike is not the same one. SVG stops
        // at four times the width, TikZ at ten (`miter limit`, initially
        // 10), and PGF's own SVG backend writes the ten out for exactly
        // this reason. Without it a five-point stroke on a sharp angle
        // would cut its tip off here and keep it there.
        Join::Miter => {
            attrs.push_str(&format!(" stroke-miterlimit=\"{}\"", fmt(style.miterlimit)));
        }
        Join::Round => attrs.push_str(" stroke-linejoin=\"round\""),
        Join::Bevel => attrs.push_str(" stroke-linejoin=\"bevel\""),
    }
}

fn anchor_name(anchor: Anchor) -> &'static str {
    match anchor {
        Anchor::West => "start",
        Anchor::Center => "middle",
        Anchor::East => "end",
    }
}

pub(crate) fn fmt(v: f32) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

// Keep the usual two decimals for reproducible output across math libraries.
// A positive dimension below half a hundredth would disappear altogether.
fn length(v: f32) -> String {
    if v.abs() <= 0.005 {
        v.to_string()
    } else {
        fmt(v)
    }
}

// Use one precision along the whole path so adjacent segments still join.
fn path_format(points: impl IntoIterator<Item = P>) -> fn(f32) -> String {
    let mut points = points.into_iter();
    let Some(first) = points.next() else {
        return fmt;
    };
    let mut prev = first;
    for p in points {
        if p != prev && (p.x - prev.x).abs() <= 0.01 && (p.y - prev.y).abs() <= 0.01 {
            return |n| n.to_string();
        }
        prev = p;
    }
    fmt
}

/// The two ends of a linear gradient inside the shape's unit box, for a sweep
/// `angle` degrees clockwise from straight down.
///
/// A gradient at an angle has to reach across the whole box along that
/// direction or the first and last colours would stop short of two corners.
/// How far the unit square reaches in a direction is `|sin| + |cos|` of it: one
/// edge width for a sweep along an edge, `√2` corner to corner, and the axis
/// runs through the box's middle so both ends are the same distance out.
fn shade_line(angle: f32) -> (String, String, String, String) {
    let (sin, cos) = angle.to_radians().sin_cos();
    let reach = 0.5 * (sin.abs() + cos.abs());
    let at = |d: f32| fmt(0.5 + d);
    (
        at(-reach * sin),
        at(-reach * cos),
        at(reach * sin),
        at(reach * cos),
    )
}

/// One `<pattern>`: a tile the size PGF gives it, drawn in the pattern's colour.
///
/// The tile is PGF's own — a step, a little picture, its lower left corner on
/// the origin — and a millimetre is six logical pixels here (the figure's sixty
/// to the centimetre), a TeX point the same `60 × 2.54 ÷ 72.27` a line width
/// uses. The numbers below are the ones in `pgflibrarypatterns.code.tex`, with
/// `y` turned over by `down`: SVG's y grows downwards, and the flip is done in
/// the numbers rather than with a `scale=1 -1` group because a `<pattern>`
/// whose tile starts at a negative `y` comes out empty in the browser this
/// project renders with. Starting the tile at `0` instead moves it a whole tile,
/// and a pavement cannot tell one tile from the next.
///
/// PGF declares each tile with a bounding box larger than its step, which is
/// how a dot on the tile's corner and a stroke on its edge come out whole: the
/// tile that owns them lets its ink spill into the neighbours. SVG clips a
/// pattern's content to the tile instead, so the picture is written at the four
/// corners of the tile — one copy per corner, the union over the lattice being
/// the picture PGF draws. A tile whose ink sits clear of its edges needs one
/// copy, and gets one.
fn pattern_def(id: &str, tile: Tile, color: Rgba) -> String {
    let (w, h, body) = match tile {
        // `dots`: a filled circle of half a point on a three-point lattice.
        Tile::Dots => {
            let step = 3.0 * PT;
            let down = |y: f32| step - y;
            let r = 0.5 * PT;
            let mut body = String::new();
            for (x, y) in [(0.0, 0.0), (step, 0.0), (0.0, step), (step, step)] {
                body.push_str(&format!(
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{}\"/>",
                    fmt(x),
                    fmt(down(y)),
                    fmt(r),
                    color.hex()
                ));
            }
            (step, step, body)
        }
        // `fivepointed stars`: a star of one millimetre's radius on a three
        // millimetre square, its five points at 18°, 162°, 306°, 90° and 234°
        // from the point one millimetre in from the tile's corner.
        Tile::Stars => {
            let step = 3.0 * MM;
            let down = |y: f32| step - y;
            let (c, r) = (MM, MM);
            let mut d = String::new();
            for (i, deg) in [18.0f32, 162.0, 306.0, 90.0, 234.0].into_iter().enumerate()
            {
                let (sin, cos) = deg.to_radians().sin_cos();
                d.push_str(&format!(
                    "{} {} {}",
                    if i == 0 { "M" } else { "L" },
                    fmt(c + r * cos),
                    fmt(down(c + r * sin))
                ));
            }
            d.push_str(" Z");
            (
                step,
                step,
                format!("<path d=\"{d}\" fill=\"{}\"/>", color.hex()),
            )
        }
        // `bricks`: two courses on a four-millimetre square, the joints of the
        // upper one over the middles of the lower one.
        Tile::Bricks => {
            let step = 4.0 * MM;
            let down = |y: f32| step - y;
            let pen = 0.8 * PT;
            let mut d = String::new();
            for (a, b) in [
                ((0.0, MM), (4.0 * MM, MM)),
                ((0.0, 3.0 * MM), (4.0 * MM, 3.0 * MM)),
                ((MM, 0.0), (MM, MM)),
                ((3.0 * MM, MM), (3.0 * MM, 3.0 * MM)),
                ((MM, 3.0 * MM), (MM, 4.0 * MM)),
            ] {
                d.push_str(&format!(
                    "M {} {} L {} {}",
                    fmt(a.0),
                    fmt(down(a.1)),
                    fmt(b.0),
                    fmt(down(b.1))
                ));
            }
            let mut body = String::new();
            for (dx, dy) in [(0.0, 0.0), (step, 0.0), (0.0, step), (step, step)] {
                body.push_str(&format!(
                    "<path transform=\"translate({} {})\" d=\"{d}\" fill=\"none\" \
                     stroke=\"{}\" stroke-width=\"{}\"/>",
                    fmt(dx),
                    fmt(dy),
                    color.hex(),
                    fmt(pen)
                ));
            }
            (step, step, body)
        }
        // `horizontal lines light blue`: the first of the two tiles that bring
        // their own colours — a hundred points wide and four high, filled with
        // two pale blue bands, the lower from 0 to 2.5pt and the upper from 2pt
        // to 4.5pt (`:201-217`). The upper band reaches half a point past the
        // tile, so the copy one tile down is what fills that half point here;
        // both bands span the full width, so no copy is needed sideways.
        Tile::LinesLightBlue => {
            let step = 4.0 * PT;
            let wide = 100.0 * PT;
            let down = |y: f32| step - y;
            // `blue!10` is the tone the tile calls its own (`Tile::backdrop`);
            // the upper band is `blue!15`, one notch deeper, which nothing else
            // needs to know. `color` is the pattern's alpha and nothing more —
            // a tile with its own colours has none to be given.
            let tint = |c: Rgba| Rgba::with_alpha(c.r, c.g, c.b, color.a);
            let lower = tint(tile.backdrop().expect("a tile with its own colors"));
            let upper = tint(Rgba::rgb(0.85, 0.85, 1.0));
            let band = |from: f32, to: f32, c: Rgba| {
                format!(
                    "<rect x=\"0\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
                    fmt(down(to)),
                    fmt(wide),
                    fmt(to - from),
                    c.hex()
                )
            };
            let mut body = String::new();
            for dy in [0.0, step] {
                body.push_str(&format!("<g transform=\"translate(0 {})\">", fmt(dy)));
                body.push_str(&band(0.0, 2.5 * PT, lower));
                body.push_str(&band(2.0 * PT, 4.5 * PT, upper));
                body.push_str("</g>");
            }
            (wide, step, body)
        }
        // `crosshatch dots light steel blue`: light steel blue over the whole
        // eight-point square, then two pairs of dots — a pale one and, half a
        // point lower, a dark one, which is what makes them look pressed in
        // (`:246-262`). The dark tone is the library's `black!50!lightsteelblue`,
        // half of the backdrop. Everything sits inside the tile, so one copy
        // does.
        Tile::DotsLightSteelBlue => {
            let step = 8.0 * PT;
            let down = |y: f32| step - y;
            let steel = Rgba::with_alpha(0.6875, 0.765625, 0.8671875, color.a);
            let dark =
                Rgba::with_alpha(steel.r * 0.5, steel.g * 0.5, steel.b * 0.5, color.a);
            // `dark!10` and `dark!70`: that colour mixed with white.
            let mix = |c: Rgba, k: f32| {
                Rgba::with_alpha(
                    c.r * k + 1.0 - k,
                    c.g * k + 1.0 - k,
                    c.b * k + 1.0 - k,
                    color.a,
                )
            };
            let mut body = format!(
                "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
                fmt(step),
                fmt(step),
                steel.hex()
            );
            // Two pairs of dots: the pale one first, the dark one half a point
            // above it.
            for (x, y) in [(2.0, 1.75), (6.0, 5.75)] {
                for (lift, c) in [(0.0, mix(dark, 0.10)), (0.5, mix(dark, 0.70))] {
                    body.push_str(&format!(
                        "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{}\"/>",
                        fmt(x * PT),
                        fmt(down((y + lift) * PT)),
                        fmt(PT),
                        c.hex()
                    ));
                }
            }
            (step, step, body)
        }
    };
    format!(
        "<pattern id=\"{id}\" patternUnits=\"userSpaceOnUse\" x=\"0\" y=\"0\" \
         width=\"{}\" height=\"{}\">{body}</pattern>\n",
        fmt(w),
        fmt(h)
    )
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#13;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
#[test]
fn html_reuses_svg_storage_when_the_header_fits() {
    let mut svg = String::with_capacity(4096);
    svg.push_str("<svg>图</svg>\n");
    let storage = svg.as_ptr();
    let page = html("A&B", svg).unwrap();
    assert!(page.contains("<title>A&amp;B</title>"));
    assert!(page.ends_with("</style>\n<svg>图</svg>\n"));
    assert_eq!(page.as_ptr(), storage);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_lengths_and_nearly_coincident_vertices_do_not_round_away() {
        assert_eq!(length(0.0004), "0.0004");
        assert_eq!(path_format([])(1.2345), "1.23");
        let a = P::new(1., 2.);
        assert_eq!(path_format([a, a])(1.2345), "1.23");
        assert_eq!(path_format([a, a.shifted(0.001, 0.)])(1.2345), "1.2345");
    }

    #[test]
    fn linear_shades_extend_to_both_edges_or_opposite_corners() {
        for (angle, coords) in [
            (0., [0.5, 0., 0.5, 1.]),
            (45., [0., 0., 1., 1.]),
            (90., [0., 0.5, 1., 0.5]),
        ] {
            let (a, b, c, d) = shade_line(angle);
            let actual = [a, b, c, d].map(|v| v.parse::<f32>().unwrap());
            assert_eq!(actual, coords, "{angle}");
        }
    }

    #[test]
    fn alt_text_requires_an_unlabeled_complete_svg_root() {
        for s in [
            "",
            r#"<svg xmlns="http://www.w3.org/2000/svg""#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" aria-label="name">"#,
        ] {
            assert!(with_alt(s.to_owned(), "new").is_err());
        }
        assert!(
            with_alt("<svg>".into(), "  ")
                .unwrap_err()
                .contains("empty")
        );
    }

    #[test]
    fn the_double_stroke_keeps_a_subpixel_phase_in_both_passes() {
        let style = Style {
            stroke: Some(Rgba::rgb(1., 0., 0.)),
            fill: Some(Paint::Solid(Rgba::rgb(0., 1., 0.))),
            fillrule: FillRule::EvenOdd,
            width: 0.001,
            core: Some(0.002),
            double: Some(Rgba::rgb(0., 0., 1.)),
            dash: crate::ir::Dash::of(&[0.002, 0.003]),
            dashphase: -0.001,
            cap: Cap::Rect,
            join: Join::Bevel,
            ..Style::default()
        };
        let mut out = String::new();
        put(
            &mut out,
            "path",
            r#"d="M1 1L2 2""#,
            &style,
            &mut String::new(),
        );
        let passes = out.lines().collect::<Vec<_>>();
        assert_eq!(passes.len(), 2);
        assert!(passes[0].contains(r##"fill="#00ff00" fill-rule="evenodd" stroke="#ff0000" stroke-width="0.004""##));
        assert!(
            passes[1].contains(r##"fill="none" stroke="#0000ff" stroke-width="0.002""##)
        );
        for pass in passes {
            assert!(pass.contains(
                r#"stroke-dasharray="0.002 0.003" stroke-dashoffset="-0.001""#
            ));
            assert!(pass.contains(r#"stroke-linecap="square" stroke-linejoin="bevel""#));
        }
    }

    const RED: Rgba = Rgba::rgb(1., 0., 0.);
    const BLUE: Rgba = Rgba::with_alpha(0., 0., 1., 0.5);

    #[test]
    fn masks_fit_the_direction_to_each_axis_of_the_ink_box() {
        use crate::ir::Side::*;
        let b = Bounds {
            min: P::new(0., 0.),
            max: P::new(90., 150.),
        };
        for (side, angle, ends) in [
            (South, 0., r#"x1="45" y1="-150" x2="45" y2="0""#),
            (North, 0., r#"x1="45" y1="0" x2="45" y2="-150""#),
            (East, 0., r#"x1="0" y1="-75" x2="90" y2="-75""#),
            (West, 0., r#"x1="90" y1="-75" x2="0" y2="-75""#),
            (East, 90., r#"x1="45" y1="0" x2="45" y2="-150""#),
            (
                South,
                45.,
                r#"x1="13.18" y1="-128.03" x2="76.82" y2="-21.97""#,
            ),
        ] {
            let (_, ramp) = masked(Fading::Side { side, angle }, b, "m", "g");
            assert!(ramp.contains(r#"gradientUnits="userSpaceOnUse""#));
            assert!(ramp.contains(ends), "{side:?} {angle}: {ramp}");
            assert!(ramp.find("#ffffff").unwrap() < ramp.find("#000000").unwrap());
        }
    }

    #[test]
    fn masks_rotate_in_drawing_space_and_cover_the_padded_ink() {
        let bounds = Bounds {
            min: P::new(-4., 2.),
            max: P::new(12., 10.),
        };
        let fade = Fading::Side {
            side: crate::ir::Side::East,
            angle: 90.,
        };
        let (mask, gradient) = masked(fade, bounds, "m", "g");
        assert!(gradient.contains(r#"x1="4" y1="-2" x2="4" y2="-10""#));
        assert!(mask.contains(r#"fill="url(#g)""#));
        assert_eq!(
            mask.matches(r#"x="-12" y="-18" width="32" height="24""#)
                .count(),
            2
        );
        for (fade, expected) in [
            (
                Fading::Circle { solid: 0.5 },
                vec![("0", "#ffffff"), ("0.5", "#ffffff"), ("1", "#000000")],
            ),
            (
                Fading::Ring { solid: 0.5 },
                vec![
                    ("0", "#000000"),
                    ("0.5", "#000000"),
                    ("0.75", "#ffffff"),
                    ("1", "#000000"),
                ],
            ),
            (
                Fading::Circle { solid: 0.85 },
                vec![("0", "#ffffff"), ("0.85", "#ffffff"), ("1", "#000000")],
            ),
            (
                Fading::Ring { solid: 0.85 },
                vec![
                    ("0", "#000000"),
                    ("0.85", "#000000"),
                    ("0.93", "#ffffff"),
                    ("1", "#000000"),
                ],
            ),
        ] {
            let (_, ramp) = masked(fade, bounds, "m", "g");
            assert!(ramp.contains("translate(4 -6) scale(8 4)"));
            let stops = ramp
                .split("<stop offset=\"")
                .skip(1)
                .map(|s| {
                    let (at, c) = s.split_once("\" stop-color=\"").unwrap();
                    (at, c.split_once('"').unwrap().0)
                })
                .collect::<Vec<_>>();
            assert_eq!(stops, expected);
        }
    }

    #[test]
    fn gradient_references_stay_unique_when_the_fill_kind_changes() {
        let mut defs = String::new();
        let mut ids = std::collections::HashSet::new();
        for (fill, kind, stops) in [
            (
                Paint::Radial {
                    center: RED,
                    edge: BLUE,
                },
                "radialGradient",
                2,
            ),
            (
                Paint::Shade {
                    top: BLUE,
                    bottom: RED,
                    angle: 90.,
                },
                "linearGradient",
                2,
            ),
            (Paint::Fade(BLUE), "radialGradient", 3),
            (Paint::Ball(RED), "radialGradient", 5),
            (
                Paint::Shade {
                    top: RED,
                    bottom: BLUE,
                    angle: 0.,
                },
                "linearGradient",
                2,
            ),
        ] {
            let previous = defs.len();
            let attrs = paint(
                &PaintPass {
                    fill: Some(fill),
                    fillrule: FillRule::NonZero,
                    stroke: None,
                },
                &mut defs,
            );
            let id = attrs
                .strip_prefix("fill=\"url(#")
                .unwrap()
                .strip_suffix(")\"")
                .unwrap();
            assert!(ids.insert(id.to_owned()));
            let def = &defs[previous..];
            assert!(def.starts_with(&format!("<{kind} id=\"{id}\" ")));
            assert_eq!(def.matches("<stop ").count(), stops);
            if let Paint::Shade { top, bottom, .. } = fill {
                assert!(
                    def.find(&top.hex()).unwrap() < def.find(&bottom.hex()).unwrap()
                );
            }
            if matches!(fill, Paint::Fade(_)) {
                assert_eq!(def.matches(r#"stop-opacity="0""#).count(), 1);
                assert_eq!(def.matches("#0000ff80").count(), 3);
            }
        }
    }

    #[test]
    fn pattern_edges_repeat_dots_and_staggered_brick_joints() {
        let dots = pattern_def("pat", Tile::Dots, RED);
        assert!(dots.contains(r#"width="6.33" height="6.33""#));
        for x in ["0", "6.33"] {
            for y in ["0", "6.33"] {
                let corner = format!(r#"cx="{x}" cy="{y}" r="1.05""#);
                assert_eq!(dots.matches(&corner).count(), 1, "{dots}");
            }
        }

        let bricks = pattern_def("pat", Tile::Bricks, RED);
        assert!(bricks.contains(r#"width="24" height="24""#));
        // Four copies, each with two beds and three staggered joints.
        for segment in [
            "M 0 18 L 24 18",
            "M 0 6 L 24 6",
            "M 6 24 L 6 18",
            "M 18 18 L 18 6",
            "M 6 6 L 6 0",
        ] {
            assert_eq!(bricks.matches(segment).count(), 4, "{bricks}");
        }
        assert_eq!(bricks.matches(r#"stroke-width="1.69""#).count(), 4);
        assert_eq!(bricks.matches(r#"fill="none""#).count(), 4);
    }

    #[test]
    fn pattern_star_points_up_in_the_reflected_three_mm_cell() {
        let star = pattern_def("pat", Tile::Stars, RED);
        assert!(star.contains(r#"width="18" height="18""#));
        assert_eq!(star.matches("L ").count(), 4);
        // The upper point (6, 12) becomes (6, 6) in SVG.
        assert!(star.contains("L 6 6L ") && star.contains(" Z\""), "{star}");
    }

    #[test]
    fn pattern_colors_keep_their_order_and_take_the_supplied_alpha() {
        let bands = pattern_def("pat", Tile::LinesLightBlue, BLUE);
        assert!(bands.contains(r#"width="210.88" height="8.44""#));
        assert_eq!(bands.matches("#e6e6ff80").count(), 2);
        assert_eq!(bands.matches("#d9d9ff80").count(), 2);

        let steel = pattern_def("pat", Tile::DotsLightSteelBlue, RED);
        assert!(steel.contains(r#"width="16.87" height="16.87""#));
        let background = steel
            .find(r##"<rect x="0" y="0" width="16.87" height="16.87" fill="#afc3dd""##)
            .unwrap();
        let light = steel.find("#eeeff1").unwrap();
        let dark = steel.find("#8a919a").unwrap();
        assert!(background < light && light < dark);
        assert_eq!(steel.matches("#eeeff1").count(), 2);
        assert_eq!(steel.matches("#8a919a").count(), 2);
    }

    #[test]
    fn pattern_tiles_keep_boundary_copies_and_use_their_own_backgrounds() {
        let mut defs = String::new();
        for (i, (tile, element, count)) in [
            (Tile::Dots, "<circle ", 4),
            (Tile::Stars, "<path ", 1),
            (Tile::Bricks, "<path ", 4),
            (Tile::LinesLightBlue, "<rect ", 4),
            (Tile::DotsLightSteelBlue, "<circle ", 4),
        ]
        .into_iter()
        .enumerate()
        {
            let prev = defs.len();
            let pass = PaintPass {
                fill: Some(Paint::Pattern { tile, color: BLUE }),
                fillrule: FillRule::NonZero,
                stroke: None,
            };
            assert_eq!(paint(&pass, &mut defs), format!(r#"fill="url(#pat{i})""#));
            let def = &defs[prev..];
            assert!(def.starts_with(&format!(
                r#"<pattern id="pat{i}" patternUnits="userSpaceOnUse""#
            )));
            assert_eq!(def.matches(element).count(), count);
            if tile.backdrop().is_some() {
                assert!(!def.contains("#0000ff80"));
                let fills = def
                    .split("fill=\"#")
                    .skip(1)
                    .map(|s| s.split_once('"').unwrap().0)
                    .collect::<Vec<_>>();
                assert_eq!(
                    fills.len(),
                    count + usize::from(tile == Tile::DotsLightSteelBlue)
                );
                assert!(
                    fills
                        .iter()
                        .all(|rgb| rgb.len() == 8 && rgb.ends_with("80"))
                );
            } else {
                assert_eq!(def.matches("#0000ff80").count(), count);
            }
        }
    }

    fn page(items: &[Item]) -> Drawing<'_> {
        Drawing {
            items,
            font: Font::builtin(),
            bounds: Bounds {
                min: P::new(-10., -5.),
                max: P::new(50., 25.),
            },
        }
    }

    #[test]
    fn arc_flags_and_reverse_inner_arcs_follow_the_signed_span() {
        let center = P::new(4., 5.);
        let style = Style {
            stroke: Some(RED),
            ..Style::default()
        };
        for (to, large, sweep, end) in [
            (90., 0, 0, "4 -7"),
            (-90., 0, 1, "4 -3"),
            (270., 1, 0, "4 -3"),
            (-270., 1, 1, "4 -7"),
        ] {
            let items = [
                Item::Arc {
                    center,
                    r: 2.,
                    from: 0.,
                    to,
                    style: style.clone(),
                },
                Item::Wedge {
                    center,
                    inner: 1.999,
                    outer: 2.,
                    from: 0.,
                    to,
                    style: style.clone(),
                },
            ];
            let out = to_svg(page(&items));
            assert!(
                out.contains(&format!(r#"d="M 6 -5 A 2 2 0 {large} {sweep} {end}""#)),
                "{out}"
            );
            assert!(
                out.contains(&format!(
                    "A 1.999 1.999 0 {large} {} 5.999 -5 Z",
                    1 - sweep
                )),
                "{out}"
            );
        }
    }

    #[test]
    fn a_compound_clip_ignores_empty_runs_and_preserves_the_hole_and_short_edge() {
        use crate::ir::Subpath;
        let start = P::new(2., 1.);
        let empty = Subpath::new(start, vec![], true);
        let shape = Item::Path {
            subpaths: vec![
                empty.clone(),
                Subpath::new(
                    start,
                    vec![Seg::Line(P::new(2.001, 1.)), Seg::Line(P::new(1., 9.))],
                    true,
                ),
                Subpath::new(
                    P::new(3., 2.),
                    vec![Seg::Curve {
                        c1: P::new(4., 3.),
                        c2: P::new(5., 4.),
                        to: P::new(6., 2.),
                    }],
                    true,
                ),
            ],
            style: Style {
                fillrule: FillRule::EvenOdd,
                ..Style::default()
            },
        };
        let items = [Item::Clip {
            region: Box::new(shape),
            items: vec![
                Item::Line {
                    pts: vec![start],
                    closed: true,
                    style: Style::default(),
                },
                Item::Path {
                    subpaths: vec![empty],
                    style: Style::default(),
                },
                Item::Line {
                    pts: vec![start, P::new(3., 4.), P::new(5., -1.)],
                    closed: true,
                    style: Style {
                        fill: Some(Paint::Solid(RED)),
                        ..Style::default()
                    },
                },
            ],
        }];
        let doc = to_svg(page(&items));
        let (defs, body) = doc.split_once("</defs>").unwrap();
        assert_eq!(defs.matches("<path ").count(), 1);
        assert!(defs.contains(r#"clip-rule="evenodd""#));
        assert!(defs.contains("M 2 -1 L 2.001 -1 L 1 -9 Z"));
        assert!(defs.contains("M 3 -2 C 4 -3, 5 -4, 6 -2 Z"));
        assert_eq!(body.matches("<path ").count(), 1);
        assert!(body.contains("M 2 -1 L 3 -4 L 5 1 Z"));
    }

    #[test]
    fn arrow_ends_share_the_curve_mask_but_keep_their_own_style() {
        use crate::ir::{Tip, TipFill, TipKind};
        let mut style = Style {
            stroke: Some(RED),
            arrow: Arrow::Both,
            fading: Some(Fading::Circle { solid: 0.8 }),
            ..Style::default()
        };
        style.heads.start[0] = Tip {
            kind: TipKind::To,
            cap_round: true,
            join_round: true,
            ..Tip::head(1.)
        };
        style.heads.nstart = 1;
        style.heads.end[0] = Tip {
            fill: TipFill::Colour(BLUE),
            ..Tip::head(1.)
        };
        style.heads.nend = 1;
        let out = to_svg(page(&[Item::Curve {
            p0: P::new(2., 5.),
            c1: P::new(10., 1.),
            c2: P::new(40., 1.),
            p3: P::new(48., 5.),
            style,
        }]));
        let group = out
            .split_once(r#"<g mask="url(#mask0)">"#)
            .unwrap()
            .1
            .split_once("</g>")
            .unwrap()
            .0;
        let paths = group
            .lines()
            .filter(|l| l.starts_with("<path "))
            .collect::<Vec<_>>();
        assert_eq!(paths.len(), 3);
        assert!(paths[0].contains("M 2 -5 C 10 -1, 40 -1, 48 -5"));
        assert!(paths[1].contains(r##"fill="#0000ff80""##) && paths[1].contains(" Z"));
        assert!(paths[2].contains(r#"fill="none""#) && paths[2].contains(" C "));
        assert!(paths[2].contains(r#"stroke-linecap="round" stroke-linejoin="round""#));
    }

    pub(super) fn label(text: &str, face: Face, cut: Cut, anchor: Anchor) -> Item {
        Item::Text {
            pos: P::new(12., 4.),
            size: 10.,
            text: text.into(),
            face,
            cut,
            color: BLUE,
            anchor,
            rotate: 90.,
            text_length: Some(20.),
        }
    }

    #[test]
    fn fitted_text_pivots_about_the_anchored_box_and_keeps_spaces() {
        for (anchor, name, center) in [
            (Anchor::West, "start", 22),
            (Anchor::Center, "middle", 12),
            (Anchor::East, "end", 2),
        ] {
            let items = [label(" A & B ", Face::Mono, Cut::BoldItalic, anchor)];
            let out = to_svg(page(&items));
            for expected in [
                r#"textLength="20" lengthAdjust="spacing" white-space="pre""#,
                r#"font-weight="700" font-style="italic""#,
                " A &amp; B </text>",
                &format!(r#"text-anchor="{name}""#),
                &format!("rotate(-90 {center} -7.35)"),
            ] {
                assert!(out.contains(expected), "{out}");
            }
        }
        let items = [
            label("X", Face::Ui, Cut::Italic, Anchor::West),
            label("Y", Face::Serif, Cut::Italic, Anchor::East),
        ];
        let out = to_svg(page(&items));
        assert!(out.contains(FONT_STACK_ITALIC) && out.contains(SERIF_STACK_ITALIC));
        assert!(!out.contains("textLength") && !out.contains("white-space"));
    }

    #[test]
    fn outlined_and_embedded_runs_share_a_pivot_and_do_not_require_system_fonts() {
        let items = [label("A A", Face::Mono, Cut::Plain, Anchor::East)];
        let fig = page(&items);
        let paths = to_svg_with_options(fig, SvgOptions { outline_text: true }).unwrap();
        assert_eq!(paths.matches("<use ").count(), 2);
        assert_eq!(paths.matches("<path id=").count(), 1);
        assert!(paths.contains("translate(-8 -4)") && paths.contains("translate(6 -4)"));
        let full = to_html_with_fonts(fig, "A < B").unwrap();
        let subset = to_html_with_subsets(fig, "A < B").unwrap();
        assert!(full.len() > subset.len());
        for html in [full, subset] {
            assert!(html.contains("<title>A &lt; B</title>"));
            assert_eq!(html.matches("@font-face").count(), 1);
            assert!(html.contains(r#"font-family="HxsFont0""#));
            assert!(html.contains(">A A</text>"));
            assert!(
                html.contains("rotate(-90 2 -7.35)")
                    && paths.contains("rotate(-90 2 -7.35)")
            );
        }
    }

    #[test]
    fn missing_glyphs_can_use_the_system_stack_but_cannot_be_embedded_or_outlined() {
        let items = [label("λ", Face::Serif, Cut::Plain, Anchor::Center)];
        let fig = page(&items);
        let system = to_svg_with_options(fig, SvgOptions::default()).unwrap();
        assert!(system.contains(SERIF_STACK) && system.contains(">λ</text>"));
        for result in [
            to_svg_with_options(fig, SvgOptions { outline_text: true }),
            to_svg_with_fonts(fig),
            to_svg_with_subsets(fig),
        ] {
            let msg = result.unwrap_err();
            assert!(
                msg.contains("Serif Plain") && msg.contains("U+03BB"),
                "{msg}"
            );
        }
    }

    #[test]
    fn source_mapping_checks_each_branch_before_writing_invisible_items() {
        use crate::ir::{PicCall, SourceOrigin};
        let dot = |visible| Item::Point {
            name: String::new(),
            pos: P::new(5., 3.),
            dot: visible,
            style: Style {
                stroke: Some(RED),
                ..Default::default()
            },
        };
        let group = |items| Item::Opacity {
            items,
            opacity: 0.5,
            excluded: vec![],
        };
        let items = [group(vec![dot(false)]), group(vec![dot(true)])];
        let mut first = SourceOrigin::leaf(11, None);
        let second = SourceOrigin::leaf(12, None);
        let mut leaf = SourceOrigin::leaf(3, Some(4));
        leaf.usepic = Some(PicCall {
            line: 17,
            each_copy: Some(8),
        });
        first.children = vec![SourceOrigin::leaf(2, None), leaf];
        let mut origins = [first, second];
        assert!(!source_map_matches(&items, &origins));
        assert!(to_svg_with_source_map(page(&items), &origins).is_err());
        let [first, second] = &mut origins;
        second.children.push(first.children.pop().unwrap());
        let svg = to_svg_with_source_map(page(&items), &origins).unwrap();
        assert!(svg.contains("<g data-hxs-line=\"2\">\n</g>"));
        assert!(svg.contains(concat!(
            r#"<g data-hxs-line="3" data-hxs-each-copy="4" "#,
            r#"data-hxs-usepic-line="17" data-hxs-usepic-each-copy="8">"#,
            "\n<circle "
        )));
        assert_eq!(svg.matches("<circle ").count(), 1);
        origins[1].children[0]
            .children
            .push(SourceOrigin::leaf(14, None));
        assert!(to_svg_with_source_map(page(&items), &origins).is_err());
        assert!(
            to_svg_with_source_map(page(&items), &[])
                .unwrap_err()
                .contains("length")
        );
    }

    #[cfg(feature = "png")]
    #[test]
    fn print_svg_flips_the_rotation_matrix_but_leaves_the_clip_on_the_page() {
        use crate::raster::Raster;
        let b = Bounds {
            min: P::new(2., 1.),
            max: P::new(8., 5.),
        };
        let image = Raster::from_rgba(b, 1, 1, &[255, 0, 0, 128])
            .unwrap()
            .place(90., false, false, Some(b))
            .unwrap();
        let plain = to_print_svg(page(&[]), &[(0, &image)]).unwrap();
        let subset = to_print_svg_with_subsets(page(&[]), &[(0, &image)]).unwrap();
        assert_eq!(plain, subset);
        assert!(plain.contains(r#"width="10mm" height="5mm""#));
        let (clip, rest) = plain.split_once("<image transform=\"matrix(").unwrap();
        assert!(clip.contains(r#"<rect x="2" y="-5" width="6" height="4"/>"#));
        let matrix = rest
            .split_once(')')
            .unwrap()
            .0
            .split_whitespace()
            .map(|x| x.parse::<f32>().unwrap())
            .collect::<Vec<_>>();
        let [a, b, c, d, e, f] = matrix[..] else {
            panic!()
        };
        for (x, y, u, v) in [(2., -1., 7., 0.), (8., -5., 3., -6.), (5., -3., 5., -3.)] {
            assert!((a * x + c * y + e - u).abs() < 1e-5);
            assert!((b * x + d * y + f - v).abs() < 1e-5);
        }
        assert!(rest.contains("data:image/png;base64,iVBORw0KGgo"));
        assert!(to_print_svg(page(&[]), &[(1, &image)]).is_err());
        assert!(
            to_print_svg(
                Drawing {
                    bounds: Bounds::ORIGIN,
                    ..page(&[])
                },
                &[]
            )
            .is_err()
        );
    }

    #[test]
    fn naming_an_html_figure_preserves_both_the_title_and_the_entire_svg_body() {
        let items = [label("A&B", Face::Ui, Cut::Plain, Anchor::West)];
        let title = "图一 <svg> & \"caption\"";
        let html = to_html(page(&items), title);
        let svg = to_svg(page(&items));
        let prefix = html.strip_suffix(&svg).unwrap().to_owned();
        assert!(
            prefix.contains("<title>图一 &lt;svg&gt; &amp; &quot;caption&quot;</title>")
        );
        let name = "x\r\ny\t<z>&\"";
        let named = with_alt(html, name).unwrap();
        let svg_named = with_alt(svg.clone(), name).unwrap();
        assert_eq!(named, format!("{prefix}{svg_named}"));
        let attrs = r#" role="img" aria-label="x&#13;&#10;y&#9;&lt;z&gt;&amp;&quot;""#;
        assert!(svg_named.split_once('>').unwrap().0.ends_with(attrs));
        assert_eq!(svg_named.replacen(attrs, "", 1), svg);
        assert!(
            to_html_with_options(page(&items), "bad\0title", Default::default())
                .unwrap_err()
                .contains("U+0000")
        );
    }

    #[test]
    fn formula_groups_turn_around_the_anchored_ink_box_and_keep_local_coordinates() {
        use crate::ir::{MathDraw, MathLayout, MathStyle};
        let parts = MathLayout {
            width: 2.,
            height: 0.75,
            depth: 0.25,
            baseline: 0.5,
            axis: 0.25,
            items: vec![MathDraw::Rect {
                x: 0.25,
                y: 0.5,
                width: 1.,
                height: 0.25,
                color: RED,
            }],
        };
        let formula = |anchor, rotate, size| Item::Math {
            pos: P::new(16., 4.),
            anchor,
            size,
            rotate,
            color: RED,
            style: MathStyle::Display,
            latex: String::new(),
            metrics: parts.metrics(size),
            parts: parts.clone(),
        };
        let body = formula_fragment(&parts, 8.).body;
        assert!(body.contains(r#"<rect x="2" y="4" width="8" height="2""#));
        for (anchor, angle, transform) in [
            (Anchor::West, 0., "translate(16 -10)"),
            (Anchor::Center, 45., "rotate(-45 16 -6) translate(8 -10)"),
            (Anchor::East, -30., "rotate(30 8 -6) translate(0 -10)"),
        ] {
            let xml = to_svg(page(&[formula(anchor, angle, 8.)]));
            assert!(
                xml.contains(&format!(r#"<g transform="{transform}">{body}</g>"#)),
                "{xml}"
            );
        }
        assert_eq!(
            to_svg(page(&[formula(Anchor::West, 90., 0.)])),
            to_svg(page(&[]))
        );
    }

    #[test]
    fn primitive_lengths_survive_the_y_flip_even_below_coordinate_precision() {
        let style = Style {
            fill: Some(Paint::Solid(RED)),
            ..Style::default()
        };
        let center = P::new(-3., 4.);
        let items = [
            Item::Rect {
                min: P::new(1., -2.),
                max: P::new(6., 3.),
                radius: 0.001,
                style: style.clone(),
            },
            Item::Ellipse {
                center,
                rx: 0.002,
                ry: 2.,
                style: style.clone(),
            },
            Item::Circle {
                center,
                r: 0.003,
                style: style.clone(),
            },
            Item::Wedge {
                center,
                inner: 1.,
                outer: 3.,
                from: 0.,
                to: 90.,
                style,
            },
        ];
        let xml = to_svg(page(&items));
        for shape in [
            r#"<rect x="1" y="-3" width="5" height="5" rx="0.001""#,
            r#"<ellipse cx="-3" cy="-4" rx="0.002" ry="2""#,
            r#"<circle cx="-3" cy="-4" r="0.003""#,
            r#"<path d="M 0 -4 A 3 3 0 0 0 -3 -7 L -3 -5 A 1 1 0 0 1 -2 -4 Z""#,
        ] {
            assert!(xml.contains(shape), "{shape} in {xml}");
        }
    }
}
