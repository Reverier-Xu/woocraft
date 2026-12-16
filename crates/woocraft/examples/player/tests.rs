//! Colour-pipeline behaviour tests.

use super::{
  helpers::{format_bit_depth, hdr_summary, luma_summary, presentation_summary},
  *,
};

#[test]
fn reads_the_depth_out_of_output_formats() {
  assert_eq!(format_bit_depth("rgb10a2"), Some(10));
  assert_eq!(format_bit_depth("x2rgb10"), Some(10));
  assert_eq!(format_bit_depth("yuv420p10le"), Some(10));
  assert_eq!(format_bit_depth("yuv444p12le"), Some(12));
  assert_eq!(format_bit_depth("p010"), Some(10));
  assert_eq!(format_bit_depth("p210"), Some(10));
  assert_eq!(format_bit_depth("p410"), Some(10));
  assert_eq!(format_bit_depth("p012"), Some(12));
  assert_eq!(format_bit_depth("p016"), Some(16));
  // 8-bit names carry no depth marker: they must not read a channel count
  // or a subsampling/family digit as a depth.
  assert_eq!(format_bit_depth("rgb0"), None);
  assert_eq!(format_bit_depth("yuv420p"), None);
  assert_eq!(format_bit_depth("nv12"), None);
  assert_eq!(format_bit_depth("nv16"), None);
  assert_eq!(format_bit_depth("nv24"), None);
}

#[test]
fn an_hdr_source_is_reported_as_hdr_with_its_evidence() {
  let live = LiveInfo {
    transfer: Some("pq".into()),
    primaries: Some("bt.2020".into()),
    sig_peak: Some(4.0),
    output_format: Some("rgb10a2".into()),
    ..Default::default()
  };
  let summary = hdr_summary(&live);
  assert!(summary.starts_with("HDR"), "{summary}");
  assert!(summary.contains("10-bit output"), "{summary}");
  assert!(summary.contains("PQ"), "{summary}");
  assert!(summary.contains("bt.2020"), "{summary}");
}

#[test]
fn an_sdr_source_stays_sdr_even_on_a_10_bit_output() {
  let live = LiveInfo {
    transfer: Some("bt.1886".into()),
    primaries: Some("bt.709".into()),
    sig_peak: Some(1.0),
    output_format: Some("rgb10a2".into()),
    ..Default::default()
  };
  let summary = hdr_summary(&live);
  assert!(summary.starts_with("SDR"), "{summary}");
  assert!(summary.contains("10-bit output"), "{summary}");
}

#[test]
fn an_hdr_source_over_an_eight_bit_target_is_reported_as_tone_mapped() {
  let live = LiveInfo {
    transfer: Some("pq".into()),
    primaries: Some("bt.2020".into()),
    sig_peak: Some(4.0),
    output_format: None,
    ..Default::default()
  };
  let summary = presentation_summary(&live);
  assert!(summary.contains("tone mapped"), "{summary}");
  assert!(summary.contains("8-bit"), "{summary}");
}

#[test]
fn an_empty_player_reports_sdr_and_no_numbers() {
  let live = LiveInfo::default();
  assert_eq!(hdr_summary(&live), "SDR");
  assert_eq!(luma_summary(&live), "—");
}
