# App icon

A crescent moon and a four-point spark on a dusk tile (`rx=112` of 512). The file names are the
ones the build and packaging scripts expect from upstream.

`python studio/icon.py`, run from the repository root with Pillow installed, draws every size: the
Linux `hicolor` PNGs, `photocraft.ico` (Windows), `photocraft-1024.png` and `photocraft.icns` (padded
to Apple's 824/1024 grid), and the SVGs. Provenance and licence: `LICENSE.txt`.
