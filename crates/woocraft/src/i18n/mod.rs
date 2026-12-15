use std::{
  borrow::Cow,
  collections::HashMap,
  ops::Deref,
  sync::{
    LazyLock, Once, RwLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
  },
};

use gpui::SharedString;

/// The locale used when none is configured and the final fallback for every
/// lookup.
pub const DEFAULT_LOCALE: &str = "en-us";

/// Locales woocraft ships translations for, in menu display order.
///
/// The list targets the mainstream UI-localization languages (roughly the
/// CLDR "modern" locale set, ordered by global usage): East Asian, major
/// European and major South-East Asian languages. Right-to-left languages
/// (Arabic, Hebrew, Persian, Urdu) are intentionally absent until RTL layout
/// support lands. Applications narrow this list down to their own subset via
/// the title-bar language APIs; they can also register additional locales at
/// runtime with [`load_locale`].
pub const SUPPORTED_LOCALES: &[&str] = &[
  "en-us", "zh-hans", "zh-hant", "ja-jp", "ko-kr", "es-es", "fr-fr", "de-de", "pt-br", "it-it",
  "ru-ru", "uk-ua", "pl-pl", "nl-nl", "tr-tr", "vi-vn", "th-th", "id-id", "ms-my", "hi-in",
  "sv-se", "da-dk", "nb-no", "fi-fi", "el-gr", "cs-cz", "hu-hu", "ro-ro",
];

/// Domain every builtin translation key lives under.
///
/// Keys are canonicalized before lookup: the bare form (`menu.file`) and the
/// fully qualified form (`tech.woooo.woocraft.menu.file`) address the same
/// translation, both in the builtin tables and in the application store.
pub const WOOCRAFT_I18N_DOMAIN: &str = "tech.woooo.woocraft";

const WOOCRAFT_I18N_DOMAIN_PREFIX: &str = "tech.woooo.woocraft.";

type LocaleTranslations = HashMap<String, String>;
type CustomLocaleStore = HashMap<String, LocaleTranslations>;
type TranslationCache = HashMap<String, HashMap<String, SharedString>>;
/// Cache of [`available_locales`], keyed by translation generation.
type AvailableLocalesCache = RwLock<Option<(u64, Vec<String>)>>;

static CUSTOM_LOCALES: LazyLock<RwLock<CustomLocaleStore>> =
  LazyLock::new(|| RwLock::new(HashMap::new()));

static TRANSLATION_CACHE: LazyLock<RwLock<TranslationCache>> =
  LazyLock::new(|| RwLock::new(HashMap::new()));

static DISPLAY_NAME_CACHE: LazyLock<RwLock<HashMap<String, SharedString>>> =
  LazyLock::new(|| RwLock::new(HashMap::new()));

static CACHE_GENERATION: AtomicU64 = AtomicU64::new(0);

static LOCALE_EXPLICITLY_SET: AtomicBool = AtomicBool::new(false);

static DEFAULT_LOCALE_INIT: Once = Once::new();

/// Strips woocraft's builtin domain prefix so bare and fully qualified keys
/// share one canonical spelling.
fn canonical_key(key: &str) -> &str {
  key.strip_prefix(WOOCRAFT_I18N_DOMAIN_PREFIX).unwrap_or(key)
}

/// Maps alias tags and language-only tags onto one of the shipped locales.
///
/// Regional variants of shipped languages (`fr-ca`, `de-at`, `pt-pt`,
/// `es-mx`, `en-gb`, …) are deliberately left alone.
fn normalize_alias(tag: &str) -> Option<&'static str> {
  match tag {
    "zh" | "zh-cn" | "zh-sg" | "zh-hans" => Some("zh-hans"),
    "zh-tw" | "zh-hk" | "zh-mo" | "zh-hant" => Some("zh-hant"),
    "en" => Some("en-us"),
    "ja" | "jp" => Some("ja-jp"),
    "ko" => Some("ko-kr"),
    "es" => Some("es-es"),
    "fr" => Some("fr-fr"),
    "de" => Some("de-de"),
    "pt" => Some("pt-br"),
    "it" => Some("it-it"),
    "ru" => Some("ru-ru"),
    "uk" => Some("uk-ua"),
    "pl" => Some("pl-pl"),
    "nl" => Some("nl-nl"),
    "tr" => Some("tr-tr"),
    "vi" => Some("vi-vn"),
    "th" => Some("th-th"),
    "id" => Some("id-id"),
    "ms" => Some("ms-my"),
    "hi" => Some("hi-in"),
    "sv" => Some("sv-se"),
    "da" => Some("da-dk"),
    // Norwegian bokmål is the default variant of the macro language `no`.
    "nb" | "nn" | "no" => Some("nb-no"),
    "fi" => Some("fi-fi"),
    "el" => Some("el-gr"),
    "cs" => Some("cs-cz"),
    "hu" => Some("hu-hu"),
    "ro" => Some("ro-ro"),
    _ if tag.starts_with("zh-hans-") => Some("zh-hans"),
    _ if tag.starts_with("zh-hant-") => Some("zh-hant"),
    _ => None,
  }
}

/// Sanitizes a locale tag and applies exact/boundary alias mappings, borrowing
/// the input when it already is a normalized non-aliased tag.
fn normalize_locale_cow(locale: &str) -> Cow<'_, str> {
  let trimmed = locale.trim();
  if trimmed.is_empty() {
    return Cow::Borrowed(DEFAULT_LOCALE);
  }

  let mut normalized = None;
  if trimmed
    .bytes()
    .any(|byte| byte.is_ascii_uppercase() || byte == b'_' || byte == b'.' || byte == b'@')
  {
    let mut value = trimmed.to_ascii_lowercase().replace('_', "-");
    if let Some((prefix, _)) = value.split_once('.') {
      let len = prefix.len();
      value.truncate(len);
    }
    if let Some((prefix, _)) = value.split_once('@') {
      let len = prefix.len();
      value.truncate(len);
    }
    normalized = Some(value);
  }

  let base = normalized.as_deref().unwrap_or(trimmed);
  if base.is_empty() {
    return Cow::Borrowed(DEFAULT_LOCALE);
  }

  // POSIX's portable `C`/`POSIX` locale names select the default locale.
  if matches!(base, "c" | "posix") {
    return Cow::Borrowed(DEFAULT_LOCALE);
  }

  if let Some(mapped) = normalize_alias(base) {
    return Cow::Borrowed(mapped);
  }

  match normalized {
    Some(value) => Cow::Owned(value),
    None => Cow::Borrowed(trimmed),
  }
}

/// Maps a locale tag onto its canonical spelling.
///
/// Trims, lowercases, converts `_` to `-` and strips `.`/`@` suffixes
/// (`zh_CN.UTF-8` → `zh-hans`, `sr_RS@latin` → `sr-rs`). Empty tags and the
/// POSIX `C`/`POSIX` locale names map to [`DEFAULT_LOCALE`]. Language-only and
/// Chinese aliases map to their shipped default with exact or hyphen-boundary
/// matching, so `en-usfoo` is not mistaken for `en-us`. Regional variants of
/// shipped languages (`fr-ca`, `pt-pt`, `de-at`, `en-gb`, …) are preserved;
/// unknown tags pass through lowercased and hyphenated.
pub fn normalize_locale(locale: &str) -> String {
  normalize_locale_cow(locale).into_owned()
}

/// Maps a candidate locale's language to the default shipped variant, e.g.
/// `fr-ca` → `fr` → `fr-fr`.
///
/// The bare `zh` parent of `zh-hant` maps to `zh-hant` rather than the
/// `zh-hans` alias so Traditional Chinese never inherits Simplified Chinese.
fn language_default_locale(tag: &str, original_locale: &str) -> Option<&'static str> {
  if SUPPORTED_LOCALES.contains(&tag) {
    return None;
  }
  if tag == "zh" && (original_locale == "zh-hant" || original_locale.starts_with("zh-hant-")) {
    return Some("zh-hant");
  }
  let language = tag.split('-').next().unwrap_or(tag);
  normalize_alias(language)
}

fn push_unique(chain: &mut Vec<String>, tag: &str) {
  if !chain.iter().any(|existing| existing == tag) {
    chain.push(tag.to_string());
  }
}

/// Ordered fallback chain for a normalized locale: the exact locale, its
/// RFC 4647 parents, then the shipped language default for each candidate,
/// deduplicated while preserving order.
fn fallback_chain(locale: &str) -> Vec<String> {
  let mut chain = Vec::new();
  push_unique(&mut chain, locale);

  let mut current = locale;
  while let Some(parent) = crate::_rust_i18n_lookup_fallback(current) {
    if parent.is_empty() || parent == current {
      break;
    }
    push_unique(&mut chain, parent);
    current = parent;
  }

  let base_len = chain.len();
  for index in 0..base_len {
    let candidate = chain[index].clone();
    if let Some(default_locale) = language_default_locale(&candidate, locale) {
      push_unique(&mut chain, default_locale);
    }
  }

  chain
}

/// Resolution chain for `locale`, in lookup order: the normalized locale, its
/// RFC 4647 parents, and the shipped language default for each candidate,
/// deduplicated while preserving order.
///
/// Crate-internal companion of the translation lookup so UI such as the
/// title-bar language menu maps a regional locale (`fr-ca`) onto the shipped
/// entry it resolves to (`fr-fr`).
pub(crate) fn locale_candidates(locale: &str) -> Vec<String> {
  fallback_chain(&normalize_locale(locale))
}

/// Resolves `key` in `locale` along the fallback chain, checking the custom
/// store first and then the builtin backend for each exact candidate.
///
/// The terminal [`DEFAULT_LOCALE`] fallback is only applied when
/// `include_default` is true; display-name lookup excludes it so an unknown
/// custom locale does not inherit the English name.
fn resolve_translation_in_chain(
  normalized_locale: &str, canonical_key: &str, include_default: bool,
) -> Option<String> {
  let chain = fallback_chain(normalized_locale);
  let builtin_key = format!("{WOOCRAFT_I18N_DOMAIN}.{canonical_key}");
  let backend = crate::_rust_i18n_backend();
  let custom_locales = CUSTOM_LOCALES
    .read()
    .unwrap_or_else(|poisoned| poisoned.into_inner());

  for candidate in &chain {
    if let Some(value) = custom_locales
      .get(candidate)
      .and_then(|translations| translations.get(canonical_key))
    {
      return Some(value.clone());
    }
    if let Some(value) = rust_i18n::Backend::translate(backend, candidate, &builtin_key) {
      return Some(value.into_owned());
    }
  }

  if include_default && !chain.iter().any(|candidate| candidate == DEFAULT_LOCALE) {
    if let Some(value) = custom_locales
      .get(DEFAULT_LOCALE)
      .and_then(|translations| translations.get(canonical_key))
    {
      return Some(value.clone());
    }
    if let Some(value) = rust_i18n::Backend::translate(backend, DEFAULT_LOCALE, &builtin_key) {
      return Some(value.into_owned());
    }
  }

  None
}

fn invalidate_translation_cache() {
  CACHE_GENERATION.fetch_add(1, Ordering::AcqRel);
  TRANSLATION_CACHE
    .write()
    .unwrap_or_else(|poisoned| poisoned.into_inner())
    .clear();
}

/// Clears the per-locale display-name cache.
///
/// Display names depend on the custom-locale store (`i18n.name`) and the
/// builtin tables, *not* on the active locale, so a `set_locale` call does not
/// need to clear this. Only custom-locale mutations invalidate it.
fn invalidate_display_name_cache() {
  DISPLAY_NAME_CACHE
    .write()
    .unwrap_or_else(|poisoned| poisoned.into_inner())
    .clear();
}

/// Fetches a cached translation template, resolving and caching it on a miss.
///
/// Only successful resolutions are cached, so literal widget labels passed
/// through the macro cannot grow the cache without bound.
fn cached_template_for_normalized(
  normalized_locale: &str, canonical_key: &str,
) -> Option<SharedString> {
  {
    let cache = TRANSLATION_CACHE
      .read()
      .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(template) = cache
      .get(normalized_locale)
      .and_then(|translations| translations.get(canonical_key))
    {
      return Some(template.clone());
    }
  }

  let generation = CACHE_GENERATION.load(Ordering::Acquire);
  let resolved = resolve_translation_in_chain(normalized_locale, canonical_key, true)?;
  let template = SharedString::from(resolved);

  let mut cache = TRANSLATION_CACHE
    .write()
    .unwrap_or_else(|poisoned| poisoned.into_inner());
  if CACHE_GENERATION.load(Ordering::Acquire) == generation {
    cache
      .entry(normalized_locale.to_string())
      .or_default()
      .insert(canonical_key.to_string(), template.clone());
  }

  Some(template)
}

fn cached_display_name_for_normalized(normalized_locale: &str) -> Option<SharedString> {
  {
    let cache = DISPLAY_NAME_CACHE
      .read()
      .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(name) = cache.get(normalized_locale) {
      return Some(name.clone());
    }
  }

  let generation = CACHE_GENERATION.load(Ordering::Acquire);
  let resolved = resolve_translation_in_chain(normalized_locale, "i18n.name", false)?;
  let name = SharedString::from(resolved);

  let mut cache = DISPLAY_NAME_CACHE
    .write()
    .unwrap_or_else(|poisoned| poisoned.into_inner());
  if CACHE_GENERATION.load(Ordering::Acquire) == generation {
    cache.insert(normalized_locale.to_string(), name.clone());
  }

  Some(name)
}

fn interpolate(template: &str, args: &[(&str, String)]) -> SharedString {
  // Fast paths for the common 0/1/2-argument forms, so a `t!` call with a
  // couple of placeholders does not allocate two `Vec`s per frame.
  match args {
    [] => SharedString::from(template),
    [(name, value)] => {
      let patterns = [*name];
      let values = [Cow::Borrowed(value.as_str())];
      SharedString::from(rust_i18n::replace_patterns_cow(
        template, &patterns, &values,
      ))
    }
    [(name1, value1), (name2, value2)] => {
      let patterns = [*name1, *name2];
      let values = [
        Cow::Borrowed(value1.as_str()),
        Cow::Borrowed(value2.as_str()),
      ];
      SharedString::from(rust_i18n::replace_patterns_cow(
        template, &patterns, &values,
      ))
    }
    _ => {
      let patterns = args.iter().map(|(name, _)| *name).collect::<Vec<&str>>();
      let values = args
        .iter()
        .map(|(_, value)| Cow::Borrowed(value.as_str()))
        .collect::<Vec<Cow<'_, str>>>();
      SharedString::from(rust_i18n::replace_patterns_cow(
        template, &patterns, &values,
      ))
    }
  }
}

/// Cached translation helper for the [`t!`] macro.
#[doc(hidden)]
pub fn __translate_cached(key: impl AsRef<str>) -> SharedString {
  let active = locale();
  __translate_cached_in_locale(&*active, key)
}

/// Cached translation helper for the [`t!`] macro with an explicit locale.
#[doc(hidden)]
pub fn __translate_cached_in_locale(locale: impl AsRef<str>, key: impl AsRef<str>) -> SharedString {
  let normalized = normalize_locale_cow(locale.as_ref());
  let key = key.as_ref();
  let canonical = canonical_key(key);
  cached_template_for_normalized(normalized.as_ref(), canonical)
    .unwrap_or_else(|| SharedString::from(key))
}

/// Cached translation helper for the [`t!`] macro with `%{name}` arguments.
#[doc(hidden)]
pub fn __translate_cached_with_args(key: impl AsRef<str>, args: &[(&str, String)]) -> SharedString {
  let active = locale();
  __translate_cached_in_locale_with_args(&*active, key, args)
}

/// Cached translation helper for the [`t!`] macro with an explicit locale and
/// `%{name}` arguments.
#[doc(hidden)]
pub fn __translate_cached_in_locale_with_args(
  locale: impl AsRef<str>, key: impl AsRef<str>, args: &[(&str, String)],
) -> SharedString {
  let normalized = normalize_locale_cow(locale.as_ref());
  let key = key.as_ref();
  let canonical = canonical_key(key);
  match cached_template_for_normalized(normalized.as_ref(), canonical) {
    Some(template) => interpolate(&template, args),
    None => interpolate(key, args),
  }
}

/// Translates a key in the active locale, returning a [`gpui::SharedString`].
///
/// `t!(key)` looks up `key` in the active locale and returns the cached
/// translation, or the key itself when no translation exists. `t!(key, name)`
/// and `t!(key, name = expr, count = other)` interpolate rust-i18n `%{name}`
/// placeholders (unmatched placeholders are preserved). `t!(key, locale =
/// expr, ...)` selects an explicit locale; `locale =` is reserved as the first
/// argument after the key, while a shorthand `locale` argument remains a
/// normal placeholder value.
///
/// ```ignore
/// let name = "world";
/// let greeting = woocraft::t!("app.greeting", name);
/// let count = woocraft::t!("app.count", locale = "fr-fr", count = 3);
/// ```
///
/// Missing translations return the original key (interpolated when arguments
/// are supplied) and are never cached.
#[macro_export]
macro_rules! t {
  ($key:expr $(,)?) => {
    $crate::i18n::__translate_cached($key)
  };
  ($key:expr, locale = $locale:expr $(,)?) => {
    $crate::i18n::__translate_cached_in_locale(&*($locale), $key)
  };
  ($key:expr, locale = $locale:expr, $($rest:tt)+) => {
    $crate::t!(@collect_locale $key, $locale; []; $($rest)+)
  };
  ($key:expr, $($rest:tt)+) => {
    $crate::t!(@collect $key; []; $($rest)+)
  };

  (@collect $key:expr; [$(($name:expr, $value:expr))*];) => {
    $crate::i18n::__translate_cached_with_args(
      $key,
      &[$(($name, ::std::format!("{}", $value))),*],
    )
  };
  (@collect $key:expr; [$($pairs:tt)*]; $name:ident = $value:expr, $($rest:tt)*) => {
    $crate::t!(@collect $key; [$($pairs)* (::core::stringify!($name), $value)]; $($rest)*)
  };
  (@collect $key:expr; [$($pairs:tt)*]; $name:ident = $value:expr) => {
    $crate::t!(@collect $key; [$($pairs)* (::core::stringify!($name), $value)];)
  };
  (@collect $key:expr; [$($pairs:tt)*]; $name:ident, $($rest:tt)*) => {
    $crate::t!(@collect $key; [$($pairs)* (::core::stringify!($name), $name)]; $($rest)*)
  };
  (@collect $key:expr; [$($pairs:tt)*]; $name:ident) => {
    $crate::t!(@collect $key; [$($pairs)* (::core::stringify!($name), $name)];)
  };

  (@collect_locale $key:expr, $locale:expr; [$(($name:expr, $value:expr))*];) => {
    $crate::i18n::__translate_cached_in_locale_with_args(
      &*($locale),
      $key,
      &[$(($name, ::std::format!("{}", $value))),*],
    )
  };
  (@collect_locale $key:expr, $locale:expr; [$($pairs:tt)*]; $name:ident = $value:expr, $($rest:tt)*) => {
    $crate::t!(@collect_locale $key, $locale; [$($pairs)* (::core::stringify!($name), $value)]; $($rest)*)
  };
  (@collect_locale $key:expr, $locale:expr; [$($pairs:tt)*]; $name:ident = $value:expr) => {
    $crate::t!(@collect_locale $key, $locale; [$($pairs)* (::core::stringify!($name), $value)];)
  };
  (@collect_locale $key:expr, $locale:expr; [$($pairs:tt)*]; $name:ident, $($rest:tt)*) => {
    $crate::t!(@collect_locale $key, $locale; [$($pairs)* (::core::stringify!($name), $name)]; $($rest)*)
  };
  (@collect_locale $key:expr, $locale:expr; [$($pairs:tt)*]; $name:ident) => {
    $crate::t!(@collect_locale $key, $locale; [$($pairs)* (::core::stringify!($name), $name)];)
  };
}

/// Sets the active locale from the environment when no explicit locale has
/// been chosen yet.
///
/// Reads `LC_ALL`, then `LC_MESSAGES`, then `LANG`, falling back to
/// [`DEFAULT_LOCALE`]; applications that already called [`set_locale`] keep
/// their choice.
pub fn init() {
  if LOCALE_EXPLICITLY_SET.load(Ordering::Acquire) {
    return;
  }
  let locale = detect_locale();
  set_locale(&locale);
}

fn detect_locale_with<F>(mut lookup: F) -> String
where
  F: FnMut(&str) -> Option<String>, {
  for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
    if let Some(value) = lookup(name).filter(|value| !value.trim().is_empty()) {
      return normalize_locale(&value);
    }
  }
  DEFAULT_LOCALE.to_string()
}

/// Detects the locale from `LC_ALL`, `LC_MESSAGES` and `LANG`, in that order,
/// returning a normalized tag or [`DEFAULT_LOCALE`].
pub fn detect_locale() -> String {
  detect_locale_with(|name| std::env::var(name).ok())
}

/// Returns the active locale.
///
/// Before any [`set_locale`] or [`init`] call, the first access initializes the
/// active locale to [`DEFAULT_LOCALE`] instead of leaving rust-i18n's bare `en`
/// default in place; an explicit or detected locale chosen first is never
/// overridden.
#[inline]
pub fn locale() -> impl Deref<Target = str> {
  DEFAULT_LOCALE_INIT.call_once(|| {
    if !LOCALE_EXPLICITLY_SET.load(Ordering::Acquire) {
      rust_i18n::set_locale(DEFAULT_LOCALE);
    }
  });
  rust_i18n::locale()
}

/// Sets the active locale, normalizing it and invalidating cached lookups.
#[inline]
pub fn set_locale(tag: &str) {
  let normalized = normalize_locale_cow(tag);
  LOCALE_EXPLICITLY_SET.store(true, Ordering::Release);
  // No-op when the normalized locale is unchanged: `set_locale` clears the
  // translation caches and bumps the generation, so re-setting the same locale
  // (a system-appearance sync, a redundant title-bar click) must not throw
  // away cached templates or force `LocaleCache` dependents to rebuild.
  let current = locale();
  if &*current == normalized.as_ref() {
    return;
  }
  rust_i18n::set_locale(normalized.as_ref());
  invalidate_translation_cache();
}

/// Cache of [`available_locales`], keyed by [`translation_generation`]. The
/// builtin set is compile-time and custom locales only change through the
/// mutations that bump the generation, so one value per generation is correct
/// and keeps the title-bar language menu from rebuilding the list every frame.
static AVAILABLE_LOCALES_CACHE: LazyLock<AvailableLocalesCache> =
  LazyLock::new(|| RwLock::new(None));

/// Every locale that has translations: the shipped set, whatever the builtin
/// tables provide, and every non-empty custom locale, without duplicates.
/// Custom locales are appended in sorted order.
pub fn available_locales() -> Vec<String> {
  let generation = CACHE_GENERATION.load(Ordering::Acquire);
  {
    let cached = AVAILABLE_LOCALES_CACHE
      .read()
      .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((cached_generation, locales)) = cached.as_ref()
      && *cached_generation == generation
    {
      return locales.clone();
    }
  }

  let mut locales = SUPPORTED_LOCALES
    .iter()
    .map(|locale| (*locale).to_string())
    .collect::<Vec<_>>();

  for locale in rust_i18n::available_locales!() {
    let locale = normalize_locale(&locale);
    if !locales.iter().any(|existing| existing == &locale) {
      locales.push(locale);
    }
  }

  for locale in custom_locales() {
    if !locales.iter().any(|existing| existing == &locale) {
      locales.push(locale);
    }
  }

  *AVAILABLE_LOCALES_CACHE
    .write()
    .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((generation, locales.clone()));
  locales
}

/// Registers (or replaces) an application's whole translation table for
/// `locale`.
///
/// Keys are canonicalized, so bare and woocraft-domain keys behave
/// identically and applications may override builtin translations. An empty
/// table removes the locale. Use [`extend_locale`] to add entries without
/// dropping the ones already registered.
pub fn load_locale<I, K, V>(locale: impl AsRef<str>, translations: I)
where
  I: IntoIterator<Item = (K, V)>,
  K: Into<String>,
  V: Into<String>, {
  let locale = normalize_locale(locale.as_ref());
  let mut table = HashMap::new();
  for (key, value) in translations {
    let key = key.into();
    table.insert(canonical_key(&key).to_string(), value.into());
  }

  let mut custom_locales = CUSTOM_LOCALES
    .write()
    .unwrap_or_else(|poisoned| poisoned.into_inner());
  if table.is_empty() {
    custom_locales.remove(&locale);
  } else {
    custom_locales.insert(locale, table);
  }
  drop(custom_locales);
  invalidate_translation_cache();
  invalidate_display_name_cache();
}

/// Adds application translations to `locale`, keeping what is already
/// registered there.
///
/// Keys are canonicalized, so woocraft-domain keys are stored alongside bare
/// keys and can override builtin translations.
pub fn extend_locale<I, K, V>(locale: impl AsRef<str>, translations: I)
where
  I: IntoIterator<Item = (K, V)>,
  K: Into<String>,
  V: Into<String>, {
  let locale = normalize_locale(locale.as_ref());
  // Consume the caller's iterator before taking the store lock: a lazy
  // iterator may call back into i18n, and a panicking iterator must not
  // poison the lock or apply a partial update.
  let mut additions: HashMap<String, String> = HashMap::new();
  for (key, value) in translations {
    let key = key.into();
    additions.insert(canonical_key(&key).to_string(), value.into());
  }

  if !additions.is_empty() {
    let mut custom_locales = CUSTOM_LOCALES
      .write()
      .unwrap_or_else(|poisoned| poisoned.into_inner());
    custom_locales.entry(locale).or_default().extend(additions);
  }
  invalidate_translation_cache();
  invalidate_display_name_cache();
}

/// Removes a custom locale's translation table, returning whether it existed.
pub fn remove_locale(locale: impl AsRef<str>) -> bool {
  let locale = normalize_locale(locale.as_ref());
  let removed = CUSTOM_LOCALES
    .write()
    .unwrap_or_else(|poisoned| poisoned.into_inner())
    .remove(&locale)
    .is_some();
  invalidate_translation_cache();
  invalidate_display_name_cache();
  removed
}

/// Removes every custom locale translation table.
pub fn clear_custom_locales() {
  CUSTOM_LOCALES
    .write()
    .unwrap_or_else(|poisoned| poisoned.into_inner())
    .clear();
  invalidate_translation_cache();
  invalidate_display_name_cache();
}

/// Sorted names of every registered, non-empty custom locale.
pub fn custom_locales() -> Vec<String> {
  let custom_locales = CUSTOM_LOCALES
    .read()
    .unwrap_or_else(|poisoned| poisoned.into_inner());
  let mut locales = custom_locales
    .iter()
    .filter(|(_, translations)| !translations.is_empty())
    .map(|(locale, _)| locale.clone())
    .collect::<Vec<_>>();
  locales.sort();
  locales
}

/// Snapshot of the custom translations registered for `locale`, keyed by
/// canonical key.
pub fn custom_translations(locale: impl AsRef<str>) -> HashMap<String, String> {
  let locale = normalize_locale(locale.as_ref());
  CUSTOM_LOCALES
    .read()
    .unwrap_or_else(|poisoned| poisoned.into_inner())
    .get(&locale)
    .cloned()
    .unwrap_or_default()
}

/// Whether `key` resolves in `locale` (including fallback and the final
/// [`DEFAULT_LOCALE`] fallback).
pub fn has_translation(locale: impl AsRef<str>, key: impl AsRef<str>) -> bool {
  let normalized = normalize_locale_cow(locale.as_ref());
  let key = key.as_ref();
  resolve_translation_in_chain(normalized.as_ref(), canonical_key(key), true).is_some()
}

/// Monotonic counter bumped whenever translations, locales or the cached
/// active locale change. Useful for external memoization.
pub fn translation_generation() -> u64 {
  CACHE_GENERATION.load(Ordering::Acquire)
}

/// Human-readable name of `locale`, for language menus.
///
/// The locale is normalized first. A custom `i18n.name` translation wins;
/// otherwise the builtin native name is resolved along the locale's fallback
/// chain (so `fr-ca` can use `fr-fr` and `en-gb` can use `en-us`). The global
/// [`DEFAULT_LOCALE`] fallback is not appended to this chain, so an unknown
/// custom locale without a registered name returns its normalized tag itself
/// instead of the English name.
pub fn locale_display_name(locale: impl AsRef<str>) -> String {
  let normalized = normalize_locale_cow(locale.as_ref());
  match cached_display_name_for_normalized(normalized.as_ref()) {
    Some(name) => name.to_string(),
    None => normalized.into_owned(),
  }
}

#[cfg(test)]
mod tests {
  use std::{
    cell::Cell,
    collections::{BTreeSet, HashMap},
    sync::{LazyLock, Mutex, MutexGuard},
  };

  use super::*;

  static TEST_LOCALE_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

  /// Serializes tests that touch the global custom-locale store, cache and
  /// active locale. Restores the previous active locale after each test.
  struct LocaleTestGuard {
    _guard: MutexGuard<'static, ()>,
    previous_locale: String,
  }

  impl LocaleTestGuard {
    fn new() -> Self {
      let guard = TEST_LOCALE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
      let previous_locale = locale().to_string();
      clear_custom_locales();
      Self {
        _guard: guard,
        previous_locale,
      }
    }
  }

  impl Drop for LocaleTestGuard {
    fn drop(&mut self) {
      clear_custom_locales();
      set_locale(&self.previous_locale);
    }
  }

  fn cache_has(locale: &str, key: &str) -> bool {
    TRANSLATION_CACHE
      .read()
      .unwrap_or_else(|poisoned| poisoned.into_inner())
      .get(locale)
      .is_some_and(|translations| translations.contains_key(key))
  }

  #[test]
  fn test_translate_resolves_keys_and_keeps_literals() {
    let _guard = LocaleTestGuard::new();

    // Application keys registered through `load_locale` and `extend_locale`.
    load_locale(
      "zh-hans",
      HashMap::from([("app.greeting".to_string(), "你好".to_string())]),
    );
    extend_locale("zh-hans", [("app.farewell", "再见")]);
    assert_eq!(t!("app.greeting", locale = "zh-hans"), "你好");
    assert_eq!(t!("app.farewell", locale = "zh-hans"), "再见");

    // Registered data wins over a builtin key of the same name ...
    extend_locale("zh-hans", [("menu.help", "自定义帮助")]);
    assert_eq!(t!("menu.help", locale = "zh-hans"), "自定义帮助");

    // ... including keys written in the fully qualified woocraft domain.
    load_locale(
      "en-us",
      HashMap::from([(
        format!("{WOOCRAFT_I18N_DOMAIN}.common.loading"),
        "Custom loading".to_string(),
      )]),
    );
    assert_eq!(t!("common.loading", locale = "en-us"), "Custom loading");
    assert_eq!(
      t!("tech.woooo.woocraft.common.loading", locale = "en-us"),
      "Custom loading"
    );

    // Builtin keys resolve bare and fully qualified.
    assert_eq!(t!("menu.file", locale = "zh-hans"), "文件");
    assert_eq!(
      t!("tech.woooo.woocraft.menu.file", locale = "en-us"),
      "File"
    );

    // Anything matching neither source is returned verbatim, which is what
    // lets widgets accept literal labels without leaking `<locale>.<key>`.
    assert_eq!(t!("New File", locale = "en-us"), "New File");
    assert_eq!(t!("新建文件", locale = "zh-hans"), "新建文件");
    assert_eq!(
      t!("some.unregistered.key", locale = "en-us"),
      "some.unregistered.key"
    );
  }

  #[test]
  fn test_bare_and_qualified_keys_are_equivalent_in_custom_store() {
    let _guard = LocaleTestGuard::new();

    load_locale(
      "en-us",
      [("menu.file", "Custom File"), ("app.bare", "Bare value")],
    );
    assert_eq!(t!("menu.file", locale = "en-us"), "Custom File");
    assert_eq!(
      t!("tech.woooo.woocraft.menu.file", locale = "en-us"),
      "Custom File"
    );
    assert_eq!(t!("app.bare", locale = "en-us"), "Bare value");
    assert_eq!(
      t!("tech.woooo.woocraft.app.bare", locale = "en-us"),
      "Bare value"
    );

    load_locale(
      "en-us",
      [(
        format!("{WOOCRAFT_I18N_DOMAIN}.app.qualified"),
        "Qualified value",
      )],
    );
    assert_eq!(t!("app.qualified", locale = "en-us"), "Qualified value");
    assert_eq!(
      t!("tech.woooo.woocraft.app.qualified", locale = "en-us"),
      "Qualified value"
    );

    assert_eq!(
      custom_translations("en-us"),
      HashMap::from([("app.qualified".to_string(), "Qualified value".to_string())])
    );
  }

  #[test]
  fn test_translate_falls_back_through_locale_chain() {
    let _guard = LocaleTestGuard::new();

    // `en-gb` ships nothing of its own; it resolves through the `en` subtag
    // and the mapped `en-us` default.
    assert_eq!(normalize_locale("en-gb"), "en-gb");
    assert_eq!(t!("common.loading", locale = "en-gb"), "Loading...");

    // A custom translation may be registered for a parent locale only.
    load_locale(
      "xx",
      HashMap::from([("app.greeting".to_string(), "custom greeting".to_string())]),
    );
    assert_eq!(t!("app.greeting", locale = "xx-latn"), "custom greeting");

    // Custom keys registered only for en-us resolve from other locales via
    // the terminal DEFAULT_LOCALE fallback.
    load_locale("en-us", [("app.only_en", "English only")]);
    assert_eq!(t!("app.only_en", locale = "fr-fr"), "English only");
    assert!(has_translation("fr-fr", "app.only_en"));
    assert!(has_translation("fr-fr", "common.loading"));
    assert!(!has_translation("fr-fr", "app.not_registered"));
  }

  #[test]
  fn test_zh_hant_does_not_fall_back_to_zh_hans() {
    let _guard = LocaleTestGuard::new();

    // A key registered only for Simplified Chinese must not leak into
    // Traditional Chinese through the bare `zh` parent.
    load_locale("zh-hans", [("app.zh_only", "仅简体")]);
    assert_eq!(t!("app.zh_only", locale = "zh-hans"), "仅简体");
    assert_eq!(t!("app.zh_only", locale = "zh-cn"), "仅简体");
    assert_eq!(t!("app.zh_only", locale = "zh-hant"), "app.zh_only");
    assert_eq!(t!("app.zh_only", locale = "zh-hant-tw"), "app.zh_only");
    assert!(!has_translation("zh-hant", "app.zh_only"));
    assert!(
      !locale_candidates("zh-hant")
        .iter()
        .any(|candidate| candidate == "zh-hans")
    );
    assert_eq!(
      locale_candidates("zh-hant"),
      vec!["zh-hant".to_string(), "zh".to_string()]
    );

    // Simplified and Traditional builtin tables still resolve their own
    // translations.
    assert_eq!(t!("common.loading", locale = "zh-hans"), "加载中...");
    assert_eq!(t!("common.loading", locale = "zh-hant"), "載入中...");
  }

  #[test]
  fn test_fallback_does_not_shadow_current_locale_builtin() {
    let _guard = LocaleTestGuard::new();

    // A custom en-us override must not shadow fr-fr's own builtin translation,
    // and a custom override of a per-locale builtin wins at that locale.
    load_locale("en-us", [("menu.about", "Custom About")]);
    assert_eq!(t!("menu.about", locale = "fr-fr"), "À propos");
    assert_eq!(t!("menu.about", locale = "en-us"), "Custom About");

    // Custom per-locale translation overrides the builtin at that locale.
    load_locale("fr-fr", [("menu.about", "Mon à propos")]);
    assert_eq!(t!("menu.about", locale = "fr-fr"), "Mon à propos");
    // ... but a fallback locale does not override a closer candidate.
    assert_eq!(t!("menu.about", locale = "fr-ca"), "Mon à propos");
  }

  #[test]
  fn test_macro_no_args_shorthand_expr_multiple_and_locale() {
    let _guard = LocaleTestGuard::new();
    set_locale("zh-hans");
    load_locale(
      "zh-hans",
      [
        ("app.greet", "你好%{name}"),
        ("app.count", "%{count} 个 %{item}"),
        ("app.unknown", "保留 %{missing} 和 %{name}"),
        ("app.locale_arg", "locale=%{locale}"),
      ],
    );
    // No args: cached shared string clone.
    let first = t!("menu.file");
    let second = t!("menu.file");
    assert_eq!(first.as_ref(), "文件");
    assert_eq!(first, second);
    assert!(cache_has("zh-hans", "menu.file"));

    // Shorthand local identifier, Display-formatted.
    let name = "世界";
    assert_eq!(t!("app.greet", name), "你好世界");

    // Multiple explicit expressions.
    let count = 3;
    assert_eq!(t!("app.count", count = count, item = "文件"), "3 个 文件");

    // Dynamic key expression.
    let key = "app.greet";
    assert_eq!(t!(key, name = "动态"), "你好动态");

    // Explicit locale, with and without arguments.
    assert_eq!(t!("common.loading", locale = "zh-hans"), "加载中...");
    assert_eq!(
      t!("app.greet", locale = "zh-hans", name = "显式"),
      "你好显式"
    );
    // The active locale is an opaque `impl Deref<Target = str>`, which the
    // `locale =` arm accepts directly.
    assert_eq!(t!("common.loading", locale = locale()), "加载中...");
    assert_eq!(
      t!("app.greet", locale = locale(), name = "当前"),
      "你好当前"
    );
    // Explicit locale is not normalized into the active locale and can name a
    // custom locale; unknown tags still pass through.
    load_locale("xx", [("app.greet", "xx %{name}")]);
    assert_eq!(t!("app.greet", locale = "xx-Latn", name = "a"), "xx a");

    // Shorthand `locale` is a normal placeholder argument.
    let locale = "value";
    assert_eq!(t!("app.locale_arg", locale), "locale=value");

    // Unknown placeholders are preserved, unfinished placeholders too.
    assert_eq!(t!("app.unknown", name = "X"), "保留 %{missing} 和 X");
    load_locale("zh-hans", [("app.unfinished", "Hi %{name")]);
    assert_eq!(t!("app.unfinished", name = "X"), "Hi %{name");

    // Missing keys return the interpolated literal, never `<locale>.<key>`.
    assert_eq!(t!("Missing %{who}", who = "you"), "Missing you");
    assert_eq!(t!("New File"), "New File");
  }

  #[test]
  fn test_macro_evaluates_key_and_args_once() {
    let _guard = LocaleTestGuard::new();
    set_locale("en-us");
    load_locale("en-us", [("app.once", "%{a}-%{b}")]);

    let key_calls = Cell::new(0);
    let a_calls = Cell::new(0);
    let b_calls = Cell::new(0);

    let result = t!(
      {
        key_calls.set(key_calls.get() + 1);
        "app.once"
      },
      a = {
        a_calls.set(a_calls.get() + 1);
        "A"
      },
      b = {
        b_calls.set(b_calls.get() + 1);
        "B"
      }
    );
    assert_eq!(result, "A-B");
    assert_eq!(key_calls.get(), 1);
    assert_eq!(a_calls.get(), 1);
    assert_eq!(b_calls.get(), 1);
  }

  #[test]
  fn test_cache_hits_invalidations_and_generation() {
    let _guard = LocaleTestGuard::new();
    set_locale("en-us");

    let start = translation_generation();
    load_locale("en-us", [("app.cached", "one")]);
    let after_load = translation_generation();
    assert!(after_load > start);

    assert_eq!(t!("app.cached"), "one");
    assert!(cache_has("en-us", "app.cached"));

    // Cache hit returns the same value without touching generation.
    assert_eq!(t!("app.cached"), "one");
    assert_eq!(translation_generation(), after_load);

    // Missing keys are not cached.
    assert_eq!(t!("some.missing.label"), "some.missing.label");
    assert!(!cache_has("en-us", "some.missing.label"));
    assert!(cache_has("en-us", "app.cached"));

    // Custom data mutation invalidates cache and bumps generation.
    extend_locale("en-us", [("app.cached", "two")]);
    let after_extend = translation_generation();
    assert!(after_extend > after_load);
    assert!(!cache_has("en-us", "app.cached"));
    assert_eq!(t!("app.cached"), "two");

    // set_locale clears the cache and bumps generation.
    let before_set = translation_generation();
    set_locale("zh-hans");
    assert!(translation_generation() > before_set);
    assert!(!cache_has("en-us", "app.cached"));

    load_locale("zh-hans", [("app.zh_only", "三")]);
    assert_eq!(t!("app.zh_only"), "三");
    assert!(cache_has("zh-hans", "app.zh_only"));

    let before_remove = translation_generation();
    assert!(remove_locale("zh-hans"));
    assert!(translation_generation() > before_remove);
    assert!(!cache_has("zh-hans", "app.zh_only"));
    assert_eq!(t!("app.zh_only"), "app.zh_only");

    let before_clear = translation_generation();
    load_locale("zh-hans", [("app.zh_only", "四")]);
    assert_eq!(t!("app.zh_only"), "四");
    clear_custom_locales();
    assert!(translation_generation() > before_clear);
    assert!(!cache_has("zh-hans", "app.zh_only"));
  }

  #[test]
  fn set_locale_is_a_noop_when_unchanged() {
    let _guard = LocaleTestGuard::new();
    set_locale("en-us");
    load_locale("en-us", [("app.cached", "one")]);
    assert_eq!(t!("app.cached"), "one");
    assert!(cache_has("en-us", "app.cached"));

    let before = translation_generation();
    set_locale("en-us");
    assert_eq!(
      translation_generation(),
      before,
      "re-setting the unchanged locale must not bump the generation"
    );
    assert!(
      cache_has("en-us", "app.cached"),
      "re-setting the unchanged locale must not clear the translation cache"
    );
    assert_eq!(t!("app.cached"), "one");
  }

  #[test]
  fn test_locale_cache_rebuilds_on_generation_change() {
    let _guard = LocaleTestGuard::new();
    set_locale("en-us");
    load_locale("en-us", [("app.month", "One")]);

    let cache = crate::LocaleCache::<String>::new();
    let builds = Cell::new(0);
    let build = || {
      builds.set(builds.get() + 1);
      t!("app.month").to_string()
    };

    // Same locale and generation: the cached value is reused.
    assert_eq!(cache.get(build), "One");
    assert_eq!(builds.get(), 1);
    assert_eq!(cache.get(build), "One");
    assert_eq!(builds.get(), 1);

    // A runtime mutation bumps `translation_generation()`; even though the
    // locale is unchanged the cache must rebuild.
    extend_locale("en-us", [("app.month", "Two")]);
    assert_eq!(cache.get(build), "Two");
    assert_eq!(builds.get(), 2);
    assert_eq!(cache.get(build), "Two");
    assert_eq!(builds.get(), 2);
  }

  #[test]
  fn test_locale_defaults_to_en_us_before_init() {
    let _guard = LocaleTestGuard::new();

    // First access lazily picks the shipped default instead of rust-i18n's
    // bare `en`.
    assert_eq!(&*locale(), "en-us");
    assert_eq!(t!("common.loading"), "Loading...");

    set_locale("fr-fr");
    assert_eq!(&*locale(), "fr-fr");
    assert_eq!(t!("common.loading"), "Chargement...");
  }

  #[test]
  fn test_normalize_locale_aliases_and_preserves_regions() {
    // Encoding/modifier suffixes and underscores.
    assert_eq!(normalize_locale("zh_CN.UTF-8"), "zh-hans");
    assert_eq!(normalize_locale("sr_RS@latin"), "sr-rs");
    assert_eq!(normalize_locale(""), "en-us");
    assert_eq!(normalize_locale("   "), "en-us");

    // POSIX's portable locale names select the default locale.
    assert_eq!(normalize_locale("C"), "en-us");
    assert_eq!(normalize_locale("c"), "en-us");
    assert_eq!(normalize_locale("C.UTF-8"), "en-us");
    assert_eq!(normalize_locale("POSIX"), "en-us");

    // Chinese alias mapping with exact or hyphen-boundary matching.
    assert_eq!(normalize_locale("zh"), "zh-hans");
    assert_eq!(normalize_locale("zh-cn"), "zh-hans");
    assert_eq!(normalize_locale("zh-sg"), "zh-hans");
    assert_eq!(normalize_locale("zh-hans"), "zh-hans");
    assert_eq!(normalize_locale("zh-hans-cn"), "zh-hans");
    assert_eq!(normalize_locale("zh-hansfoo"), "zh-hansfoo");
    assert_eq!(normalize_locale("zh-cn-extra"), "zh-cn-extra");
    assert_eq!(normalize_locale("zh-tw"), "zh-hant");
    assert_eq!(normalize_locale("zh-hk"), "zh-hant");
    assert_eq!(normalize_locale("zh-mo"), "zh-hant");
    assert_eq!(normalize_locale("zh-hant"), "zh-hant");
    assert_eq!(normalize_locale("zh-hant-tw"), "zh-hant");
    assert_eq!(normalize_locale("zh-hantfoo"), "zh-hantfoo");

    // Language-only tags map to the shipped default.
    for (tag, expected) in [
      ("en", "en-us"),
      ("ja", "ja-jp"),
      ("jp", "ja-jp"),
      ("ko", "ko-kr"),
      ("es", "es-es"),
      ("fr", "fr-fr"),
      ("de", "de-de"),
      ("pt", "pt-br"),
      ("it", "it-it"),
      ("ru", "ru-ru"),
      ("uk", "uk-ua"),
      ("pl", "pl-pl"),
      ("nl", "nl-nl"),
      ("tr", "tr-tr"),
      ("vi", "vi-vn"),
      ("th", "th-th"),
      ("id", "id-id"),
      ("ms", "ms-my"),
      ("hi", "hi-in"),
      ("sv", "sv-se"),
      ("da", "da-dk"),
      ("nb", "nb-no"),
      ("nn", "nb-no"),
      ("no", "nb-no"),
      ("fi", "fi-fi"),
      ("el", "el-gr"),
      ("cs", "cs-cz"),
      ("hu", "hu-hu"),
      ("ro", "ro-ro"),
    ] {
      assert_eq!(normalize_locale(tag), expected, "alias {tag}");
    }

    // Regional variants of shipped languages are preserved.
    for tag in ["fr-ca", "es-mx", "de-at", "pt-pt", "en-gb", "en-usfoo"] {
      assert_eq!(normalize_locale(tag), tag);
    }

    // Unknown locales pass through lowercased and hyphenated.
    assert_eq!(normalize_locale("xx-Latn"), "xx-latn");
    assert_eq!(normalize_locale("xx_Latn"), "xx-latn");
  }

  #[test]
  fn test_builtin_locales_cover_all_en_us_keys() {
    let backend = crate::_rust_i18n_backend();
    let messages_for = |locale: &str| -> HashMap<String, String> {
      rust_i18n::Backend::messages_for_locale(backend, locale)
        .unwrap_or_else(|| panic!("no built-in translations for {locale}"))
        .into_iter()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect()
    };

    let reference = messages_for(DEFAULT_LOCALE);
    assert!(
      !reference.is_empty(),
      "{DEFAULT_LOCALE} must expose built-in translation keys"
    );
    let media_prefix = format!("{WOOCRAFT_I18N_DOMAIN}.media.");
    let reference_media = reference
      .keys()
      .filter(|key| key.starts_with(&media_prefix))
      .cloned()
      .collect::<BTreeSet<_>>();
    assert!(
      !reference_media.is_empty(),
      "{DEFAULT_LOCALE} must expose media translation keys"
    );

    for locale in SUPPORTED_LOCALES {
      let messages = messages_for(locale);
      let missing = reference
        .keys()
        .filter(|key| !messages.contains_key(*key))
        .cloned()
        .collect::<BTreeSet<_>>();
      let extra = messages
        .keys()
        .filter(|key| !reference.contains_key(*key))
        .cloned()
        .collect::<BTreeSet<_>>();
      let missing_media = reference_media
        .iter()
        .filter(|key| !messages.contains_key(*key))
        .cloned()
        .collect::<BTreeSet<_>>();
      assert!(
        missing.is_empty() && extra.is_empty(),
        "locale {locale} must expose the same keys as {DEFAULT_LOCALE}: \
         missing {missing:?} (media missing: {missing_media:?}), extra {extra:?}"
      );
      for (key, value) in &messages {
        assert!(
          !value.trim().is_empty(),
          "locale {locale} has an empty value for {key}"
        );
      }
    }
  }

  #[test]
  fn test_locale_display_name() {
    let _guard = LocaleTestGuard::new();

    assert_eq!(locale_display_name("zh-CN"), "简体中文");
    assert_eq!(locale_display_name("fr-CA"), "Français");
    assert_eq!(locale_display_name("en-GB"), "English (US)");

    // Unknown custom locales return their normalized tag, not English.
    assert_eq!(locale_display_name("xx-latn"), "xx-latn");

    // Custom i18n.name translations work along the fallback chain.
    load_locale("xx", [("i18n.name", "Custom XX")]);
    assert_eq!(locale_display_name("xx-latn"), "Custom XX");

    // Custom per-locale display names override builtins.
    load_locale("fr-fr", [("i18n.name", "Français perso")]);
    assert_eq!(locale_display_name("fr-ca"), "Français perso");

    // Every shipped locale has a native display name distinct from its tag.
    for locale in SUPPORTED_LOCALES {
      let name = locale_display_name(*locale);
      assert!(!name.is_empty(), "display name for {locale}");
      assert_ne!(name, *locale, "display name for {locale}");
    }
  }

  #[test]
  fn test_custom_locale_management() {
    let _guard = LocaleTestGuard::new();

    load_locale("zz", [("a", "1")]);
    load_locale("aa", [("b", "2")]);
    assert_eq!(custom_locales(), vec!["aa", "zz"]);
    assert_eq!(
      custom_translations("zz"),
      HashMap::from([("a".to_string(), "1".to_string())])
    );

    // available_locales has no duplicates and appends custom locales sorted.
    let locales = available_locales();
    assert_eq!(
      locales.iter().filter(|locale| *locale == "en-us").count(),
      1
    );
    for builtin in SUPPORTED_LOCALES {
      assert!(locales.iter().any(|locale| locale.as_str() == *builtin));
    }
    let aa = locales.iter().position(|locale| locale == "aa").unwrap();
    let zz = locales.iter().position(|locale| locale == "zz").unwrap();
    assert!(aa < zz);

    // extend merges and empty extend does not create a locale entry.
    extend_locale("zz", [("c", "3")]);
    assert_eq!(custom_translations("zz").len(), 2);
    extend_locale("empty", std::iter::empty::<(&str, &str)>());
    assert!(!custom_locales().iter().any(|locale| locale == "empty"));

    // load replaces the whole table; empty load removes the locale.
    load_locale("zz", [("only", "value")]);
    assert_eq!(
      custom_translations("zz"),
      HashMap::from([("only".to_string(), "value".to_string())])
    );
    load_locale("zz", std::iter::empty::<(&str, &str)>());
    assert!(!custom_locales().iter().any(|locale| locale == "zz"));
    assert!(!available_locales().iter().any(|locale| locale == "zz"));

    // remove reports whether the locale existed.
    assert!(!remove_locale("zz"));
    load_locale("zz", [("a", "1")]);
    assert!(remove_locale("zz"));
    assert!(!custom_locales().iter().any(|locale| locale == "zz"));

    clear_custom_locales();
    assert!(custom_locales().is_empty());
    assert!(custom_translations("zz").is_empty());
  }

  #[test]
  fn test_extend_locale_collects_before_mutating_store() {
    let _guard = LocaleTestGuard::new();
    load_locale("zz", [("existing", "value")]);

    // A panicking iterator leaves the store untouched and unpoisoned because
    // entries are collected before the write lock is taken.
    let mut yielded = 0;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
      extend_locale(
        "zz",
        std::iter::from_fn(|| {
          yielded += 1;
          if yielded == 1 {
            Some(("partial", "should not apply"))
          } else {
            panic!("iterator failed mid-way")
          }
        }),
      );
    }));
    assert!(result.is_err());
    assert_eq!(
      custom_translations("zz"),
      HashMap::from([("existing".to_string(), "value".to_string())])
    );

    // The store is not poisoned: a later extend still merges normally.
    extend_locale("zz", [("after", "ok")]);
    assert_eq!(
      custom_translations("zz"),
      HashMap::from([
        ("existing".to_string(), "value".to_string()),
        ("after".to_string(), "ok".to_string()),
      ])
    );

    // A lazy iterator that calls i18n APIs while being consumed cannot
    // deadlock because the write lock is only taken afterwards.
    extend_locale("zz", {
      let mut count = 0;
      std::iter::from_fn(move || {
        count += 1;
        (count <= 2).then(|| {
          let current = custom_translations("zz");
          (format!("lazy{count}"), format!("{}", current.len()))
        })
      })
    });
    let zz = custom_translations("zz");
    assert_eq!(zz.get("lazy1").map(String::as_str), Some("2"));
    assert_eq!(zz.get("lazy2").map(String::as_str), Some("2"));

    // Empty iterator still does not create a locale entry.
    extend_locale("empty", std::iter::empty::<(&str, &str)>());
    assert!(!custom_locales().iter().any(|locale| locale == "empty"));
  }

  #[test]
  fn test_detect_locale_and_init_respects_explicit_locale() {
    let _guard = LocaleTestGuard::new();

    assert_eq!(
      detect_locale_with(|name| match name {
        "LC_ALL" => Some("zh_CN.UTF-8".to_string()),
        "LC_MESSAGES" => Some("fr_FR.UTF-8".to_string()),
        "LANG" => Some("en_GB.UTF-8".to_string()),
        _ => None,
      }),
      "zh-hans"
    );
    assert_eq!(
      detect_locale_with(|name| match name {
        "LC_ALL" => Some("".to_string()),
        "LC_MESSAGES" => Some("fr_FR".to_string()),
        "LANG" => Some("pt_PT".to_string()),
        _ => None,
      }),
      "fr-fr"
    );
    assert_eq!(
      detect_locale_with(|name| match name {
        "LANG" => Some("pt_PT".to_string()),
        _ => None,
      }),
      "pt-pt"
    );
    assert_eq!(
      detect_locale_with(|name| match name {
        "LANG" => Some("C.UTF-8".to_string()),
        _ => None,
      }),
      "en-us"
    );
    assert_eq!(detect_locale_with(|_| None), "en-us");

    set_locale("xx-init-guard");
    init();
    assert_eq!(&*locale(), "xx-init-guard");
  }
}
