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
- Filter › Parametric and Filter › Photo: engine `algo/src/parametric.rs` with `parametric/photo.rs` and `parametric/weather.rs`,
  commands `parametric_cmds.rs`. The declared parameters are the only list of settings: numbers, colours and the mode reach the
  filter in the order they are declared. Lengths are thousandths of the picture's shorter side, so previews need no scaling.
  `fxutil::smoothstep` only rises: write a fall as `1.0 - smoothstep(..)`.
- Harmonize into Scene: `layer_menu_cmds/blend_into_scene.rs` (upstream's command, which had no service to run it). AI Denoise,
  Refine Cutout Edges, Blend Layer Transition and Clean Up Layers: `scene_cmds.rs`. Quick Compare
  and the Export PNG button: `panels/title_bar.rs`.
- An updater of its own: `ui-egui/src/own_update.rs`.

## Updates

The app checks the releases of `UPDATE_REPO` in `brand.rs` at start and from Help › Check for Updates; the
repository has to be public for that. A portable copy of a build without it can name one in
`update-source.txt` (`owner/name`) beside the program. A release needs a tag such as `v0.24.7`, higher than the running version, and a file
named `hold-still-0.24.7-windows-x64-portable.zip` with `Hold Still.exe` in it. `ai-models` can stay out of that zip:
files that are not in it are kept. The download is compared with the SHA-256 GitHub publishes. A release also needs `Download-Hold-Still.zip`, under
exactly that name: holdonquietly.com links to it in the latest release. The app is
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

## The .still file type

`.still` and `.pcraft` are the same format under two names; files are told apart by their contents, not their
extension. `photocraft_format::is_native_extension` is the one place that lists the names. New documents save as
`.still`, a `.pcraft` file keeps its name, and crash-recovery files stay `.pcraft`. In the interface's own words
`brand::interface_text` swaps `.pcraft` for `.still`, so the translation keys stay as upstream wrote them; text
with a file name in it goes through `brand::shown`, which leaves file names alone.

The Learn links go to `links::LEARN` on holdonquietly.com. That page has to be online before a version that links
to it is released, and its `#smart-objects` heading has to stay.

## Pictures on .still files in Windows

`packaging/windows/still-preview` is the library Explorer loads to draw a `.still` file's picture, from the
`thumb.png` or `composite/preview.png` inside it. It and `packaging/windows/shell-notify` need `unsafe`, so they are
outside the workspace, and `cargo test` and clippy have to be run in `still-preview` separately.

`crates/ui-egui/src/still_files.rs` registers it for the signed-in user, only when they turn on File › Show Pictures on
.still Files or say yes to the question after their first `.still` save. The same command removes every key it
wrote. Explorer keeps a library it uses open, so a copy in `HoldStillData/explorer` is registered, and updates can
replace the one beside the program. A copy without `Still Preview.dll` or `portable.txt` doesn't offer the command.

A double-click starts the app again, which hands the file to the open window. Portable copies on Windows find each
other through a folder in the user's temporary folder (`single_instance::meeting_folder`).

## Before and after

`view.beforeAfter` draws the line on the canvas and `file.export.beforeAfter` saves a picture or clip. "Before" is the
History state marked in the History panel, which is the picture as opened until the user clicks another box there.

## Building on the PC this was made on

`. studio/env-msvc.sh`, run from the repository folder, sets up the Microsoft toolchain (Visual Studio Build
Tools and the Windows SDK). Build files go to `target`, or to `CARGO_TARGET_DIR` if that is set. Then:

    bash studio/quick.sh build -p photocraft     # to try a change: compiles only what changed since the last time
    cargo build --release --locked -p photocraft
    cargo build --release --locked --manifest-path packaging/windows/still-preview/Cargo.toml --target-dir target/still-preview
    python studio/pack.py target/release/photocraft.exe target/still-preview/release/still_preview.dll <models folder> <output folder>

A test build of everything takes about 40 GB with its benchmarks and debug data, so watch the free space.
More than about 5 jobs fills 32 GB of memory.

## Not done

- AI image generation (would need the user's own service key).
- The app is not signed, so Windows warns about an unknown publisher.

## Since 0.25.0 (25 December 2026, not released)

The Parametric and Photo filters, Harmonize into Scene, AI Denoise, the cutout edge, transition and layer clean-up commands and
Quick Compare. Clippy with `-D warnings` on `algo`, `engine-core`, `engine`, `ui-egui` and the app, `xtask layers`, `panel-commands`
and the parity list pass. The library tests of `engine-core` and `ui-egui` ran whole; what failed passes on its own or is listed
below. A full run beside a compile runs out of working memory and fails tests for that alone. AI Denoise takes about 18 seconds
for 750 x 750 pixels.

## Test state (24 December 2026, 0.25.0, Windows, Microsoft toolchain)

Passed: clippy with `-D warnings` on `engine-core`, `engine`, `ui-egui`, `automation`, the app and `still-preview`;
`xtask layers`, `panel-commands` and the parity list; the library tests of `engine-core` (6,755), `engine`, `automation`,
`format` and `io`, the integration tests of `format` and `io`, and `still-preview`'s. `photocraft-ui-egui`'s library had
12,806 passes; the 12 that failed are the known ones below, or passed when run again on their own. Of
`photocraft-engine --test it`, the tests on shortcuts, smart objects, actions, packages, variables, placing, saving and
opening ran. Tried in the real app: the before and after line, its JPEG, MP4 and GIF, turning the pictures on `.still`
files on and off, and opening a file while the app runs. Not seen yet: the pictures in a real Explorer window.

Not repeated since 0.24.8: `wasm`, `panic_hunt`, the CLI and `ml` tests, and the whole `photocraft-engine --test it`.

`xtask parity` builds the unoptimized app from nothing, which takes most of an hour. This gives the same file from the
quick build: `bash studio/quick.sh run -p photocraft-ui-egui --example parity -- --write docs/parity-checklist.md`.

Known failures, none in what this version adds:

- `photocraft-ui-egui`: 8 tests need the optional font and translation packs (craft-fonts, craft-i18n), which
  are not on this PC, and which of them fail varies. 5 more pass with `PHOTOCRAFT_NO_SYSTEM_FONTS=1`, which in turn makes 2
  `font_picker_stack_tests` fail. 9 others fail only in a full run under load and pass on their own.
- `photocraft-engine-core`: `an_installed_family_is_registered...` also fails only under load.
- `photocraft-format --test it`: `scratch_retry` damages the scratch file all tests share, so others fail beside it. Run it
  on its own and the rest with `--skip scratch_retry`.
- `photocraft-automation --test it`: one test makes a symbolic link, which Windows refuses without extra rights.
- `photocraft --test it`: six `control_exit_code` tests hang. The app exits with status 2 as
  expected (checked by hand), but the `reg.exe` that `crates/text/src/cjk.rs` starts to read the
  system language can stay frozen after a quick exit and keep the test's output pipe open. One
  frozen `reg.exe` is left per such launch. Cause not found.

Not run: `xtask test-corpus` (needs a separate download), and the whole `photocraft-ui-egui --test it`.
