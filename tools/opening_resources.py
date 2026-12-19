"""按 9EE710 的职业顺序和教学 MAP 依赖重打包。"""
import json
from dungeon_resources import ROOT, EXE_HASH, audio, dependencies, load_sources, npk, read_index, write_exact

JOBS = ("Swordman", "Fighter", "Gunner", "Mage", "Priest", "FemaleGunner")


def main():
    """只增加现有清单未收录的地图图像和漫画，源目录只读。"""
    client = load_sources()["client"]
    root = ROOT / "dnf-client"
    images, scripts, _ = dependencies(root / "Script.pvf", catalog={"maps": [61000], "gates": []})
    for group in ("town", "town-area", "town-object", "town-player", "game-ui", "ui", "dungeon", "dungeon-maps"):
        images.difference_update(json.loads((root / (group + "-resources.json")).read_bytes())["image_candidates"])
    folder = "sprite/interface/tutorial02/"
    images.update(folder + "comiccut" + job.lower() + ".img" for job in JOBS)
    images.add(folder + "openningcontroller.img")
    source = "ImagePacks2/sprite_interface_tutorial02.NPK"
    raw = npk.read_bytes(client / source)
    if npk.digest(raw) != "9d127a4e030d4026dba4719a1af0879b63194f9853c88146fe27b59616777f7c":
        raise ValueError("unexpected Tutorial02 archive")
    key = npk.filename_key(ROOT / "raw-exe/DNF.exe")
    with (client / source).open("rb") as stream:
        rows = read_index(stream, len(raw), key)
    end = max(r["offset"] + r["bytes"] for r in rows)
    # 固定来源的最后一条 IMG 后有重复站点标记。只读目录覆盖区，严格读取器再验证连续性。
    if raw[end:] != (b"bbs.exrpg.com\0" * 68)[:939]:
        raise ValueError("unexpected Tutorial02 trailer")

    def package(name, path, include, **extra):
        """依据目录中实际保留的条目生成对应清单，两个包可各自挂载。"""
        packed, plan = npk.rebuild(raw[:end], key, include=include)
        entries = [item["after"] for item in plan["retained"]]
        report = dict(schema_version=1, exe_sha256=EXE_HASH, files=[], **extra,
                      image_candidates={e["path"]: [dict(source=source, sha256=e["sha256"])] for e in entries},
                      packages=[dict(source=source, source_sha256=npk.digest(raw), output=path,
                                     sha256=npk.digest(packed), entries=entries)])
        write_exact(root / path, packed)
        write_exact(root / name, (json.dumps(report, indent=2, sort_keys=True) + "\n").encode())

    package("dungeon-opening-resources.json", "ImagePacks2/dungeon_opening.npk", images, scripts=scripts)
    package("tutorial-keys-resources.json", "ImagePacks2/tutorial_keys.npk", [folder + "tutorialimage.img"])
    audio(client, root, False, tutorial=True)
    print(sorted(images))


if __name__ == "__main__":
    main()
