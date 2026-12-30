"""Manage pinned Qwen snapshots. Never recursively delete user directories."""
import errno
import fcntl
import hashlib
import http.client
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request


class InstallerError(Exception):
    pass


def check(path, size, digest):
    if path.is_symlink() or not path.is_file() or path.stat().st_size != size:
        return False
    h = hashlib.sha256() if len(digest) == 64 else hashlib.sha1(f"blob {size}\0".encode())
    with path.open("rb") as f:
        while data := f.read(1024 * 1024):
            h.update(data)
    return h.hexdigest() == digest


def phase(label):
    print("phase " + label, flush=True)


def interpreter(parent):
    # uv can require an explicit download even when "uv venv --python"
    # knows which release to install. Keep the fallback private to SubBake.
    phase("PYTHON")
    if not shutil.which("uv"):
        raise InstallerError("Install uv and make it available on PATH.")
    find = ["uv", "python", "find", "--system", "--no-python-downloads", "3.12"]
    result = subprocess.run(find, capture_output=True, text=True)
    if result.returncode == 0:
        return result.stdout.strip()
    managed = dict(os.environ, UV_PYTHON_INSTALL_DIR=str(parent / "python"))
    result = subprocess.run(find, env=managed, capture_output=True, text=True)
    if not result.returncode:
        return result.stdout.strip()
    subprocess.run(["uv", "python", "install", "--no-bin", "3.12"], env=managed, check=True)
    return subprocess.check_output(find, env=managed, text=True).strip()


def runtime():
    if python.exists():
        return
    if os.environ.get("SUBBAKE_ASR_PYTHON"):
        raise InstallerError("External Python missing")
    env = python.parent.parent
    if env.exists():
        raise InstallerError("Incomplete runtime directory")
    env.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=env.parent) as tmp:
        exe = Path(tmp) / "bin/python"
        executable = interpreter(env.parent)
        phase("VENV")
        subprocess.run(["uv", "venv", "--python", executable, tmp], check=True)
        phase("PYTORCH")
        subprocess.run(["uv", "pip", "install", "--python", exe, "--index-url",
                        "https://download.pytorch.org/whl/cpu", "torch==2.10.0", "torchaudio==2.10.0"], check=True)
        phase("QWEN_PACKAGES")
        subprocess.run(["uv", "pip", "install", "--python", exe, "qwen-asr==0.0.6",
                        "transformers==4.57.6", "torch==2.10.0", "torchaudio==2.10.0"], check=True)
        phase("IMPORT_QWEN")
        subprocess.run([exe, "-I", "-c", "import qwen_asr"], check=True)
        os.rename(tmp, env)


def download(url, path, size, digest, done, total):
    # Private to this revision. Never append to a link or trust a partial
    # response until its Content-Range and the full manifest digest agree.
    part = path.with_suffix(path.suffix + ".part")
    fd = os.open(part, os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW | os.O_NONBLOCK, 0o600)
    with os.fdopen(fd, "r+b") as f:
        info = os.fstat(f.fileno())
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
            raise InstallerError("Unsafe partial download.")
        offset = info.st_size
        if offset >= size:
            if check(part, size, digest):
                os.replace(part, path)
                return
            f.truncate(0)
            offset = 0
        headers = {"Range": f"bytes={offset}-"} if offset else {}
        request = urllib.request.Request(url, headers=headers)
        with urllib.request.urlopen(request, timeout=90) as response:
            if response.status == 206:
                if response.headers.get("Content-Range") != f"bytes {offset}-{size - 1}/{size}":
                    raise InstallerError("Unexpected byte range from the model server.")
                f.seek(offset)
            elif response.status == 200:
                f.truncate(0)
            else:
                raise InstallerError("Unexpected response from the model server.")
            print(done + f.tell(), total, flush=True)
            while data := response.read(1024 * 1024):
                if f.tell() + len(data) > size:
                    raise InstallerError("Model download exceeded the expected size.")
                f.write(data)
                print(done + f.tell(), total, flush=True)
        if f.tell() < size:
            raise InstallerError("Incomplete transfer. Retry installation to resume.")
    if not check(part, size, digest):
        part.unlink()
        raise InstallerError("Checksum mismatch. Retry installation.")
    os.replace(part, path)


def install_snapshot(spec, stage, dest):
    files = spec["files"]
    total = sum(v[0] for v in files.values())
    done = 0
    for file, (size, digest) in files.items():
        path = stage / file
        if not check(path, size, digest):
            url = f"https://huggingface.co/Qwen/{spec['folder']}/resolve/{spec['revision']}/{file}"
            download(url, path, size, digest, done, total)
        done += size
    marker = stage / ".subbake-model"
    if marker.is_symlink():
        raise InstallerError("Unsafe staging marker.")
    if not marker.exists():
        with marker.open("x") as f:
            f.write(spec["revision"])
    elif marker.read_text() != spec["revision"]:
        raise InstallerError("Unexpected staging revision.")
    os.rename(stage, dest)


def manage(spec):
    dest = base / spec["folder"]
    marker = dest / ".subbake-model"
    if dest.is_symlink() or marker.is_symlink():
        raise InstallerError("Unsafe path")
    files = spec["files"]
    if action == "install":
        if dest.exists():
            raise InstallerError("Destination already exists")
        runtime()
        phase("DOWNLOAD")
        base.mkdir(parents=True, exist_ok=True)
        stage = base / ("." + spec["folder"] + "-" + spec["revision"])
        stage.mkdir(exist_ok=True)
        if stage.is_symlink():
            raise InstallerError("Unsafe staging path")
        fd = os.open(stage, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        try:
            try:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                raise InstallerError("This model is already being downloaded.") from None
            install_snapshot(spec, stage, dest)
        finally:
            os.close(fd)
    elif action in ("verify", "uninstall"):
        if not all(check(dest / f, *info) for f, info in files.items()):
            raise InstallerError("Missing or corrupt snapshot")
        if action == "uninstall":
            if marker.read_text() != spec["revision"]:
                raise InstallerError("Unmanaged directory")
            for f in files:
                (dest / f).unlink()
            marker.unlink()
            if not any(dest.iterdir()):
                dest.rmdir()


if __name__ == "__main__":
    action, name, base, python, manifest = sys.argv[1:]
    base = Path(base)
    python = Path(python)
    models = json.loads(manifest)
    try:
        manage(models[name])
    except InstallerError as error:
        # Only installer-owned messages are safe for display.
        sys.exit(f"SubBake: {error}")
    except subprocess.CalledProcessError:
        sys.exit(1)
    except urllib.error.HTTPError as error:
        sys.exit(f"SubBake: Hugging Face returned HTTP {error.code}.")
    except (urllib.error.URLError, TimeoutError, ConnectionError, http.client.HTTPException):
        sys.exit("SubBake: Hugging Face transfer interrupted. Check network settings and retry to resume.")
    except OSError as error:
        if error.errno == errno.ENOSPC:
            sys.exit("SubBake: Insufficient disk space.")
        if error.errno in (errno.EACCES, errno.EROFS):
            sys.exit("SubBake: Cannot access the model or runtime directory. Check permissions.")
        sys.exit(f"SubBake: Model storage or transfer failed (errno {error.errno}).")
