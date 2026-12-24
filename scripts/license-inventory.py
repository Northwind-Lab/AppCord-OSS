"""Produce private dependency-license evidence; no network upload or application execution."""
import argparse
import collections
import hashlib
import json
import pathlib
import re
import shutil
import subprocess
import tomllib

parser = argparse.ArgumentParser()
parser.add_argument("--output", required=True)
args = parser.parse_args()
root = pathlib.Path(__file__).resolve().parents[1]
out = pathlib.Path(args.output).resolve()
out.mkdir(parents=True, exist_ok=True)
notice_re = re.compile(r"^(license|licence|copying|notice|copyright|unlicense)([._ -].*)?$", re.I)
rows = []

def collect(kind, key, base, declared, license_file=None):
    if not base.is_dir():
        return []
    paths = [p for p in base.iterdir() if p.is_file() and notice_re.match(p.name)]
    if license_file:
        p = (base / license_file).resolve()
        if p.is_relative_to(base.resolve()) and p.is_file() and p not in paths:
            paths.append(p)
    result = []
    dest = out / "notices" / kind / hashlib.sha256(key.encode()).hexdigest()[:20]
    for p in sorted(paths):
        dest.mkdir(parents=True, exist_ok=True)
        name = p.name
        shutil.copyfile(p, dest / name)
        result.append(str((dest / name).relative_to(out)).replace("\\", "/"))
    return result

for label, folder in (("core", root), ("desktop", root / "desktop" / "src-tauri")):
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1",
         "--manifest-path", str(folder / "Cargo.toml")], cwd=root))
    locked = tomllib.loads((folder / "Cargo.lock").read_text(encoding="utf-8"))["package"]
    found = set()
    for p in meta["packages"]:
        if not p.get("source"):
            continue
        key = (p["name"], p["version"], p["source"])
        found.add(key)
        notices = collect("rust", "|".join(key), pathlib.Path(p["manifest_path"]).parent,
                          p.get("license"), p.get("license_file"))
        rows.append({"graph": label, "name": p["name"], "version": p["version"],
                     "source": p["source"], "license": p.get("license"),
                     "license_file": p.get("license_file"), "notices": notices})
    for p in locked:
        if p.get("source") and (p["name"], p["version"], p["source"]) not in found:
            rows.append({"graph": label, "name": p["name"], "version": p["version"],
                         "source": p["source"], "license": None,
                         "notices": [], "unresolved": "lock entry absent from metadata graph"})

npm = json.loads((root / "desktop" / "package-lock.json").read_text(encoding="utf-8"))
for path, p in npm["packages"].items():
    if not path:
        continue
    base = root / "desktop" / path
    name = p.get("name", path.split("node_modules/")[-1])
    rows.append({"graph": "npm", "name": name, "version": p.get("version"),
                 "source": p.get("resolved"), "license": p.get("license"),
                 "installed": base.is_dir(),
                 "notices": collect("npm", path + "|" + str(p.get("version")), base, p.get("license"))})

(out / "inventory.json").write_text(json.dumps(rows, indent=2), encoding="utf-8")
for graph in ("core", "desktop", "npm"):
    items = [p for p in rows if p["graph"] == graph]
    print(graph, "entries", len(items), "unknown license", sum(not p["license"] for p in items),
          "no collected notices", sum(not p["notices"] for p in items))
    print(json.dumps(dict(sorted(collections.Counter(p["license"] or "UNRESOLVED" for p in items).items()))))
print("Inventory is not a legal clearance; review all unresolved entries and actual bundled payload.")
