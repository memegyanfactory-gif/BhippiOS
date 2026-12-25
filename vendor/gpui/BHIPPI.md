# gpui 0.2.2, with one fault mended

A copy of [gpui 0.2.2](https://crates.io/crates/gpui/0.2.2) (Zed Industries,
Apache-2.0, see `LICENSE-APACHE`), without its examples and tests. The root
`Cargo.toml` uses it in place of the one from crates.io.

What differs, each marked `Bhippi:` in the source:

- `src/elements/text.rs`: text cut short with "…" and measured again at a
  greater width kept the styling of the short text. It lost colours, and the
  app closed when that styling ended inside a character of several bytes
  (an accent, an arrow, an emoji). Found by `tools/press` (UI plan U36).

With a new gpui: check whether it has these, copy it here, mend what is left.
