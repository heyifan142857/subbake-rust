"""Manage pinned Qwen snapshots. Never recursively delete user directories."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import urllib.request

action, name, base, python, manifest = sys.argv[1:]
base = Path(base)
python = Path(python)
models = json.loads(manifest)


def check(path, size, digest):
    if path.is_symlink() or not path.is_file() or path.stat().st_size != size:
        return False
    h = hashlib.sha256() if len(digest) == 64 else hashlib.sha1(f"blob {size}\0".encode())
    with path.open("rb") as f:
        while data := f.read(1024 * 1024):
            h.update(data)
    return h.hexdigest() == digest


def runtime():
    if python.exists():
        return
    if os.environ.get("SUBBAKE_ASR_PYTHON"):
        raise RuntimeError("External Python missing")
    env = python.parent.parent
    if env.exists():
        raise RuntimeError("Incomplete runtime directory")
    env.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=env.parent) as tmp:
        exe = Path(tmp) / "bin/python"
        subprocess.run(["uv", "venv", "--python", "3.12", tmp], check=True)
        subprocess.run(["uv", "pip", "install", "--python", exe, "--index-url",
                        "https://download.pytorch.org/whl/cpu", "torch==2.10.0", "torchaudio==2.10.0"], check=True)
        subprocess.run(["uv", "pip", "install", "--python", exe, "qwen-asr==0.0.6",
                        "transformers==4.57.6", "torch==2.10.0", "torchaudio==2.10.0"], check=True)
        subprocess.run([exe, "-I", "-c", "import qwen_asr"], check=True)
        os.rename(tmp, env)


def manage(spec):
    dest = base / spec["folder"]
    marker = dest / ".subbake-model"
    if dest.is_symlink() or marker.is_symlink():
        raise RuntimeError("Unsafe path")
    files = spec["files"]
    if action == "install":
        runtime()
        base.mkdir(parents=True, exist_ok=True)
        if dest.exists():
            raise RuntimeError("Destination already exists")
        stage = base / ("." + spec["folder"] + "-" + spec["revision"])
        stage.mkdir(exist_ok=True)
        if stage.is_symlink():
            raise RuntimeError("Unsafe staging path")
        total = sum(v[0] for v in files.values())
        done = 0
        for file, (size, digest) in files.items():
            path = stage / file
            if not check(path, size, digest):
                url = f"https://huggingface.co/Qwen/{spec['folder']}/resolve/{spec['revision']}/{file}"
                with urllib.request.urlopen(url, timeout=90) as response, tempfile.NamedTemporaryFile(dir=stage, delete=False) as f:
                    try:
                        while data := response.read(1024 * 1024):
                            f.write(data)
                            print(done + f.tell(), total, flush=True)
                        f.close()
                        if not check(Path(f.name), size, digest):
                            raise RuntimeError("Checksum mismatch")
                        os.replace(f.name, path)
                    finally:
                        Path(f.name).unlink(missing_ok=True)
            done += size
        with (stage / marker.name).open("x") as f:
            f.write(spec["revision"])
        os.rename(stage, dest)
    elif action in ("verify", "uninstall"):
        if not all(check(dest / f, *info) for f, info in files.items()):
            raise RuntimeError("Missing or corrupt snapshot")
        if action == "uninstall":
            if marker.read_text() != spec["revision"]:
                raise RuntimeError("Unmanaged directory")
            for f in files:
                (dest / f).unlink()
            marker.unlink()
            if not any(dest.iterdir()):
                dest.rmdir()


manage(models[name])
