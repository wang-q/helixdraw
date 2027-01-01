# Change Log

## Unreleased - ReleaseDate

- Extract the drawing model, geometry, typesetting and output crates from
  HelixLang. The `helixdraw` crate exposes all four modules without requiring
  a host language. The `png` feature adds PNG and terminal output.
- Add a standalone example that typesets a formula next to a disk and
  exports the result as an accessible SVG.
