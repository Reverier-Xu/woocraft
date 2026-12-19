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
  F: FnMut(&str) -> Option<String>,
{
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
  V: Into<String>,
{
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
  V: Into<String>,
{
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
