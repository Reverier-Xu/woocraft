use std::{
  collections::{BTreeSet, HashMap},
  ops::Range,
};

use anyhow::{Context, Result};
use gpui::{HighlightStyle, SharedString};
use gpui_sum_tree::Bias;
use ropey::{ChunkCursor, Rope};
use tree_sitter::{InputEdit, Parser, Query, QueryCursor, StreamingIterator, Tree};

use crate::widgets::editor::{
  RopeExt as _,
  highlighter::{HighlightTheme, LanguageConfig, LanguageRegistry},
};

/// A syntax highlighter that supports incremental parsing, multiline text,
/// and caching of highlight results. The default renders plain text.
#[derive(Default)]
#[allow(unused)]
pub struct SyntaxHighlighter {
  language: SharedString,
  query: Option<Query>,
  /// A separate query for injection patterns that have `#set!
  /// injection.combined`.
  combined_injections_query: Option<Query>,
  injection_queries: HashMap<SharedString, Query>,

  locals_pattern_index: usize,
  highlights_pattern_index: usize,
  // highlight_indices: Vec<Option<Highlight>>,
  non_local_variable_patterns: Vec<bool>,
  injection_content_capture_index: Option<u32>,
  injection_language_capture_index: Option<u32>,
  combined_injection_content_capture_index: Option<u32>,
  local_scope_capture_index: Option<u32>,
  local_def_capture_index: Option<u32>,
  local_def_value_capture_index: Option<u32>,
  local_ref_capture_index: Option<u32>,

  /// The last parsed source text.
  text: Rope,
  parser: Parser,
  /// The last parsed tree.
  tree: Option<Tree>,

  /// Parsed injection trees (language → tree with ranges).
  /// These are built once in update() and queried multiple times in
  /// match_styles().
  injection_layers: HashMap<SharedString, InjectionLayer>,

  /// Reusable parsers per injection language, avoiding a fresh `Parser::new()`
  /// on every update round.
  injection_parsers: HashMap<SharedString, Parser>,
}

/// A parsed injection layer.
/// Stores the parsed tree and the ranges it covers.
struct InjectionLayer {
  tree: Tree,
}

struct TextProvider<'a>(&'a Rope);
struct ByteChunks<'a> {
  cursor: ChunkCursor<'a>,
  node_start: usize,
  node_end: usize,
  at_first: bool,
}
impl<'a> tree_sitter::TextProvider<&'a [u8]> for TextProvider<'a> {
  type I = ByteChunks<'a>;

  fn text(&mut self, node: tree_sitter::Node) -> Self::I {
    let range = node.byte_range();
    let cursor = self.0.chunk_cursor_at(range.start);

    ByteChunks {
      cursor,
      node_start: range.start,
      node_end: range.end,
      at_first: true,
    }
  }
}

impl<'a> Iterator for ByteChunks<'a> {
  type Item = &'a [u8];

  fn next(&mut self) -> Option<Self::Item> {
    if !self.at_first && !self.cursor.next() {
      return None;
    }
    self.at_first = false;

    let chunk_byte_start = self.cursor.byte_offset();
    if chunk_byte_start >= self.node_end {
      return None;
    }

    let chunk = self.cursor.chunk().as_bytes();

    // Slice the chunk to only include bytes within the node's range.
    let start_in_chunk = self.node_start.saturating_sub(chunk_byte_start);
    let end_in_chunk = (self.node_end - chunk_byte_start).min(chunk.len());

    if start_in_chunk >= end_in_chunk {
      return None;
    }

    Some(&chunk[start_in_chunk..end_in_chunk])
  }
}

#[derive(Debug, Default, Clone)]
struct HighlightSummary {
  count: usize,
  start: usize,
  end: usize,
  min_start: usize,
  max_end: usize,
}

/// The highlight item, the range is offset of the token in the tree.
#[derive(Debug, Default, Clone)]
struct HighlightItem {
  /// The byte range of the highlight in the text.
  range: Range<usize>,
  /// The highlight name, like `function`, `string`, `comment`, etc.
  name: SharedString,
}

impl HighlightItem {
  pub fn new(range: Range<usize>, name: impl Into<SharedString>) -> Self {
    Self {
      range,
      name: name.into(),
    }
  }
}

impl gpui_sum_tree::Item for HighlightItem {
  type Summary = HighlightSummary;
  fn summary(&self, _cx: &()) -> Self::Summary {
    HighlightSummary {
      count: 1,
      start: self.range.start,
      end: self.range.end,
      min_start: self.range.start,
      max_end: self.range.end,
    }
  }
}

impl gpui_sum_tree::Summary for HighlightSummary {
  type Context<'a> = &'a ();
  fn zero(_: Self::Context<'_>) -> Self {
    HighlightSummary {
      count: 0,
      start: usize::MIN,
      end: usize::MAX,
      min_start: usize::MAX,
      max_end: usize::MIN,
    }
  }

  fn add_summary(&mut self, other: &Self, _: Self::Context<'_>) {
    self.min_start = self.min_start.min(other.min_start);
    self.max_end = self.max_end.max(other.max_end);
    self.start = other.start;
    self.end = other.end;
    self.count += other.count;
  }
}

impl<'a> gpui_sum_tree::Dimension<'a, HighlightSummary> for usize {
  fn zero(_: &()) -> Self {
    0
  }

  fn add_summary(&mut self, _: &'a HighlightSummary, _: &()) {}
}

impl<'a> gpui_sum_tree::Dimension<'a, HighlightSummary> for Range<usize> {
  fn zero(_: &()) -> Self {
    Default::default()
  }

  fn add_summary(&mut self, summary: &'a HighlightSummary, _: &()) {
    self.start = summary.start;
    self.end = summary.end;
  }
}

impl SyntaxHighlighter {
  /// Creates a highlighter for a registered language name or alias, falling
  /// back to plain text if no grammar is available or the query is invalid.
  pub fn new(lang: &str) -> Self {
    let Some(config) = LanguageRegistry::singleton().language(lang) else {
      return Self::default();
    };
    Self::build_combined_injections_query(&config).unwrap_or_else(|err| {
      tracing::warn!("Failed to initialize highlighter for {lang:?}, using plain text: {err}");
      Self::default()
    })
  }

  /// Build the combined injections query for the given language.
  ///
  /// https://github.com/tree-sitter/tree-sitter/blob/v0.25.5/highlight/src/lib.rs#L336
  fn build_combined_injections_query(config: &LanguageConfig) -> Result<Self> {
    let mut parser = Parser::new();
    parser
      .set_language(&config.language)
      .context("parse set_language")?;

    // Concatenate the query strings, keeping track of the start offset of each
    // section.
    let mut query_source = String::new();
    query_source.push_str(&config.injections);
    let locals_query_offset = query_source.len();
    query_source.push_str(&config.locals);
    let highlights_query_offset = query_source.len();
    query_source.push_str(&config.highlights);

    // Construct a single query by concatenating the three query strings, but
    // record the range of pattern indices that belong to each individual
    // string.
    let mut query = Query::new(&config.language, &query_source).context("new query")?;

    let mut locals_pattern_index = 0;
    let mut highlights_pattern_index = 0;
    for i in 0..(query.pattern_count()) {
      let pattern_offset = query.start_byte_for_pattern(i);
      if pattern_offset < highlights_query_offset {
        if pattern_offset < highlights_query_offset {
          highlights_pattern_index += 1;
        }
        if pattern_offset < locals_query_offset {
          locals_pattern_index += 1;
        }
      }
    }

    // Separate combined injection patterns into their own query.
    // Combined injections (e.g., PHP's HTML text nodes) collect all matching
    // ranges and parse them as a single document, so that opening/closing
    // tags across injection boundaries are correctly matched.
    let combined_injections_query = if !config.injections.is_empty() {
      if let Ok(mut ciq) = Query::new(&config.language, &config.injections) {
        let mut has_combined_query = false;
        for pattern_index in 0..locals_pattern_index {
          let settings = query.property_settings(pattern_index);
          if settings.iter().any(|s| &*s.key == "injection.combined") {
            has_combined_query = true;
            query.disable_pattern(pattern_index);
          } else {
            ciq.disable_pattern(pattern_index);
          }
        }
        if has_combined_query { Some(ciq) } else { None }
      } else {
        None
      }
    } else {
      None
    };

    let combined_injection_content_capture_index =
      combined_injections_query.as_ref().and_then(|q| {
        q.capture_names()
          .iter()
          .position(|name| *name == "injection.content")
          .map(|i| i as u32)
      });

    // Find all of the highlighting patterns that are disabled for nodes that
    // have been identified as local variables.
    let non_local_variable_patterns = (0..query.pattern_count())
      .map(|i| {
        query
          .property_predicates(i)
          .iter()
          .any(|(prop, positive)| !*positive && prop.key.as_ref() == "local")
      })
      .collect();

    // Store the numeric ids for all of the special captures.
    let mut injection_content_capture_index = None;
    let mut injection_language_capture_index = None;
    let mut local_def_capture_index = None;
    let mut local_def_value_capture_index = None;
    let mut local_ref_capture_index = None;
    let mut local_scope_capture_index = None;
    for (i, name) in query.capture_names().iter().enumerate() {
      let i = Some(i as u32);
      match *name {
        "injection.content" => injection_content_capture_index = i,
        "injection.language" => injection_language_capture_index = i,
        "local.definition" => local_def_capture_index = i,
        "local.definition-value" => local_def_value_capture_index = i,
        "local.reference" => local_ref_capture_index = i,
        "local.scope" => local_scope_capture_index = i,
        _ => {}
      }
    }

    let mut injection_queries = HashMap::new();
    for inj_language in config.injection_languages.iter() {
      if let Some(inj_config) = LanguageRegistry::singleton().language(inj_language) {
        match Query::new(&inj_config.language, &inj_config.highlights) {
          Ok(q) => {
            injection_queries.insert(inj_config.name.clone(), q);
          }
          Err(e) => {
            tracing::error!(
              "failed to build injection query for {:?}: {:?}",
              inj_config.name,
              e
            );
          }
        }
      }
    }

    // let highlight_indices = vec![None; query.capture_names().len()];

    Ok(Self {
      language: config.name.clone(),
      query: Some(query),
      combined_injections_query,
      injection_queries,

      locals_pattern_index,
      highlights_pattern_index,
      non_local_variable_patterns,
      injection_content_capture_index,
      injection_language_capture_index,
      combined_injection_content_capture_index,
      local_scope_capture_index,
      local_def_capture_index,
      local_def_value_capture_index,
      local_ref_capture_index,
      text: Rope::new(),
      parser,
      tree: None,
      injection_layers: HashMap::new(),
      injection_parsers: HashMap::new(),
    })
  }

  pub fn is_empty(&self) -> bool {
    self.text.len() == 0
  }

  /// Highlight the given text, returning a map from byte ranges to highlight
  /// captures.
  ///
  /// Uses incremental parsing by `edit` to efficiently update the highlighter's
  /// state.
  pub fn update(&mut self, edit: Option<InputEdit>, text: &Rope) {
    if self.query.is_none() {
      self.text = text.clone();
      return;
    }

    if self.text.eq(text) && (self.tree.is_some() || self.is_empty()) {
      return;
    }

    // Only an explicit edit makes an old tree valid for incremental parsing.
    // Initial parses and full replacements start directly from the new text.
    let old_tree = self.tree.take().zip(edit).map(|(mut tree, edit)| {
      tree.edit(&edit);
      tree
    });
    if old_tree.is_none() {
      self.injection_layers.clear();
    }

    let new_tree = self.parser.parse_with_options(
      &mut move |offset, _| {
        if offset >= text.len() {
          ""
        } else {
          let (chunk, chunk_byte_ix) = text.chunk(offset);
          &chunk[offset - chunk_byte_ix..]
        }
      },
      old_tree.as_ref(),
      None,
    );

    let Some(new_tree) = new_tree else {
      // Render plain text until the next update retries a full parse.
      self.parser.reset();
      self.injection_layers.clear();
      self.text = text.clone();
      return;
    };

    self.text = text.clone();
    self.parse_combined_injections(&new_tree);
    self.tree = Some(new_tree);
  }

  pub fn update_text_change(&mut self, range: Range<usize>, new_text: &str, text: &Rope) {
    let start = range.start.min(self.text.len());
    let old_end = range.end.min(self.text.len());
    let new_end = (start + new_text.len()).min(text.len());

    let edit = InputEdit {
      start_byte: start,
      old_end_byte: old_end,
      new_end_byte: new_end,
      start_position: self.text.offset_to_point(start),
      old_end_position: self.text.offset_to_point(old_end),
      new_end_position: text.offset_to_point(new_end),
    };

    self.update(Some(edit), text);
  }

  /// Parse all combined injections after main tree is updated.
  /// pattern: parse once in update, query many times in render.
  fn parse_combined_injections(&mut self, tree: &Tree) {
    let Some(combined_query) = &self.combined_injections_query else {
      return;
    };

    // Note: Tree edit history is handled in update() via
    // parser.parse_with_options(old_tree)

    let root_node = tree.root_node();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(combined_query, root_node, TextProvider(&self.text));

    // Group ranges by injection language
    let mut combined_ranges: HashMap<SharedString, Vec<tree_sitter::Range>> = HashMap::new();
    while let Some(query_match) = matches.next() {
      let mut language_name: Option<SharedString> = None;

      if let Some(prop) = combined_query
        .property_settings(query_match.pattern_index)
        .iter()
        .find(|prop| prop.key.as_ref() == "injection.language")
      {
        language_name = prop
          .value
          .as_ref()
          .map(|v| SharedString::from(v.to_string()));
      }

      let Some(language_name) = language_name else {
        continue;
      };
      let language_name = LanguageRegistry::singleton()
        .language(&language_name)
        .map(|config| config.name)
        .unwrap_or(language_name);

      for capture in query_match
        .captures()
        .iter()
        .filter(|cap| Some(cap.index) == self.combined_injection_content_capture_index)
      {
        combined_ranges
          .entry(language_name.clone())
          .or_default()
          .push(capture.node.range());
      }
    }

    // Parse each combined language group with incremental parsing
    for (language_name, ranges) in combined_ranges {
      if ranges.is_empty() {
        continue;
      }

      let Some(config) = LanguageRegistry::singleton().language(&language_name) else {
        continue;
      };

      // Reuse the cached parser for this language instead of building a new
      // one on every round.
      let mut parser = self
        .injection_parsers
        .remove(&language_name)
        .unwrap_or_default();
      if parser.set_language(&config.language).is_err() {
        continue;
      }
      if parser.set_included_ranges(&ranges).is_err() {
        continue;
      }

      // Try to reuse old tree for incremental parsing
      let old_tree = self
        .injection_layers
        .get(&language_name)
        .map(|layer| &layer.tree);

      let Some(new_tree) = parser.parse_with_options(
        &mut |offset, _| {
          if offset >= self.text.len() {
            ""
          } else {
            let (chunk, chunk_byte_ix) = self.text.chunk(offset);
            &chunk[offset - chunk_byte_ix..]
          }
        },
        old_tree,
        None,
      ) else {
        self.injection_parsers.insert(language_name, parser);
        continue;
      };

      // Store the parsed layer
      self
        .injection_layers
        .insert(language_name.clone(), InjectionLayer { tree: new_tree });
      self.injection_parsers.insert(language_name, parser);
    }
  }

  /// Match the visible ranges of nodes in the Tree for highlighting.
  fn match_styles(&self, range: Range<usize>) -> Vec<HighlightItem> {
    let mut highlights = vec![];
    let Some(tree) = &self.tree else {
      return highlights;
    };

    let Some(query) = &self.query else {
      return highlights;
    };

    let root_node = tree.root_node();
    let source = &self.text;

    // Query pre-parsed injection layers.
    for (language_name, layer) in &self.injection_layers {
      let Some(query) = self.injection_queries.get(language_name) else {
        continue;
      };

      let mut query_cursor = QueryCursor::new();
      query_cursor.set_byte_range(range.clone());

      let mut matches =
        query_cursor.matches(query, layer.tree.root_node(), TextProvider(&self.text));

      let mut last_end = 0usize;
      while let Some(m) = matches.next() {
        for cap in m.captures() {
          let node_range = cap.node.start_byte()..cap.node.end_byte();

          if node_range.start < last_end {
            continue;
          }

          if let Some(highlight_name) = query.capture_names().get(cap.index as usize) {
            last_end = node_range.end;
            highlights.push(HighlightItem::new(
              node_range,
              SharedString::from(highlight_name.to_string()),
            ));
          }
        }
      }
    }

    let mut cursor = QueryCursor::new();
    cursor.set_byte_range(range);
    let mut matches = cursor.matches(query, root_node, TextProvider(source));

    while let Some(query_match) = matches.next() {
      for cap in query_match.captures() {
        let node = cap.node;

        let Some(highlight_name) = query.capture_names().get(cap.index as usize) else {
          continue;
        };

        let node_range: Range<usize> = node.start_byte()..node.end_byte();
        highlights.push(HighlightItem::new(
          node_range,
          SharedString::from(highlight_name.to_string()),
        ));
      }
    }

    // DO NOT REMOVE THIS PRINT, it's useful for debugging
    // for item in highlights {
    //     println!("item: {:?}", item);
    // }

    highlights
  }

  /// Returns the syntax highlight styles for a range of text.
  ///
  /// The argument `range` is the range of bytes in the text to highlight.
  ///
  /// Returns a vector of tuples where each tuple contains:
  /// - A byte range relative to the text
  /// - The corresponding highlight style for that range
  ///
  /// # Example
  ///
  /// ```no_run
  /// use woocraft::{HighlightTheme, SyntaxHighlighter};
  /// use ropey::Rope;
  ///
  /// let code = "fn main() {\n    println!(\"Hello\");\n}";
  /// let rope = Rope::from_str(code);
  /// let mut highlighter = SyntaxHighlighter::new("rust");
  /// highlighter.update(None, &rope);
  ///
  /// let theme = HighlightTheme::default_dark();
  /// let range = 0..code.len();
  /// let styles = highlighter.styles(&range, &theme);
  /// ```
  pub fn styles(
    &self, range: &Range<usize>, theme: &HighlightTheme,
  ) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut styles = vec![];
    let start_offset = range.start;

    let highlights = self.match_styles(range.clone());

    // let mut iter_count = 0;
    for item in highlights {
      // iter_count += 1;
      let node_range = &item.range;
      let name = &item.name;

      // Avoid start larger than end
      let mut node_range = node_range.start.max(range.start)..node_range.end.min(range.end);
      if node_range.start > node_range.end {
        node_range.end = node_range.start;
      }
      // The tree can be stale while a background reparse is pending, so node
      // offsets may fall inside multi-byte characters of the current text.
      // Snap to char boundaries — text shaping panics on a mid-char boundary.
      node_range = self.text.clip_offset(node_range.start, Bias::Left)
        ..self.text.clip_offset(node_range.end, Bias::Right);
      if node_range.is_empty() {
        continue;
      }

      styles.push((node_range, theme.style(name.as_ref()).unwrap_or_default()));
    }

    // If the matched styles is empty, return a default range.
    if styles.is_empty() {
      return vec![(start_offset..range.end, HighlightStyle::default())];
    }

    // NOTE: DO NOT remove this comment, it is used for debugging.
    // for style in &styles {
    //     println!("---- style: {:?} - {:?}", style.0, style.1.color);
    // }
    // println!("--------------------------------");

    unique_styles(range, styles)
  }
}

/// To merge intersection ranges, let the subsequent range cover
/// the previous overlapping range and split the previous range.
///
/// From:
///
/// AA
///   BBB
///    CCCCC
///      DD
///         EEEE
///
/// To:
///
/// AABCCDDCEEEE
pub(crate) fn unique_styles(
  total_range: &Range<usize>, styles: Vec<(Range<usize>, HighlightStyle)>,
) -> Vec<(Range<usize>, HighlightStyle)> {
  if styles.is_empty() {
    return styles;
  }

  let mut events: Vec<(usize, bool, usize)> = Vec::with_capacity(styles.len() * 2);
  for (idx, (range, _)) in styles.iter().enumerate() {
    if range.start < range.end {
      events.push((range.start, true, idx));
      events.push((range.end, false, idx));
    }
  }
  events.sort_by_key(|(pos, is_start, _)| (*pos, !*is_start));

  let significant_endpoints: BTreeSet<usize> = styles.iter().map(|(r, _)| r.end).collect();

  let mut result: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
  let mut active: Vec<(usize, HighlightStyle)> = Vec::new();
  let mut prev_pos = total_range.start;
  let mut event_idx = 0;

  while event_idx < events.len() {
    let current_pos = events[event_idx].0;
    let clamped_prev = prev_pos.max(total_range.start);
    let clamped_curr = current_pos.min(total_range.end);

    if clamped_prev < clamped_curr {
      let interval = clamped_prev..clamped_curr;
      let mut top_style: Option<HighlightStyle> = None;
      for (_, style) in &active {
        if let Some(ref mut ts) = top_style {
          merge_highlight_style(ts, style);
        } else {
          top_style = Some(*style);
        }
      }
      result.push((interval, top_style.unwrap_or_default()));
    }

    let pos = current_pos;
    while event_idx < events.len() && events[event_idx].0 == pos {
      let (_, is_start, style_idx) = events[event_idx];
      if is_start {
        active.push((style_idx, styles[style_idx].1));
      } else {
        active.retain(|(idx, _)| *idx != style_idx);
      }
      event_idx += 1;
    }
    prev_pos = pos;
  }

  if prev_pos < total_range.end {
    let clamped_prev = prev_pos.max(total_range.start);
    if clamped_prev < total_range.end {
      result.push((clamped_prev..total_range.end, HighlightStyle::default()));
    }
  }

  let mut merged: Vec<(Range<usize>, HighlightStyle)> = Vec::with_capacity(result.len());
  for (range, style) in result {
    if let Some((last_range, last_style)) = merged.last_mut()
      && last_range.end == range.start
      && *last_style == style
      && !significant_endpoints.contains(&range.start)
    {
      last_range.end = range.end;
      continue;
    }
    merged.push((range, style));
  }

  merged
}

/// Merge other style (Other on top)
fn merge_highlight_style(style: &mut HighlightStyle, other: &HighlightStyle) {
  if let Some(color) = other.color {
    style.color = Some(color);
  }
  if let Some(font_weight) = other.font_weight {
    style.font_weight = Some(font_weight);
  }
  if let Some(font_style) = other.font_style {
    style.font_style = Some(font_style);
  }
  if let Some(background_color) = other.background_color {
    style.background_color = Some(background_color);
  }
  if let Some(underline) = other.underline {
    style.underline = Some(underline);
  }
  if let Some(strikethrough) = other.strikethrough {
    style.strikethrough = Some(strikethrough);
  }
  if let Some(fade_out) = other.fade_out {
    style.fade_out = Some(fade_out);
  }
}
