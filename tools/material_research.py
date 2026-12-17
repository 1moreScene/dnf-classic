"""从本机两份 PVF、原程序和参考服生成材料、副职业材料、任务物品清单。"""
import csv
import io
import json
import re
import struct
from collections import Counter

from consumable_research import declarations
from item_script_research import (Archive, ROOT, REGISTRIES, decode, digest, load_pe,
                                  load_sources, registry)
from npk_img_probe import EXE_HASH, filename_key, read_index
from reference_npk import parse_img, decode_pixels

DOC = ROOT / "docs/pvf-script"
KINDS = ("[material]", "[material expert job]", "[quest]")
RANGES = {
    "type": (0x8D8427, 0x8D85E8), "need_material": (0x8D8B9E, 0x8D8BCA),
    "data": (0x8D8C91, 0x8D8D50), "stack_limit": (0x8D8D88, 0x8D8DB1),
    "expiration_date": (0x8D8E9D, 0x8D8ECF), "summon_apc": (0x8D99BE, 0x8D9A1B),
    "use": (0x47D840, 0x47DA79), "dispatch": (0x48A506, 0x48A711),
    "effect": (0x47F700, 0x47FC02), "icon": (0x483C40, 0x483CA9),
    "count": (0x483660, 0x48374D), "pickup_slots": (0x486720, 0x4867A0),
}
REFERENCES = [
    "Pvf/PvfScriptHelpers.cs", "Rules/Dungeon/DropAndLootRules.cs",
    "Data/Inventory/CharacterStore.Inventory.cs", "Data/Dungeon/CharacterStore.PartyAndPvp.cs",
    "Rules/Items/EquipmentAndConsumableRules.cs", "Handlers/Items/InventoryHandlers.cs",
]


def check_images(client, local, frames):
    """独立复核原包与已挂载的 IMG 正文，逐帧解压这三类物品直接引用的图像。"""
    key = filename_key(ROOT / "raw-exe/DNF.exe")

    def read_images(paths):
        """按目录里的完整虚拟名选取正文，不导出单独的素材文件。"""
        images = {}
        for path in sorted(paths):
            with path.open("rb") as stream:
                for e in read_index(stream, path.stat().st_size, key):
                    name = e["path"].replace(chr(92), "/").lower()
                    if name not in frames:
                        continue
                    stream.seek(e["offset"])
                    body = stream.read(e["bytes"])
                    assert images.setdefault(name, body) == body, name
        assert images.keys() == frames.keys(), frames.keys() - images.keys()
        return images

    original = read_images((client / "ImagePacks2").glob("sprite_item*.NPK"))
    paths = set()
    for manifest in ["game-ui-resources", "equipment-runtime", "item-info-resources", "item-icon-resources", "dungeon-monsters-resources",
                     "dungeon-breakable-resources", "avatar-equipment-runtime"]:
        for pack in json.loads((local / (manifest + ".json")).read_bytes())["packages"]:
            entries = pack["entries"]
            names = entries if isinstance(entries, dict) else (row["path"] for row in entries)
            if any(name.lower() in frames for name in names):
                paths.add(local / pack["output"])
    assert original == read_images(paths)
    result = {}
    for name, data in sorted(original.items()):
        image = parse_img(data)
        for index in frames[name]:
            assert decode_pixels(data, image, index)[1] is not None, (name, index)
        result[name] = dict(sha256=digest(data), frames=sorted(frames[name]))
    return result


def collect():
    """按注册号而非名称或目录对照原件，独立解析使用分支，不给样例补造编号。"""
    sources = load_sources()
    original = Archive((sources["client"] / "Script.pvf").read_bytes())
    local = ROOT / "dnf-client"
    project = Archive((local / "Script.pvf").read_bytes())
    entries = registry(original, REGISTRIES["stk"])
    assert entries == registry(project, REGISTRIES["stk"])
    exe, base, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")
    assert digest(exe) == EXE_HASH
    targets = struct.unpack_from("<II", exe, offset(0x47D9BC))
    codes = exe[offset(0x47D9C4):offset(0x47DA79)]
    special = {i + 0xFC9 for i, v in enumerate(codes) if targets[v] == 0x47D93F}
    for ty in [1, 2, 8]:
        slot = exe[offset(0x47D9A4) + ty]
        assert struct.unpack_from("<I", exe, offset(0x47D988) + 4 * slot)[0] == 0x47D921
    text = (local / "Strings/stackable.txt").read_bytes()
    assert text == (sources["client"] / "Strings/stackable.txt").read_bytes()
    names = dict(re.findall(r"(?m)^(name_\d+)>([^\r\n]*)", text.decode("gbk")))
    audio = json.loads((local / "item-drag-audio.json").read_bytes())
    counts, tags, wav = Counter(), Counter(), Counter()
    rows, uses, frames = [], [], {}
    columns = ["[usable job]", "[stack limit]", "[expiration date]", "[need material]",
               "[icon]", "[icon mark]", "[field image]", "[move wav]", "[int data]", "[summon apc]"]
    for e in entries:
        i, path = e["id"], e["path"]
        raw = original.read(path)
        d = declarations(raw)
        kind, param = d["[stackable type]"]
        if kind not in KINDS:
            continue
        assert raw == project.read(path)
        name, = d["[name]"]
        if name.startswith("<13::"):
            name = names[name[5:-1]]
        if i in special:
            uses.append(i)
        counts[kind] += 1
        tags.update(key.lower() for key in d)
        wav.update(d["[move wav]"])
        for tag in ("[icon]", "[icon mark]", "[field image]"):
            if tag in d:
                image, frame = d[tag]
                frames.setdefault("sprite/" + image.lower(), set()).add(int(frame))
        rows.append([i, name, kind, param, *(" ".join(d.get(c, [])) for c in columns), path, digest(raw)])
    out = io.StringIO()
    writer = csv.writer(out, delimiter="\t", lineterminator="\n")
    writer.writerow(["编号", "名称", "类型", "类型参数", *columns, "路径", "SHA256"])
    writer.writerows(sorted(rows))
    server = sources["server"] / "src/Citris60.Server"
    evidence = dict(exe=digest(exe), base=hex(base), version=[original.version, project.version],
                    original=digest(original.data), project=digest(project.data), strings=digest(text),
                    types=counts, tags=tags, move_wav=wav,
                    missing_audio={k: v for k, v in wav.items() if k not in audio["tags"]},
                    use_result_2=sorted(uses), images=check_images(sources["client"], local, frames),
                    server={name: digest((server / name).read_bytes()) for name in REFERENCES},
                    ranges={name: [hex(a), hex(b), digest(exe[offset(a):offset(b)])]
                            for name, (a, b) in RANGES.items()})
    return out.getvalue(), evidence


if __name__ == "__main__":
    table, result = collect()
    (DOC / "items/materials.tsv").write_text(table, encoding="utf8", newline="\n")
    (DOC / "evidence/materials.json").write_text(
        json.dumps(result, indent=2, ensure_ascii=False) + "\n", encoding="utf8", newline="\n")
    print(result["types"], result["missing_audio"], len(result["use_result_2"]))
