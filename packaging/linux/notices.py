"""Include the original notices from the locked Linux Rust dependency tree."""
import json
import platform
from pathlib import Path
import subprocess

metadata = json.loads(subprocess.check_output([
    "cargo", "metadata", "--locked", "--format-version", "1",
    "--filter-platform", f"{platform.machine()}-unknown-linux-gnu",
]))
for name in ("NOTICE", "LICENSE", "teakber/fonts/OFL.txt"):
    print(Path(name).read_text())
if Path("/opt/sdl/licenses").is_dir():
    print("See also SDL.txt, SDL_ttf.txt and zlib.txt in this directory.")
print("Rust dependencies (including build dependencies)")
for package in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
    if package["source"] is None:
        continue
    root = Path(package["manifest_path"]).parent
    files = sorted(p for p in root.iterdir() if p.is_file() and
                   p.name.lower().startswith(("license", "licence", "copying",
                                               "copyright", "notice", "unlicense")))
    if not files:
        raise SystemExit(f"Missing license file for {package['name']}")
    print(f"\n{'=' * 72}\n{package['name']} {package['version']} ({package['license']})")
    for path in files:
        print(f"\n{path.name}\n{path.read_text()}")
