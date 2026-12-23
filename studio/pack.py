"""Packs the portable Windows app and the smaller file an update needs.

    python studio/pack.py <photocraft.exe> <models folder> <output folder>

Writes <output>/Hold Still (the app's folder) and <output>/hold-still-<version>-windows-x64-portable.zip, which
leaves out the AI models: an update keeps files that are not in it.
"""
import pathlib, re, shutil, sys, zipfile

root = pathlib.Path(__file__).resolve().parent.parent
exe, models, out = map(pathlib.Path, sys.argv[1:4])
version = re.search(r'^version = "([^"]+)"', (root / "Cargo.toml").read_text(encoding="utf-8"), re.M)[1]
app = out / "Hold Still"
app.mkdir(parents=True, exist_ok=True)

files = {"Hold Still.exe": exe, "README.md": root / "studio/portable.md"}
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
with zipfile.ZipFile(update, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
    for name in files:
        z.write(app / name, name)
print(app, sum(p.stat().st_size for p in app.rglob("*") if p.is_file()) >> 20, "MB")
print(update, update.stat().st_size >> 20, "MB")
