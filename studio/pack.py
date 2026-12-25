"""Packs the portable Windows app and the smaller file an update needs.

    python studio/pack.py <photocraft.exe> <still_preview.dll> <models folder> <output folder>

Writes <output>/Hold Still (the app's folder) and the two files a release needs:
- Download-Hold-Still.zip, the whole folder, for a first download. The site links to this name in the latest release,
  so it has no version in it;
- hold-still-<version>-windows-x64-portable.zip, which the updater fetches. It leaves out the AI models: an update
  keeps files that are not in it.
"""
import pathlib, re, shutil, sys, zipfile

root = pathlib.Path(__file__).resolve().parent.parent
exe, preview, models, out = map(pathlib.Path, sys.argv[1:5])
version = re.search(r'^version = "([^"]+)"', (root / "Cargo.toml").read_text(encoding="utf-8"), re.M)[1]
app = out / "Hold Still"
app.mkdir(parents=True, exist_ok=True)

# `still_files.rs` looks for the preview library under this name.
files = {"Hold Still.exe": exe, "Still Preview.dll": preview, "README.md": root / "studio/portable.md"}
files |= {n: root / n for n in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "ATTRIBUTION.md")}
for folder in (root / "licenses", root / "crates/ml/licenses"):
    files |= {f"licenses/{p.relative_to(folder).as_posix()}": p for p in folder.rglob("*") if p.is_file()}
for name, source in files.items():
    (app / name).parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, app / name)
(app / "portable.txt").write_text("Keeps the app's settings in the HoldStillData folder beside it. Delete this file to keep them in your Windows account.\n")
files["portable.txt"] = app / "portable.txt"
(app / "ai-models").mkdir(exist_ok=True)
for name in ("cutout.onnx", "enlarge.onnx"):
    shutil.copyfile(models / name, app / "ai-models" / name)

update = out / f"hold-still-{version}-windows-x64-portable.zip"
full = out / "Download-Hold-Still.zip"
models_too = [*files, "ai-models/cutout.onnx", "ai-models/enlarge.onnx"]
for path, prefix, names in ((update, "", files), (full, "Hold Still/", models_too)):
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
        for name in names:
            z.write(app / name, prefix + name)
    print(path, path.stat().st_size >> 20, "MB")
print(app, sum(p.stat().st_size for p in app.rglob("*") if p.is_file()) >> 20, "MB")
