# craft-theme, with this app's name

A copy of `crates/theme` from <https://github.com/storytold/craft-libs> at rev
`38719a0d79162411776ddf5944e1c278b57c1863` (MIT OR Apache-2.0, license files beside this one).

The shared Preferences › Appearance group shows an app under the name `SUITE_APPS` in `src/id.rs`
gives its id, and that list calls this app by its upstream name. Differences from the original:

- `SUITE_APPS`: `photocraft` is shown as "Hold Still". The id is unchanged.
- The crate's own tests and golden files are left out, and `Cargo.toml` names its dependencies directly.

When the workspace moves to another craft-libs rev, copy the crate again from that rev, make the same
changes and set the rev in `Cargo.toml` here.
