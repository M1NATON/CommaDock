"""Build a CI-only notice bundle from the exact locked dependency graph.

This is for tag CI build/smoke checks, not a substitute for the reviewed
``docs/binary-release`` inventory. Never use it to publish a public installer.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import subprocess
import tomllib
from collections import defaultdict, deque
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LICENSE_RE = re.compile(
    r"^(LICENSE|LICENCE|COPYING|COPYRIGHT|NOTICE|PATENTS|UNLICENSE|AUTHORS)([._-]|$)|(licen[cs]e|notice)\.(txt|md|rst)$",
    re.I,
)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    out = args.output.resolve()
    if out.exists():
        raise SystemExit(f"Refusing to overwrite existing notice directory: {out}")

    lock_bytes = (ROOT / "app/Cargo.lock").read_bytes()
    lock = tomllib.loads(lock_bytes.decode("utf-8"))
    locked = {(p["name"], p["version"]): p.get("checksum") for p in lock["package"]}
    metadata = subprocess.run(
        [
            "cargo", "metadata", "--manifest-path", str(ROOT / "app/Cargo.toml"),
            "--locked", "--filter-platform", "x86_64-pc-windows-msvc", "--format-version", "1",
        ],
        check=True, capture_output=True, text=True,
    )
    data = json.loads(metadata.stdout)
    packages = {p["id"]: p for p in data["packages"]}
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    scopes: dict[str, set[str]] = defaultdict(set)
    queue = deque([(data["resolve"]["root"], "runtime")])
    while queue:
        ident, scope = queue.popleft()
        if scope in scopes[ident]:
            continue
        scopes[ident].add(scope)
        for dep in nodes[ident]["deps"]:
            for kind in dep["dep_kinds"]:
                queue.append((dep["pkg"], scope if kind["kind"] is None else kind["kind"]))

    out.mkdir(parents=True)
    records = []
    gaps = []
    for ident, package in sorted(packages.items(), key=lambda item: (item[1]["name"], item[1]["version"])):
        if ident not in scopes:
            continue
        name, version = package["name"], package["version"]
        manifest = Path(package["manifest_path"]).parent
        record = {
            "name": name, "version": version, "license": package.get("license"),
            "source": f"https://crates.io/crates/{name}/{version}" if package.get("source") else "CommaDock source repository",
            "repository": package.get("repository"),
            "registry_checksum_sha256": locked.get((name, version)),
            "roles": sorted(scopes[ident]), "features": sorted(nodes[ident]["features"]),
            "license_files": [],
        }
        if not package.get("source"):
            record["license_files"] = ["LICENSE"]
            records.append(record)
            continue
        target = out / "LICENSES" / f"{name}-{version}"
        for path in manifest.rglob("*"):
            if path.is_file() and LICENSE_RE.search(path.name):
                relative = path.relative_to(manifest)
                destination = target / relative
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(path, destination)
                record["license_files"].append(str(relative).replace("\\", "/"))
        if package.get("license_file"):
            path = manifest / package["license_file"]
            if path.is_file():
                relative = path.relative_to(manifest)
                destination = target / relative
                destination.parent.mkdir(parents=True, exist_ok=True)
                if not destination.exists():
                    shutil.copyfile(path, destination)
                record["license_files"].append(str(relative).replace("\\", "/"))
        if not record["license_files"]:
            record["notice_review_required"] = True
            gaps.append(f"{name} {version}")
            target.mkdir(parents=True, exist_ok=True)
            for candidate in [manifest / "Cargo.toml", manifest / "README.md", manifest / "README", manifest / ".cargo_vcs_info.json"]:
                if candidate.is_file():
                    shutil.copyfile(candidate, target / candidate.name)
                    record["license_files"].append(candidate.name)
        records.append(record)

    mpl = out / "MPL-SOURCE"
    mpl.mkdir()
    for record in records:
        if record["license"] != "MPL-2.0":
            continue
        package = next(p for p in packages.values() if p["name"] == record["name"] and p["version"] == record["version"])
        source = Path(package["manifest_path"]).parent
        cache = source.parents[2] / "cache" / source.parent.name / f"{record['name']}-{record['version']}.crate"
        if not cache.is_file() or sha256(cache) != record["registry_checksum_sha256"]:
            raise RuntimeError(f"MPL source archive mismatch: {record['name']} {record['version']}")
        shutil.copyfile(cache, mpl / cache.name)

    shutil.copyfile(ROOT / "LICENSE", out / "LICENSE")
    shutil.copyfile(ROOT / "docs/licenses/Lucide.txt", out / "LUCIDE.txt")
    runtime = out / "ONNX-RUNTIME-1.22.0"
    runtime.mkdir()
    for name in ("LICENSE", "ThirdPartyNotices.txt"):
        source = ROOT / "runtime" / name
        if not source.is_file():
            raise RuntimeError(f"Missing verified runtime notice: {source}")
        shutil.copyfile(source, runtime / name)
    models = out / "MODELS"
    models.mkdir()
    for source, name in [
        (ROOT / "models/enpunct/LICENSE", "English-punctuation-APACHE.txt"),
        (ROOT / "models/translation/provenance.json", "Mozilla-model-provenance.json"),
        (ROOT / "scripts/assets.lock.json", "assets.lock.json"),
    ]:
        if source.is_file():
            shutil.copyfile(source, models / name)
    if (models / "English-punctuation-APACHE.txt").is_file():
        shutil.copyfile(models / "English-punctuation-APACHE.txt", models / "Apache-2.0-standard.txt")
    mpl_text = out / "LICENSES/fxtranslate-0.5.0/LICENSE"
    if mpl_text.is_file():
        shutil.copyfile(mpl_text, models / "Mozilla-MPL-2.0.txt")

    (out / "dependencies.json").write_text(json.dumps({
        "schema": 1, "target": "x86_64-pc-windows-msvc",
        "scope": "CI verification bundle generated from cargo metadata --locked --filter-platform x86_64-pc-windows-msvc",
        "cargo_lock_sha256": hashlib.sha256(lock_bytes).hexdigest(),
        "dependencies": records,
    }, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    lines = ["# Resolved dependency attribution (CI bundle)", ""]
    for record in records:
        status = "missing standalone notice; see metadata/source" if record.get("notice_review_required") else "included"
        lines.append(f"- {record['name']} {record['version']} ({record['license']}; {', '.join(record['roles'])}): {status}")
    (out / "DEPENDENCIES.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    notice = [
        "# CommaDock CI verification notices", "",
        "Generated from the locked Windows x64 dependency graph for CI installer build/smoke verification.",
        "This bundle is not the reviewed public distribution inventory; complete docs/BINARY-NOTICES.md before publishing.", "",
        f"Packages without standalone license text: {len(gaps)}",
    ]
    notice.extend(f"- {gap}" for gap in gaps)
    (out / "NOTICE.md").write_text("\n".join(notice) + "\n", encoding="utf-8")
    print(f"CI notice bundle: {out} ({len(records)} packages, {len(gaps)} gaps)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
