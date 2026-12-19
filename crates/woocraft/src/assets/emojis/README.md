# Bundled Fluent Emoji

The 3,181 SVG files in this directory are the `fluent-emoji-flat` icon set
from [Iconify](https://iconify.design/icon-sets/fluent-emoji-flat/), whose
upstream source is [microsoft/fluentui-emoji](https://github.com/microsoft/fluentui-emoji)
(MIT License).

They were generated from `json/fluent-emoji-flat.json` in
[iconify/icon-sets](https://github.com/iconify/icon-sets) at commit
`b7659ba5575e9c270cee1faa97733d4c255bf8f6`:

- every icon body is wrapped in an SVG with a numeric `width`/`height` matching
  the icon's 32-wide coordinate system (two icons are 33 high);
- iconify aliases are materialised: `hFlip` aliases wrap the parent body in the
  mirrored transform, plain aliases reuse the parent body.

The file stem is the iconify identifier used by `FluentEmoji::identifier()`
and `FluentEmoji::from_identifier()`.

`categories.txt` holds the CLDR group mapping for every identifier (one
`EmojiCategoryVariant|identifier` line each), derived from the same iconify
data; `build.rs` reads it to generate `FluentEmoji::category()`. Alias and
hidden skin-tone entries inherit their base icon's group.
