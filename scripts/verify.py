"""Verify a published snapshot without installing or fetching any assets."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import sys
from zipfile import ZipFile, BadZipFile

ROOT = Path(__file__).resolve().parents[1]


def digest(path):
    h = sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def verify(repo):
    errors = []
    count = 0
    for line in (repo / "SHA256SUMS.txt").read_text(encoding="utf-8").splitlines():
        expected, name = line.split("  ", 1)
        path = (repo / name).resolve()
        if not path.is_relative_to(repo) or not path.is_file() or digest(path) != expected:
            errors.append(name)
        count += 1
    print(f"Snapshot: {count} records, {len(errors)} mismatches")
    return errors


def check_packages(manifest, root):
    failed = []
    checked = 0
    for item in manifest["files"]:
        if item["distribution"] != "companion":
            continue
        name = item["path"]
        # Companion separates character conversions by group and stores
        # optional library files by hash. Also accept a flat authorized pack.
        candidates = [root / name]
        candidates.extend(root.glob("character-5.9/*/" + name))
        candidates.extend(root.glob("Library/**/" + item["sha256"]))
        versions = [item]
        if "acceptedLegacy" in item:
            versions.append(item["acceptedLegacy"])
        expected = {(record["bytes"], record["sha256"]) for record in versions}
        if any(p.is_file() and (p.stat().st_size, digest(p)) in expected for p in candidates):
            checked += 1
        elif item["group"] == "character":
            failed.append("missing or modified: " + name)
        else:
            print("Optional content missing or different:", name)
    print(f"Verified locally: {checked} Companion files")
    return failed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--packages", type=Path, help="local Companion Packages or flat pack directory")
    args = parser.parse_args()
    errors = verify(ROOT)
    resources = ROOT / "resources"
    manifest = json.loads((resources / "manifest.json").read_bytes())
    for item in manifest["files"]:
        if item["distribution"] == "included":
            path = resources / item["path"]
            if not path.is_file() or path.stat().st_size != item["bytes"] or digest(path) != item["sha256"]:
                errors.append(item["path"])
    if args.packages:
        errors.extend(check_packages(manifest, args.packages))
    try:
        with ZipFile(ROOT / "output" / "Lilia-Contact.humanoit") as project:
            if project.testzip() is not None:
                errors.append("project CRC")
            look = json.loads(project.read("project.json"))["look"]
            layers = json.loads(project.read("wardrobe.json"))["items"]
            refs = [p for p in project.namelist() if p.startswith("assets/")]
            if look.get("renderStyle") != "anime" or not look.get("animeFace"):
                errors.append("anime settings")
            if len(layers) != 24 or len(refs) != 5:
                errors.append("unexpected number of layers or reference images")
            for p in refs:
                if sha256(project.read(p)).hexdigest() != p.split("/")[-1]:
                    errors.append(p)
            print(f"Lilia: {len(layers)} layers, {len(refs)} embedded references")
    except (OSError, BadZipFile, KeyError, ValueError) as exc:
        errors.append(str(exc))
    for name in errors:
        print("FAIL", name, file=sys.stderr)
    if errors:
        return 1
    print("PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())

