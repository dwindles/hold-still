# Hold Still

**A photo editor by [Hold On Quietly](https://holdonquietly.com)**

A photo editor for Windows with layers, masks, adjustments, text, brushes and PSD files.

## Open it

Double-click `Hold Still.exe`. There's nothing to install. Then drag a picture in, or press **Open**.

The app isn't code-signed, so on another PC Windows may say "unknown publisher" the first time.

## What's in it

| Where to find it | What it does |
|---|---|
| Image › Thumbnail Maker | Cuts out the person, adds your title, a badge, an outline and a background. Comes out as normal layers, so you can move and edit everything |
| Image › AI Cutout | Hides everything but the main person or object, with a mask you can fix by brush |
| Image › AI Enlarge | Makes a picture 2x or 4x bigger and draws in fine detail |
| Filter › Creative | Bloom, Color Fringe, Film Look, Glitch, Hex Mirror, Kaleidoscope, Light Burst, Pixel Sort, Retro Dither, Tri-Tone, Tube Screen, Vignette |
| Filter › Game Textures | Make Seamless, Normal Map |
| Layer › Looks | 12 one-click color looks. Each is a group of normal layers, so you can change or undo it |
| File › Export › Social Sizes | Saves one picture in up to 11 sizes for posts, stories, banners and thumbnails, with an optional file size limit |
| File › Export › Sprite Sheet | Packs your layers into one game sprite sheet, plus a JSON file listing the frames |
| Image › Sprites | Makes a sheet from your layers as a new picture, or cuts a sheet back into layers |
| Window › Adjustments | Blur, Noise, Sharpen, Effects and Stylize buttons under the icons. Each adds a layer you can change, mask, hide or delete later |
| Select › Color Range | Layer: pick colors from one layer instead of the whole picture |
| Edit › Preferences › Interface | UI Color and Accent Color: pick from 12 colors or use your own. Theme Default puts the original back |

The AI tools run on your PC. They work offline and no picture is sent anywhere.

## Take it with you

The app is portable. Settings, brush presets and crash-recovery saves stay in the `HoldStillData` folder
next to the program. To move it, close the app and copy this **whole folder** to a USB stick, another
drive or another PC. It needs 64-bit Windows.

| File or folder | What it's for |
|---|---|
| `Hold Still.exe` | The app |
| `ai-models` | The AI tools and the Thumbnail Maker's cutout. Everything else works without it |
| `portable.txt` | Keeps your settings in this folder |
| `HoldStillData` | Your settings. Made the first time you open the app |
| `licenses`, `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`, `ATTRIBUTION.md` | Keep these if you share the app |

Your pictures are not kept in this folder. They stay wherever you save them.

## Updates

The app checks [its releases](https://github.com/dwindles/hold-still/releases) when it starts, and from
Help › Check for Updates. When there is a newer one it downloads it, checks it, and swaps it in when you
restart. Your settings are kept.

## Credits

Hold Still is a modified version of [PhotoCraft](https://github.com/storytold/photocraft) by the ArtCraft
team and its contributors, who wrote almost all of it. It is not made or endorsed by them. Free to use
under the MIT or Apache 2.0 license.

AI models: IS-Net by Xuebin Qin and others (Apache 2.0), Real-ESRGAN by Xintao Wang and others (BSD
3-Clause). `ATTRIBUTION.md` has the details.
