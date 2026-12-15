//! Round-trip and validation tests for the optional `serde` support.
//!
//! These tests only compile when the `serde` feature is enabled, which is what
//! `cargo test -p woocraft-colors --all-features` exercises.

#![cfg(feature = "serde")]

use woocraft_colors::{Hct, Srgb, Tone};

#[test]
fn tone_round_trips() {
  for tone in [0.0, 40.0, 100.0] {
    let tone = Tone::new(tone);
    let json = serde_json::to_string(&tone).expect("serializes");
    let back: Tone = serde_json::from_str(&json).expect("deserializes");
    assert_eq!(tone, back);
  }
}

#[test]
fn tone_deserialization_clamps() {
  // The wire value is a plain number; deserialization must go through
  // `Tone::new` so an out-of-range value is clamped, not stored raw.
  let above: Tone = serde_json::from_str("150.0").expect("parses");
  assert_eq!(above, Tone::MAX);

  let below: Tone = serde_json::from_str("-3.0").expect("parses");
  assert_eq!(below, Tone::MIN);
}

#[test]
fn srgb_round_trips() {
  let color = Srgb::with_alpha(0.25, 0.5, 0.75, 0.5);
  let json = serde_json::to_string(&color).expect("serializes");
  let back: Srgb = serde_json::from_str(&json).expect("deserializes");
  assert_eq!(color, back);
}

#[test]
fn srgb_deserialization_normalizes() {
  // Channels are documented as `0.0..=1.0`; a deserialized value must not
  // break that even when the wire carries out-of-range numbers.
  let color: Srgb = serde_json::from_str(r#"{"r":1.5,"g":-0.2,"b":0.5,"a":2.0}"#).expect("parses");
  assert_eq!(color.r, 1.0);
  assert_eq!(color.g, 0.0);
  assert_eq!(color.b, 0.5);
  assert_eq!(color.a, 1.0);
}

#[test]
fn hct_round_trips() {
  for hex in ["#6750a4", "#123456", "#6750a480"] {
    let hct = Hct::from_hex(hex).expect("hex parses");
    let json = serde_json::to_string(&hct).expect("serializes");
    let back: Hct = serde_json::from_str(&json).expect("deserializes");
    assert_eq!(
      hct.srgb().to_hex(),
      back.srgb().to_hex(),
      "{hex} did not round trip"
    );
    assert!(
      (hct.srgb().a - back.srgb().a).abs() < 1e-9,
      "{hex}: alpha {} did not round trip",
      hct.srgb().a
    );
  }
}

#[test]
fn hct_deserialization_recomputes_srgb() {
  // A stale `srgb` field in the wire format must be ignored: the cached sRGB
  // is recomputed from the coordinates, so the two can never disagree.
  let hct: Hct = serde_json::from_str(
    r#"{"hue":250.0,"chroma":48.0,"tone":40.0,"alpha":1.0,"srgb":{"r":1.0,"g":1.0,"b":1.0,"a":1.0}}"#,
  )
  .expect("parses");

  assert!(
    (hct.tone().value() - 40.0).abs() < 1.0,
    "tone drifted to {}",
    hct.tone()
  );
  assert_ne!(
    hct.srgb().to_hex(),
    "#FFFFFF",
    "stale white cache was not recomputed"
  );

  // Recomputing from the same coordinates is idempotent.
  let again = Hct::new(hct.hue(), hct.chroma(), hct.tone());
  assert_eq!(hct.srgb().to_hex(), again.srgb().to_hex());
}
