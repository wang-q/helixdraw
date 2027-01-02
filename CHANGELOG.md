# Change Log

## Unreleased - ReleaseDate

## 0.1.1 - 2027-01-02

- Measure wide formula glyphs with the drawing's regular text font, use
  their ink in drawing bounds and SVG, PDF and PNG, and report missing
  outlines during fragment layout. PDF shares the text font subset.
- Keep the italic correction on side subscripts when a display integral
  is centered on the math axis, including multiple contour integrals.
- Update `helixdraw-render` to `pdf-writer` 0.16.
- Update the workspace lockfile to `flate2` 1.2.0 for PDF image compression
  and `unicode-width` 0.2.3 for terminal text layout.
- Check all five archives and run their unpacked tests and standalone
  examples before requesting credentials to publish to crates.io.
- Publish all five crates from a version tag through GitHub Actions using
  Trusted Publishing. On retry, verify existing archives and upload only
  the missing packages. Recheck the remote tag after registry verification
  and before creating the GitHub Release.

## 0.1.0 - 2027-01-01

- Show how to install the default and PNG-enabled crates.io releases,
  with Git and local checkout instructions for development.
- Verify all five published crates against the release tag and create a
  GitHub Release from the changelog on manual dispatch.
- Document how to publish the five crates under one tag and resume an
  interrupted upload without repeating completed steps.
- Build API pages in dependency order and reject unresolved Rust paths in
  links to re-exported items.
- Run build and documentation checks once per Dependabot pull request.
- Link the hosted guide and Rust API from the README and show how to use
  HelixDraw directly from GitHub.
- Check Cargo updates individually so Dependabot can read the root workspace
  manifest. Keep GitHub Actions updates grouped.
- Provide a five-package API index and check links throughout the generated
  reference, including re-exports and source ranges.
- Compare the rendered SVG and PDF with native PNG in Linux CI, including
  text bounds, clipping, gradients and group opacity. Check PDF text extraction.
- Preserve bundled fonts when subset generation fails. Listing the font
  sources now works without fontTools.
- Check public API documentation for both default and raster-enabled builds.
- Document all resolved formula nodes, text changes and fragment spacing.
- Describe geometry units, projection order, mark placement, arrow sizes and
  scatter bounds in the API reference.
- Explain the coordinate frames, font choices, measurements and marker
  data used in the drawing IR.
- Document PDF page layers, image sampling and terminal options in the API.
- Report line coverage per library and attach annotated sources to the
  GitHub Actions run.
- Validate the manual on pushes and pull requests. Keep Pages deployment
  permissions in a separate job for the upstream main branch.
- Build a local manual with linked API pages, checked section links and
  the SVG produced by the disk example.
- Index the drawing guides by task and link each component to a standalone example.
- Run the test suites on the minimum Rust toolchain. Check default and
  raster-enabled builds on WebAssembly and validate archives independently.
- Run the README and guide examples in independent Cargo projects that
  consume the unpacked crates offline.
- Check original manifests, release notes and sibling archive checksums
  before replacing registry packages with local paths.
- Check direct workspace dependencies and exact sibling versions in addition
  to the resolved feature trees.
- Forbid unsafe Rust in all five packages, including examples and tests.
- Add tested guides to [path sampling and framing](docs/DRAWING.md),
  [formula scaling and text placement](docs/TYPESETTING.md),
  [SVG, HTML and PDF output](docs/OUTPUT.md), and
  [raster layers and terminal previews](docs/RASTER.md).
- Show the area example in the API reference and run each component's
  README examples as documentation tests.
- Move drawing regressions from HelixLang into standalone tests covering
  text metrics, paths, formula layout, wrapping, font embedding, page
  resources, raster layers and terminal labels. Check host adapters and
  language-specific inputs in HelixLang.
- Check the sources, tests, examples, documentation and font fixtures for
  stale or incomplete files before running the unpacked package suites.
- Avoid duplicate or missing intersections where a line touches a cubic curve
  between its endpoints.
- Preserve line intersections when large finite coordinates would overflow
  single-precision products or sums.
- Keep projecting square dash caps on scatter circles that cross the edge of a
  clip.
- Keep the short vertical relation at its original size inside a font
  selection.
- Ignore nonprinting internal nodes when deciding whether a leading minus is
  unary.
- Preserve the last color and alpha of linear and radial gradients when
  sampling their endpoints.
- Trim cubic curves with coincident endpoints when their arc length is
  positive.
- Keep text and bounding-box rotation centers finite when adding the two edges
  would overflow.
- Reject oversized arrow stacks in checked bounds and fallible writers before
  indexing their tip storage.
- Emit one circle contact at a line tangency, including at a segment endpoint.
- Reject non-finite interval endpoints before sampling path decorations.
- Return only the requested portion of a small closed path when slicing it by
  distance.
- Align endpoint arrows with the limiting tangent when a cubic control point
  coincides with its endpoint.
- Use the backdrop and opacity of a precolored tile for a marker or
  arrow tip.
- Document and test nominal SVG fragment ascent separately from the viewport
  needed to show all formula ink.
- Report invalid formula sizes and pixel overflow in direct typesetting. Share
  the projected geometry check with drawing items.
- Reject non-finite formula lengths and array spacing before laying out
  resolved nodes.
- Reject non-finite column spacing in text tables even when the last cell has
  no trailing rule.
- Keep small positive and negative SVG dash offsets from rounding to zero.
- Split intersecting convex faces in the correct drawing order even if the
  first vertex repeats.
- Reject non-finite terminal label sizes and target lengths before cell
  placement.
- Preserve terminal line junctions when an opaque paper or screen background
  is skipped.
- Test fonts, path geometry, formula layout and output in each component's
  unit and integration suites. Exercise clipped scatter plots, marked curves,
  tables with formulas and Unicode math across formats through the root crate.
- Align single-glyph custom operators on the math axis with or without stacked
  limits. Keep longer operators on the surrounding baseline.
- Keep letters at their original positions under multi-character cancellation
  strokes.
- Place root indices relative to the start of the radical box so wide indices
  stay clear of the radicand.
- Keep the original glyph and spacing of simulated bold operators while
  offsetting only the shadow.
- Apply the optional vertical gap on each formula line break.
- Preserve implicit binary operator spacing when a formula also contains
  explicit spaces or kerns.
- Reject non-finite pen widths on axis-aligned terminal lines as well as
  diagonal lines.
- Return an error from fallible SVG and HTML writers for non-finite page
  bounds or drawing geometry.
- Report invalid decoration pitches and empty amplitude lists before sampling
  a path.
- Draw the complete semicircle of a circular harpoon arrowhead.
- Leave both arrow stacks unchanged when a two-ended insertion fails
  validation.
- Reject non-finite gradient angles and fading parameters when validating IR
  geometry, including items nested inside clips.
- Extract the drawing model, geometry, typesetting and output crates from
  HelixLang. The `helixdraw` crate exposes all four modules without requiring
  a host language. The `png` feature adds PNG and terminal output.
- Add a standalone example that typesets a formula next to a disk and
  exports the result as an accessible SVG.
