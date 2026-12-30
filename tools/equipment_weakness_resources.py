"""核对 Citris-60 两份弱点 ANI，仅重打包其实际引用的 IMG。"""
import json

from equipment_effect_resources import Archive, parse, sha
from pack_damage_number import DEST, EXE, SOURCE, SOURCE_HASH, maintain
from version_manifest import load_sources

OUTPUT = "ImagePacks2/equipment_weakness.npk"


def prepare(source, destination=DEST):
    """同版资源只读验证，已有的 NPK 和清单必须与来源一致。"""
    pvf, original = (Archive.open(folder / "Script.pvf") for folder in (destination, source))
    images = set()
    for name in ("weakness", "weakness_dodge"):
        path = f"common/hiteffect/animation/{name}.ani"
        data = pvf.read(path)
        assert data == original.read(path), path
        images.update("sprite/" + item["text"].lower() for item in parse(data)["image_paths"])
    raw = maintain("inspect", source / SOURCE)
    assert raw["sha256"] == SOURCE_HASH and len(images) == 2
    expected = {e["path"]: e["sha256"] for e in raw["entries"] if e["path"] in images}
    assert images == expected.keys()
    out = destination / OUTPUT
    if not out.exists():
        includes = [arg for image in sorted(images) for arg in ("--include", image)]
        maintain("repack", source / SOURCE, out, *includes, "--expect-sha256", SOURCE_HASH)
    pack = maintain("inspect", out)
    assert len(pack["entries"]) == len(images)
    assert {e["path"]: e["sha256"] for e in pack["entries"]} == expected
    data = dict(schema_version=1, exe_sha256=sha(EXE.read_bytes()),
                packages=[dict(source=SOURCE, output=OUTPUT, source_sha256=SOURCE_HASH,
                               sha256=pack["sha256"], entries=pack["entries"])], files=[])
    manifest = destination / "weakness-resources.json"
    if manifest.exists():
        assert json.loads(manifest.read_text("utf8")) == data
    else:
        manifest.write_text(json.dumps(data, indent=2) + "\n", encoding="utf8")
    return data, len(images)


if __name__ == "__main__":
    report, count = prepare(load_sources()["client"])
    print(OUTPUT, report["packages"][0]["sha256"], count)
