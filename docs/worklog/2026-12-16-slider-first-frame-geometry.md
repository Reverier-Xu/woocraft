# 2026-12-16 — paint sliders correctly on their first frame

- **Area:** `widgets/slider`, `widgets/switch` (shared rail helpers).
- **Symptom:** opening the title-bar zoom popover showed the slider starting at
  0 and then moving to the preset zoom value.
- **Root cause:** the slider painted its rail spans, thumb and ticks from
  `SliderState::bounds` recorded during the previous frame's prepaint. On the
  first render `bounds` is still the default zero rect, so `travel_length` was
  zero and every piece collapsed at the leading edge (the "0" state). The
  prepaint callback then recorded the real bounds without notifying/redrawing,
  so the correct geometry appeared only on a later frame — previously hidden by
  the popover entrance animation, exposed after popup animations were removed.
- **Fix:**
  - Position rail spans, thumb pills and ticks with layout-relative shares plus
    fixed pixel margins (`RailPoint`, `rail_span_relative`), so their placement
    resolves from the current layout on the first frame and never depends on
    stale bounds.
  - Keep `SliderState::bounds` only for pointer coordinate mapping and preview
    anchoring; updated its doc comment accordingly.
  - Removed `RailGeometry`; passed the fixed rail length explicitly to the
    shared `rail_span` helper used by the switch, and kept `RailShape` to the
    style fields both controls share.
- **Verification:** Formatter, clippy, workspace tests and feature checks; a
  temporary visual check confirmed horizontal and vertical rails paint at the
  preset value on the first frame (removed again per the test policy).
- **Remaining / follow-ups:** none.
