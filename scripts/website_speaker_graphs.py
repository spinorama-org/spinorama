"""Run the website's full speaker graph batch once per unchanged input/output set."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys


def files(root):
    if root.is_dir():
        for entry in sorted(root.iterdir()):
            if entry.name != ".git":
                yield from files(entry)
    elif root.is_file():
        yield root


def signature(path):
    stat = path.stat()
    return [stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns]


def renders_images(command):
    return "--render-png" in command or "--render-webp" in command


def input_key(command):
    digest = hashlib.sha256()
    paths = [Path(__file__), Path(command[0])]
    if renders_images(command):
        paths.append(Path(os.environ["SPINORAMA_RENDER_IMAGES"]))
    for root in ("datas/measurements", "datas/eq"):
        paths.extend(files(Path(root)))
    font = os.environ.get("SPINORAMA_FONT")
    if font and Path(font).is_file():
        paths.append(Path(font))
    for path in paths:
        digest.update(json.dumps([str(path), signature(path)]).encode())
    digest.update(json.dumps([command, font]).encode())
    return digest.hexdigest()


def outputs(command):
    roots = [("dist-private/speakers", ".json")]
    if "--render-png" in command:
        roots.append(("dist-gpui/speakers", ".png"))
    if "--render-webp" in command:
        roots.append(("dist/speakers", ".webp"))
    for root, suffix in roots:
        for path in Path(root).rglob("*" + suffix):
            if path.is_file():
                yield str(path), signature(path)


def main(command):
    cache = Path(".cache/website-speaker-graphs.json")
    if "--limit" in command or "--force" in command:
        cache.unlink(missing_ok=True)
        return subprocess.call(command)
    key = input_key(command)
    try:
        saved = json.loads(cache.read_bytes())
        if saved["key"] == key and saved["outputs"] and all(
            signature(Path(name)) == stamp for name, stamp in saved["outputs"].items()
        ):
            print("SKIP speaker graphs: inputs and recorded outputs unchanged")
            return 0
    except (OSError, ValueError, KeyError, TypeError):
        pass
    cache.unlink(missing_ok=True)
    complete = False
    with subprocess.Popen(command, stdout=subprocess.PIPE, text=True) as proc:
        for line in proc.stdout:
            print(line, end="", flush=True)
            if line.startswith("batch: ") and line.rstrip().endswith("generated, 0 failed"):
                complete = True
        status = proc.wait()
    if status == 0 and complete and key == input_key(command):
        tmp = cache.with_suffix(".tmp")
        tmp.write_text(json.dumps({"key": key, "outputs": dict(outputs(command))}))
        tmp.replace(cache)
    return status


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
