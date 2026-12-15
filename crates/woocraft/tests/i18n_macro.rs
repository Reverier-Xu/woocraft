//! Integration coverage for the exported `t!` macro from outside the crate.

use woocraft::t;

#[test]
fn t_macro_resolves_and_interpolates_without_global_state() {
  let loading: gpui::SharedString = t!("common.loading", locale = "zh-hans");
  assert_eq!(loading.as_ref(), "加载中...");

  // Shorthand placeholder argument.
  let name = "world";
  let greeting: gpui::SharedString = t!("Hello %{name}", name);
  assert_eq!(greeting.as_ref(), "Hello world");

  // Explicit `name = expr` arguments, formatted with `Display`.
  let count = 3;
  let summary = t!(
    "%{count} files for %{name}",
    count = count,
    name = name.to_uppercase()
  );
  assert_eq!(summary.as_ref(), "3 files for WORLD");

  // An explicit locale is independent of the active locale.
  assert_eq!(
    t!("common.loading", locale = "en-us").as_ref(),
    "Loading..."
  );
}

#[test]
fn t_macro_accepts_the_active_locale_expression() {
  woocraft::set_locale("zh-hans");

  let loading = t!("common.loading", locale = woocraft::locale());
  assert_eq!(loading.as_ref(), "加载中...");

  let name = "世界";
  let greeting = t!("Hello %{name}", locale = woocraft::locale(), name = name);
  assert_eq!(greeting.as_ref(), "Hello 世界");
}
