# 2026-12-21 — examples: real pictures for the avatar rows

- **Related audit:** none
- **Scope:**
  - `crates/woocraft/examples/assets/external/ada.jpg`, `grace.jpg`,
    `katherine.jpg`
  - `crates/woocraft/examples/support/mod.rs`
  - `crates/woocraft/examples/controls.rs`
  - `crates/woocraft/examples/chat_message.rs`
- **Decisions / changes:**
  - Both examples only ever showed the fallback avatar (initials or the
    placeholder icon), so the image path and the avatar's look next to a photo
    were never on screen.
  - Three public-domain portraits are added as example-owned assets: Ada
    Lovelace (Wikimedia Commons), Grace Hopper (US Navy) and Katherine Johnson
    (NASA). Square crops, 128 px, ~3–6 KB each — the same three names the chat
    example already uses as authors.
  - `support::ExampleAssets` serves them under the `external/` prefix through
    `CombinedSource` + `woocraft::Assets`, the pattern `markdown` already uses.
    It carries `#[allow(dead_code)]`, because every example pulls `support` in
    and only the image-showing ones construct it.
  - `controls`: a new "Avatar · image" row at all three sizes and an
    `AvatarGroup` mixing three photos, a placeholder and an initials avatar.
  - `chat_message`: the seed messages and the random replies attach the portrait
    when the author has one (`avatar_for` / `message` helpers); the identities
    without a photo keep the initials fallback, and the checklist line now reads
    "Avatar with initials or a real picture".
  - The library's `Assets` embedding is left untouched: a demo photo does not
    belong in the shipped component library.
- **Verification:**
  - `cargo clippy -p woocraft --examples -- -D warnings` — passed
  - `cargo build -p woocraft --example controls --example chat_message` —
    passed
  - Both binaries launch and stay up (no panic on load); the sandbox has no
    display, so the on-screen result still needs a look.
- **Remaining / follow-ups:**
  - Eyeball `cargo run -p woocraft --example controls` (Avatar · image, and the
    photo `AvatarGroup`) and `cargo run -p woocraft --example chat_message`.
