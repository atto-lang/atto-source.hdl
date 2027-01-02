"""Build a freestanding HDL source bundle from a verified common-source checkout.

The repository's historical stdlib tree includes hosted reference fixtures.
Never use it as the HDL distribution root. This command stages source only.
"""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

REVISION = "126e079ff634f2f312c1483abc54b64e29d5da60"
TREE = "8a6d8c7a1ec1ef27f8a647668a2a1e937ef8ff9f"


def stage(common, dest):
    def git(*args):
        return subprocess.check_output(["git", "-C", common, *args])

    if git("rev-parse", "HEAD").decode().strip() != REVISION or git(
            "rev-parse", "HEAD^{tree}").decode().strip() != TREE:
        raise ValueError("wrong shared library revision")
    if git("status", "--porcelain", "--untracked-files=all"):
        raise ValueError("dirty common-source checkout")
    if dest.exists() or dest.is_symlink():
        raise FileExistsError(dest)
    tool = ["cargo", "run", "--quiet", "--locked", "--manifest-path",
            common / "tools/atto-stdlib/Cargo.toml", "--"]
    flags = ["--backend", "hdl", "--upstream", common]
    profile = json.loads(subprocess.check_output(
        [*tool, "profile", *flags, "--revision", REVISION]))
    pin = dict(commit=REVISION, tree=TREE)
    if (profile["backend"] != "hdl" or profile["upstream"] != pin
            or profile["schema"] != "atto.stdlib.profile-selection.v1"):
        raise ValueError("profile identity mismatch")
    # Only stage adopted modules. Selection alone does not establish that the
    # compiler has adopted a source. Hosted references are never copied.
    inventory = Path(__file__).resolve().parents[1] / "vendor/atto-stdlib/lock.json"
    adopted = {unit["source"] for unit in json.loads(inventory.read_text())["units"]}
    sources = [name for name in profile["sources"] if name in adopted]
    required = {"stdlib/core/" + name + ".atto" for name in
                ("identity", "byte_bounds", "u32_endian", "size_math")}
    if not required.issubset(sources) or sorted(set(sources)) != sources:
        raise ValueError("invalid HDL module inventory")
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        root = Path(tmp) / "bundle"
        vendor = root / "vendor/atto-stdlib"
        units = []
        for source in sources:
            path = Path(source)
            if (path.parts[:2] != ("stdlib", "core") or path.suffix != ".atto"
                    or ".." in path.parts or str(path) != source):
                raise ValueError(source)
            data = git("show", REVISION + ":" + source)
            digest = hashlib.sha256(data).hexdigest()
            for base in (root, vendor / "upstream"):
                (base / path).parent.mkdir(parents=True, exist_ok=True)
                (base / path).write_bytes(data)
            units.append(dict(source=source, output=source, source_sha256=digest,
                              output_sha256=digest))
        lock = dict(version=1, upstream=pin, units=units)
        (vendor / "lock.json").write_text(json.dumps(lock, indent=2) + "\n")
        subprocess.run([*tool, "--compiler", root, "check-profile", *flags], check=True)
        root.rename(dest)


if __name__ == "__main__":
    stage(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).absolute())
