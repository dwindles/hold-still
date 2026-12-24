# App icon

A crying eye inside a camera's viewfinder marks (`rx=112` of 512). At 32 pixels and below the marks are bolder and the
picture is closer in. The file names are the
ones the build and packaging scripts expect from upstream.

`python studio/icon.py`, run from the repository root with Pillow installed, makes every size from `studio/icon-eye.webp`: the
Linux `hicolor` PNGs, `photocraft.ico` (Windows), `photocraft-1024.png` and `photocraft.icns` (padded
to Apple's 824/1024 grid), and the SVGs. Provenance and licence: `LICENSE.txt`.
