use std::{
  collections::{BTreeMap, BTreeSet},
  env, fs,
  io::Write,
  path::PathBuf,
};

const BUILTIN_ASSET_PREFIX: &str = "tech.woooo.woocraft/assets";

fn main() {
  // Translation files are embedded at compile time, so a changed locale must
  // rebuild the crate; without this, edits to `locales/*.toml` need a clean.
  println!("cargo::rerun-if-changed=locales");

  if env::var_os("CARGO_FEATURE_MEDIA").is_some()
    && env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos")
  {
    emit_mpv_link_search();
  }

  let icons_dir = PathBuf::from("src/assets/icons");
  println!("cargo::rerun-if-changed={}", icons_dir.display());

  let mut entries = Vec::new();
  let mut seen_variants = BTreeSet::new();

  for entry in fs::read_dir(&icons_dir).expect("failed to read src/assets/icons") {
    let entry = entry.expect("failed to read icon dir entry");
    let path = entry.path();
    if !path.is_file() {
      continue;
    }

    if path.extension().and_then(|ext| ext.to_str()) != Some("svg") {
      continue;
    }

    println!("cargo::rerun-if-changed={}", path.display());

    let stem = path
      .file_stem()
      .and_then(|s| s.to_str())
      .expect("invalid utf-8 icon file name");

    let variant = to_variant_name(stem, "Icon");
    if !seen_variants.insert(variant.clone()) {
      panic!("duplicated icon enum variant generated: {variant}");
    }

    let file_name = path
      .file_name()
      .and_then(|s| s.to_str())
      .expect("invalid utf-8 icon file name")
      .to_owned();

    entries.push((variant, format!("{BUILTIN_ASSET_PREFIX}/icons/{file_name}")));
  }

  entries.sort_by(|a, b| a.0.cmp(&b.0));

  let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is not set"));
  let generated = out_dir.join("icon_names.rs");
  let mut file = fs::File::create(&generated).expect("failed to create generated icon file");

  write_generated_file(&mut file, &entries).expect("failed to write generated icon file");

  let emoji_entries = collect_emoji_entries();
  let emoji_categories = collect_emoji_categories(&emoji_entries);
  let generated = out_dir.join("emoji_names.rs");
  let mut file = fs::File::create(&generated).expect("failed to create generated emoji file");

  write_generated_emoji_file(&mut file, &emoji_entries, &emoji_categories)
    .expect("failed to write generated emoji file");
}

/// Reads `src/assets/emojis/categories.txt` and resolves each bundled emoji
/// identifier to its `EmojiCategory` variant.
///
/// Fails the build when an emoji lacks a category or the file names an emoji
/// that is not bundled, keeping the mapping in step with the SVG inventory.
fn collect_emoji_categories(entries: &[(String, String, String)]) -> BTreeMap<String, String> {
  let file = PathBuf::from("src/assets/emojis/categories.txt");
  println!("cargo::rerun-if-changed={}", file.display());

  let contents =
    fs::read_to_string(&file).expect("failed to read src/assets/emojis/categories.txt");
  let mut categories = BTreeMap::new();
  for (line_no, line) in contents.lines().enumerate() {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
      continue;
    }
    let (category, identifier) = line.split_once('|').unwrap_or_else(|| {
      panic!(
        "invalid emoji category entry at {}:{}: {line}",
        file.display(),
        line_no + 1
      )
    });
    if categories
      .insert(identifier.to_owned(), category.to_owned())
      .is_some()
    {
      panic!("duplicated emoji category entry for {identifier}");
    }
  }

  let bundled: BTreeSet<&str> = entries
    .iter()
    .map(|(_, identifier, _)| identifier.as_str())
    .collect();
  for identifier in &bundled {
    if !categories.contains_key(*identifier) {
      panic!("missing emoji category entry for {identifier}");
    }
  }
  for identifier in categories.keys() {
    if !bundled.contains(identifier.as_str()) {
      panic!("emoji category entry for unbundled emoji {identifier}");
    }
  }

  categories
}

/// Scans the bundled Fluent Emoji SVGs (`src/assets/emojis`) and returns
/// `(variant, identifier, asset path)` entries sorted by variant.
///
/// The identifier is the iconify slug (the SVG file stem), which is what
/// callers use to look an emoji up with [`FluentEmoji::from_identifier`].
fn collect_emoji_entries() -> Vec<(String, String, String)> {
  let emojis_dir = PathBuf::from("src/assets/emojis");
  println!("cargo::rerun-if-changed={}", emojis_dir.display());

  let mut entries = Vec::new();
  let mut seen_variants = BTreeSet::new();

  for entry in fs::read_dir(&emojis_dir).expect("failed to read src/assets/emojis") {
    let entry = entry.expect("failed to read emoji dir entry");
    let path = entry.path();
    if !path.is_file() {
      continue;
    }

    if path.extension().and_then(|ext| ext.to_str()) != Some("svg") {
      continue;
    }

    println!("cargo::rerun-if-changed={}", path.display());

    let stem = path
      .file_stem()
      .and_then(|s| s.to_str())
      .expect("invalid utf-8 emoji file name");

    let variant = to_variant_name(stem, "Emoji");
    if !seen_variants.insert(variant.clone()) {
      panic!("duplicated emoji enum variant generated: {variant}");
    }

    let file_name = path
      .file_name()
      .and_then(|s| s.to_str())
      .expect("invalid utf-8 emoji file name")
      .to_owned();

    entries.push((
      variant,
      stem.to_owned(),
      format!("{BUILTIN_ASSET_PREFIX}/emojis/{file_name}"),
    ));
  }

  entries.sort_by(|a, b| a.0.cmp(&b.0));
  entries
}

/// libmpv is linked with a bare `-lmpv` (libmpv2-sys emits no search path),
/// which only resolves when the library sits in the linker's default search
/// paths. Homebrew's prefix (`/opt/homebrew` on Apple Silicon, `/usr/local`
/// on Intel) is not a default search path on macOS, so probe both and emit
/// the one that actually contains libmpv. `LIBMPV_DIR` overrides the probe.
fn emit_mpv_link_search() {
  println!("cargo::rerun-if-env-changed=LIBMPV_DIR");
  if let Ok(dir) = env::var("LIBMPV_DIR") {
    println!("cargo::rustc-link-search=native={dir}");
    return;
  }

  let candidates = ["/opt/homebrew/lib", "/usr/local/lib"];
  if let Some(dir) = candidates
    .iter()
    .find(|dir| PathBuf::from(**dir).join("libmpv.dylib").is_file())
  {
    println!("cargo::rustc-link-search=native={dir}");
  }
}

fn to_variant_name(stem: &str, leading_digit_prefix: &str) -> String {
  let mut name = String::new();

  for part in stem
    .split(|c: char| !c.is_ascii_alphanumeric())
    .filter(|p| !p.is_empty())
  {
    let mut chars = part.chars();
    if let Some(first) = chars.next() {
      if first.is_ascii_alphabetic() {
        name.push(first.to_ascii_uppercase());
      } else {
        name.push(first);
      }

      for ch in chars {
        if ch.is_ascii_alphabetic() {
          name.push(ch.to_ascii_lowercase());
        } else {
          name.push(ch);
        }
      }
    }
  }

  if name.is_empty() {
    panic!("could not generate enum variant from file name: {stem}");
  }

  if name.chars().next().is_some_and(|c| c.is_ascii_digit()) {
    format!("{leading_digit_prefix}{name}")
  } else {
    name
  }
}

fn write_generated_file(out: &mut fs::File, entries: &[(String, String)]) -> std::io::Result<()> {
  writeln!(out, "// @generated by crates/woocraft/build.rs")?;
  writeln!(
    out,
    "#[derive(IntoElement, Clone, Copy, Debug, Eq, PartialEq, Hash)]"
  )?;
  writeln!(out, "pub enum IconName {{")?;
  for (variant, _) in entries {
    writeln!(out, "    {variant},")?;
  }
  writeln!(out, "}}")?;
  writeln!(out)?;

  writeln!(out, "pub const ALL_ICON_NAMES: &[IconName] = &[")?;
  for (variant, _) in entries {
    writeln!(out, "    IconName::{variant},")?;
  }
  writeln!(out, "];")?;
  writeln!(out)?;

  writeln!(out, "impl IconName {{")?;
  writeln!(out, "    pub fn all() -> &'static [IconName] {{")?;
  writeln!(out, "        ALL_ICON_NAMES")?;
  writeln!(out, "    }}")?;
  writeln!(out, "}}")?;
  writeln!(out)?;

  writeln!(out, "impl IconNamed for IconName {{")?;
  writeln!(out, "    fn path(self) -> SharedString {{")?;
  writeln!(out, "        match self {{")?;
  for (variant, path) in entries {
    // The asset paths are compile-time string literals, so build them with
    // `new_static`: paths exceed the inline `SmolStr` length, so a plain
    // `.into()` would allocate on every `Icon::new(IconName::…)`.
    writeln!(
      out,
      "            Self::{variant} => SharedString::new_static(\"{path}\"),"
    )?;
  }
  writeln!(out, "        }}")?;
  writeln!(out, "    }}")?;
  writeln!(out, "}}")?;

  Ok(())
}

fn write_generated_emoji_file(
  out: &mut fs::File, entries: &[(String, String, String)], categories: &BTreeMap<String, String>,
) -> std::io::Result<()> {
  writeln!(out, "// @generated by crates/woocraft/build.rs")?;
  writeln!(
    out,
    "#[derive(IntoElement, Clone, Copy, Debug, Eq, PartialEq, Hash)]"
  )?;
  writeln!(out, "pub enum FluentEmoji {{")?;
  for (variant, ..) in entries {
    writeln!(out, "    {variant},")?;
  }
  writeln!(out, "}}")?;
  writeln!(out)?;

  writeln!(out, "pub const ALL_FLUENT_EMOJIS: &[FluentEmoji] = &[")?;
  for (variant, ..) in entries {
    writeln!(out, "    FluentEmoji::{variant},")?;
  }
  writeln!(out, "];")?;
  writeln!(out)?;

  writeln!(out, "impl FluentEmoji {{")?;
  writeln!(out, "    pub fn all() -> &'static [FluentEmoji] {{")?;
  writeln!(out, "        ALL_FLUENT_EMOJIS")?;
  writeln!(out, "    }}")?;
  writeln!(out)?;

  writeln!(
    out,
    "    /// Returns the iconify identifier for this emoji (for example `\"thumbs-up\"`)."
  )?;
  writeln!(out, "    pub fn identifier(self) -> &'static str {{")?;
  writeln!(out, "        match self {{")?;
  for (variant, identifier, _) in entries {
    writeln!(out, "            Self::{variant} => \"{identifier}\",")?;
  }
  writeln!(out, "        }}")?;
  writeln!(out, "    }}")?;
  writeln!(out)?;

  writeln!(
    out,
    "    /// Returns the CLDR category (group) of this emoji."
  )?;
  writeln!(out, "    pub fn category(self) -> EmojiCategory {{")?;
  writeln!(out, "        match self {{")?;
  for (variant, identifier, _) in entries {
    let category = categories
      .get(identifier)
      .expect("emoji category checked before generation");
    writeln!(
      out,
      "            Self::{variant} => EmojiCategory::{category},"
    )?;
  }
  writeln!(out, "        }}")?;
  writeln!(out, "    }}")?;
  writeln!(out)?;

  writeln!(
    out,
    "    /// Looks up a bundled emoji by its iconify identifier."
  )?;
  writeln!(
    out,
    "    pub fn from_identifier(identifier: &str) -> Option<Self> {{"
  )?;
  writeln!(out, "        match identifier {{")?;
  for (variant, identifier, _) in entries {
    writeln!(
      out,
      "            \"{identifier}\" => Some(Self::{variant}),"
    )?;
  }
  writeln!(out, "            _ => None,")?;
  writeln!(out, "        }}")?;
  writeln!(out, "    }}")?;
  writeln!(out, "}}")?;
  writeln!(out)?;

  writeln!(out, "impl IconNamed for FluentEmoji {{")?;
  writeln!(out, "    fn path(self) -> SharedString {{")?;
  writeln!(out, "        match self {{")?;
  for (variant, _, path) in entries {
    writeln!(
      out,
      "            Self::{variant} => SharedString::new_static(\"{path}\"),"
    )?;
  }
  writeln!(out, "        }}")?;
  writeln!(out, "    }}")?;
  writeln!(out, "}}")?;

  Ok(())
}
