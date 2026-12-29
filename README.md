<p align="center"><img src="assets/app-icon/hicolor/256x256/apps/ai.storyteller.photocraft.png" width="128" height="128" alt="A crying eye inside a camera's viewfinder marks"></p>

# Hold Still

**A photo editor by [Hold On Quietly](https://holdonquietly.com)**

A native image editor in Rust: layers, masks, adjustment layers, layer styles, type, vectors,
brushes and PSD files.

It is a modified version of [PhotoCraft](https://github.com/storytold/photocraft) by the ArtCraft
team and its contributors, who wrote almost all of it. It is not made or endorsed by them.

## Download

For 64-bit Windows: get `Download-Hold-Still.zip` from the
[latest release](https://github.com/dwindles/hold-still/releases/latest), extract all of it, and open
`Hold Still.exe`. There is nothing to install, and it updates itself. The app isn't code-signed, so Windows
may warn about an unknown publisher the first time.

## What this version adds

| Where | What |
|---|---|
| Filter › Creative | Bloom, Color Fringe, Film Look, Glitch, Hex Mirror, Kaleidoscope, Light Burst, Pixel Sort, Retro Dither, Tri-Tone, Tube Screen, Vignette |
| Filter › Parametric | 21 effects that look the same at any size: Black and White Vintage, Block Glitch, Chromatic Aberration, Color, Distortion, Duotone, Embroidery, Color Emboss, Glass, Halftone, Hologram, Oil Painting, Pattern Generator, Pixelate, Rain, Scratched Photo, Snow, Spherify, Sticker, Symmetry, Vintage Photo |
| Filter › Photo | Remove Haze and Glare, Remove Blemishes, Light Sources (up to three lamps), Glow, Light, Color and Vibrance, Camera Angle, Wrap Around Object |
| Filter › Game Textures | Make Seamless, Normal Map |
| Layer › Looks | Twelve one-click color looks, made of ordinary adjustment layers you can edit afterwards |
| File › Export › Social Sizes | One picture saved at up to eleven common post, story, banner and thumbnail sizes, with an optional file size limit |
| Image › Thumbnail Maker | Cuts out the person, adds a big title, badge, outline and background, and makes an editable thumbnail in five sizes |
| Image › AI Cutout | Hides everything but the main person or object, with an editable mask |
| Image › AI Enlarge | Makes a picture 2 or 4 times larger and draws in fine detail |
| Image › AI Denoise | Clears noise and JPEG blocks into a new layer |
| Layer › Harmonize into Scene | Matches a pasted layer to the picture below it in color and light, with a shadow and a reflection |
| Layer › Refine Cutout Edges, Blend Layer Transition, Clean Up Layers | Cleaner hair and edges, a soft fade into the layers below, and empty layers deleted and unnamed ones named |
| Quick Compare, beside the Update button | Click for a line between before and after, hold to see before |
| Export PNG, beside Quick Compare | Saves a flat PNG without the File menu. It follows the format picked in Export Preferences |
| View › Before and After, File › Export › Before and After | A line to drag between the original and the edit, saved as a picture, an MP4 or a GIF |
| File › Show Pictures on .still Files | In Windows, folders show the picture on each `.still` file, and a double-click opens it |
| File › Export › Sprite Sheet, Image › Sprites | Pack layers into a sheet with a JSON frame list, or slice a sheet into layers |

The AI tools run on your own computer, and no picture is sent anywhere. Their two model files go in
an `ai-models` folder beside the program (`ATTRIBUTION.md` says where they come from).

Like everything else in the editor, each one also works from the command line
(`photocraft-cli commands` lists them) and through its automation server.

<h4>🧰 72 tools</h4>
Move · Artboard · Rectangular and Elliptical Marquee · Single Row Marquee · Single Column Marquee · Selection Brush · Lasso · Polygonal Lasso · Magnetic Lasso · Object Selection · Quick Selection · Magic Wand · Crop · Perspective Crop · Slice · Slice Select · Frame · Eyedropper · Color Sampler · Ruler · Note · Count · Remove · Spot Healing Brush · Healing Brush · Patch · Content-Aware Move · Red Eye · Brush · Pencil · Mixer Brush · Color Replacement · Clone Stamp · Pattern Stamp · History Brush · Art History Brush · Eraser · Background Eraser · Magic Eraser · Gradient · Paint Bucket · Outline Fill · Blur · Sharpen · Smudge · Adjustment Brush · Dodge · Burn · Sponge · Pen · Freeform Pen · Curvature Pen · Add Anchor Point · Delete Anchor Point · Convert Point · Horizontal and Vertical Type · Horizontal and Vertical Type Mask · Path Selection · Direct Selection · Rectangle · Ellipse · Triangle · Polygon · Star · Line · Custom Shape · Hand · Rotate View · Zoom

## Building

`cargo build --release -p photocraft -p photocraft-cli`, with the toolchain in
`rust-toolchain.toml` and, on Windows, the Visual Studio C++ tools and the Windows SDK. The
programs keep their original file names. To rename the app, see `crates/engine-core/src/brand.rs`.
`studio/NOTES.md` has the state of this version.

## License

MIT or Apache-2.0, at your option: [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE),
[`NOTICE`](NOTICE). Assets and adapted code are listed in [`ATTRIBUTION.md`](ATTRIBUTION.md).
