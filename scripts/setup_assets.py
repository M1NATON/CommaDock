"""Install/verify exact offline assets. No credentials; no network during --check."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import tempfile
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[1]
LOCK = Path(__file__).resolve().with_name("assets.lock.json")
CHUNK = 1024 * 1024


def target_path(root, record):
    path = (root / record["path"]).resolve()
    if not path.is_relative_to(root):
        raise ValueError(f"Destination escapes project: {record['path']}")
    return path


def verify(path, record):
    if not path.is_file() or path.stat().st_size != record["size"]:
        return False
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        while chunk := stream.read(CHUNK):
            digest.update(chunk)
    return digest.hexdigest() == record["sha256"]


def verify_data(data, record):
    if len(data) != record["size"] or hashlib.sha256(data).hexdigest() != record["sha256"]:
        raise ValueError("Unexpected asset size or SHA-256")


def download(url, output, record):
    if not url.startswith("https://"):
        raise ValueError("Expected HTTPS source")
    digest = hashlib.sha256()
    count = 0
    request = urllib.request.Request(url, headers={"User-Agent": "CommaDock-setup/1"})
    with urllib.request.urlopen(request, timeout=60) as response, output.open("wb") as stream:
        if not response.url.startswith("https://"):
            raise ValueError("Insecure download redirect")
        while chunk := response.read(CHUNK):
            count += len(chunk)
            if count > record["size"]:
                raise ValueError("Download exceeded pinned byte size")
            stream.write(chunk)
            digest.update(chunk)
    if count != record["size"] or digest.hexdigest() != record["sha256"]:
        raise ValueError("Download did not match pinned bytes")


def install_file(root, record, temp):
    dest = target_path(root, record)
    if verify(dest, record):
        print(f"OK {record['path']}")
        return
    if dest.exists():
        raise ValueError(f"Refusing to overwrite mismatching file: {record['path']}")
    compressed = record.get("compression")
    blob = temp / "download"
    out = temp / "verified"
    if compressed:
        if compressed.get("format") != "zstd":
            raise ValueError("Unexpected compression format")
        try:
            import zstandard
        except ImportError as exc:
            raise RuntimeError("Install zstandard 0.25.0 in a local virtual environment") from exc
        download(record["url"], blob, compressed)
        raw = zstandard.ZstdDecompressor().decompress(
            blob.read_bytes(), max_output_size=record["size"]
        )
        verify_data(raw, record)
        out.write_bytes(raw)
    else:
        download(record["url"], out, record)
    dest.parent.mkdir(parents=True, exist_ok=True)
    if dest.exists() or not verify(out, record):
        raise ValueError(f"Destination changed or verification failed: {record['path']}")
    os.replace(out, dest)
    print(f"Installed {record['path']}")


def runtime_archive(root, spec, archive, *, check_only):
    if not verify(archive, spec):
        raise ValueError("ONNX Runtime archive size or hash mismatch")
    with zipfile.ZipFile(archive) as bundle:
        for record in spec["files"]:
            info = bundle.getinfo(record["member"])
            if info.file_size != record["size"]:
                raise ValueError(f"Unexpected ZIP entry size: {record['member']}")
            data = bundle.read(info)
            verify_data(data, record)
            if check_only:
                print(f"Archive OK {record['path']}")
                continue
            dest = target_path(root, record)
            if verify(dest, record):
                print(f"OK {record['path']}")
                continue
            if dest.exists():
                raise ValueError(f"Refusing to overwrite mismatching file: {record['path']}")
            dest.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.NamedTemporaryFile(dir=dest.parent, delete=False) as stream:
                temp = Path(stream.name)
                stream.write(data)
            try:
                if dest.exists() or not verify(temp, record):
                    raise ValueError(f"Destination changed or verification failed: {record['path']}")
                os.replace(temp, dest)
            finally:
                temp.unlink(missing_ok=True)
            print(f"Installed {record['path']}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT, help="Local project root")
    parser.add_argument("--check", action="store_true", help="Verify without network or writes")
    parser.add_argument("--runtime-archive", type=Path, help="Use/verify a local official ORT ZIP")
    args = parser.parse_args()
    root = args.root.resolve()
    manifest = json.loads(LOCK.read_text(encoding="utf-8"))
    if manifest["schema"] != 1:
        raise ValueError("Unsupported manifest schema")
    models, runtime = manifest["models"], manifest["runtime"]
    if args.check:
        bad = []
        for record in models + runtime["files"]:
            valid = verify(target_path(root, record), record)
            print(f"{'OK' if valid else 'MISSING OR MISMATCH'} {record['path']}")
            if not valid:
                bad.append(record["path"])
        if args.runtime_archive:
            runtime_archive(root, runtime, args.runtime_archive, check_only=True)
        return int(bool(bad))
    root.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".assets-", dir=root) as work:
        temp = Path(work)
        for record in models:
            install_file(root, record, temp)
        if args.runtime_archive:
            runtime_archive(root, runtime, args.runtime_archive, check_only=False)
        elif not all(verify(target_path(root, record), record) for record in runtime["files"]):
            archive = temp / "runtime.zip"
            download(runtime["url"], archive, runtime)
            runtime_archive(root, runtime, archive, check_only=False)
        else:
            print("OK ONNX Runtime and notices")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, RuntimeError) as exc:
        raise SystemExit(f"Asset setup failed: {exc}") from exc
