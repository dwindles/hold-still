# This version: state and next steps

Based on storytold/photocraft e6f1498 (MIT OR Apache-2.0).

## What it adds

- 14 effects: engine `crates/algo/src/creative.rs`, commands `engine-core/src/cmd/creative_cmds.rs`.
  Hex Mirror and Light Burst are adapted from EffectCraft.
- 12 looks (`looks_cmds.rs`), multi-size export (`social_cmds.rs`), sprite sheets (`sprite_cmds.rs`).

- Thumbnail Maker: `thumbnail_cmds.rs`, its preview `ui-egui/src/dialogs/thumbnail_ui.rs`.
- AI Cutout and AI Enlarge: `ai_cmds.rs` and `crates/ml` (rten). Model files: `ATTRIBUTION.md`. Tests that
  need them run only with `PHOTOCRAFT_AI_MODELS` set to their folder.
- UI Color and Accent Color (`interface.uiColor`, `interface.accentColor`): `ui-egui/src/theme/user_colors.rs` lays them
  over any theme; the rows are in `prefs/prefs_ui/custom_rows/interface_colors.rs`.
- Filter layers from the Adjustments panel (`ui-egui/src/panels/properties/adjustments.rs`), and five creative effects as
  filter layers (`engine-core/src/filter_layer.rs`). A filter added to `FILTERS` needs a button there; a test checks it.
- Color Range's Layer list: `ui-egui/src/dialogs/color_range_ui/window.rs` hosts the shared controls with the extra row;
  the command's `layer` param is in `selection_cmds.rs` (`layer_alone`).
- An updater of its own: `ui-egui/src/own_update.rs`.

## Updates

The app checks the releases of `UPDATE_REPO` in `brand.rs` at start and from Help › Check for Updates; the
repository has to be public for that. A portable copy of a build without it can name one in
`update-source.txt` (`owner/name`) beside the program. A release needs a tag such as `v0.24.7`, higher than the running version, and a file
named `hold-still-0.24.7-windows-x64-portable.zip` with `Hold Still.exe` in it. `ai-models` can stay out of that zip:
files that are not in it are kept. The download is compared with the SHA-256 GitHub publishes. The app is
not code-signed, so whoever controls the repository controls the updates.

## The name

`crates/engine-core/src/brand/names.rs` holds the name, maker and credit; `brand.rs` the settings
folder, the portable folder, app id and `UPDATE_REPO`. `studio/icon.py` draws the icon. Interface text keeps "PhotoCraft" as its translation key and is
renamed when shown.

The app is Hold Still, by Hold On Quietly (holdonquietly.com); before that it was called Q.U.O.T.E. Its released program
is named `Hold Still.exe`; the build still writes `photocraft.exe`.

Before publishing: check the name for trademarks; the packaging files
(`packaging/`), the user guide (`book/`, `docs/`) and the nightly channel still carry upstream's
names and links.

## Building on the PC this was made on

`. studio/env-msvc.sh`, run from the repository folder, sets up the Microsoft toolchain (Visual Studio Build
Tools and the Windows SDK). Build files go to `target`, or to `CARGO_TARGET_DIR` if that is set. Then:

    bash studio/quick.sh build -p photocraft     # to try a change: compiles only what changed since the last time
    cargo build --release --locked -p photocraft
    python studio/pack.py target/release/photocraft.exe <models folder> <output folder>

A test build of everything takes about 40 GB with its benchmarks and debug data, so watch the free space.
More than about 5 jobs fills 32 GB of memory.

## Not done

- AI image generation (would need the user's own service key).
- The app is not signed, so Windows warns about an unknown publisher.

## Test state (24 December 2026, 0.24.9, Windows, Microsoft toolchain)

Passed: clippy with `-D warnings` on `ml`, `engine-core`, `engine`, `ui-egui`, `automation`, `algo` and the
app; `xtask layers`, `panel-commands`, `parity`, `wasm`; `panic_hunt`; the library tests of the app, `automation`
and the CLI; the AI tests with the real models; the updater's own tests; a real update from 0.24.6 to the published 0.24.7. The last full `photocraft-ui-egui` run had 12,791
passes and 11 failures, and `photocraft-engine-core` 6,741 and 1, all of them listed below.

Not repeated since 0.24.8: `wasm`, `panic_hunt`, the CLI and `ml` tests, and the whole `photocraft-engine --test it`
(0.24.9 ran its `shortcut_sets` tests).

Known failures, none in what this version adds:

- `photocraft-ui-egui`: 8 tests need the optional font and translation packs (craft-fonts, craft-i18n), which
  are not on this PC, and which of them fail varies. 5 more pass with `PHOTOCRAFT_NO_SYSTEM_FONTS=1`, which in turn makes 2
  `font_picker_stack_tests` fail. 9 others fail only in a full run under load and pass on their own.
- `photocraft-engine-core`: `an_installed_family_is_registered...` also fails only under load.
- `photocraft-automation --test it`: one test makes a symbolic link, which Windows refuses without extra rights.
- `photocraft --test it`: six `control_exit_code` tests hang. The app exits with status 2 as
  expected (checked by hand), but the `reg.exe` that `crates/text/src/cjk.rs` starts to read the
  system language can stay frozen after a quick exit and keep the test's output pipe open. One
  frozen `reg.exe` is left per such launch. Cause not found.

Not run: `xtask test-corpus` (needs a separate download), and the whole `photocraft-ui-egui --test it`.
