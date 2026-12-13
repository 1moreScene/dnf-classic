"""从 Citris-60 的登记表逐项追踪城镇、场景对象和选图所用的 IMG。"""
import json
import posixpath
import re
import sys

from character_resources import build
from ui_resources import ROOT, sha
from version_manifest import load_sources

sys.path.insert(0, str(ROOT / "tests"))
from reference_ani import parse
from reference_pvf import Archive


def dependencies(pvf):
    """以来源 PVF 的相对路径解析资源，不生成地图脚本副本。"""
    archive = Archive.open(pvf)
    images = set()
    visited = set()
    scripts = {}

    def read(path):
        """收集所有声明与动画的摘要，便于核对实际输入。"""
        path = path.lower()
        data = archive.read(path)
        scripts[path] = sha(data)
        return data

    def text(path):
        """只查找脚本中的 ASCII 标签、编号和资源路径。"""
        raw = read(path)
        try:
            return raw.decode("utf-8-sig" if raw.startswith(b"\xef\xbb\xbf") else "cp949")
        except UnicodeDecodeError:
            # 同 script::decode_content，stackable.lst 的注释是无 BOM 的 UTF-8。
            return raw.decode("utf8")

    def listing(folder):
        """保留编号与完整脚本路径的对应关系。"""
        return {int(n): folder + "/" + path for n, path in
                re.findall(r"(\d+)\s+`([^`]+)`", text(f"{folder}/{folder}.lst"))}

    def image(name):
        """图像路径使用同一 Sprite 根与 ASCII 大小写折叠。"""
        if name:
            key = name.lower().replace("\\", "/")
            images.add(key if key.startswith("sprite/") else "sprite/" + key)

    def visit(path):
        """按 MAP、TIL、ACT、PTL 和 ANI 真实引用追踪初始可见资源。"""
        path = posixpath.normpath(path.replace("\\", "/")).lower()
        if path in visited:
            return
        visited.add(path)
        if path.endswith(".ani"):
            for entry in parse(read(path))["image_paths"]:
                image(entry["text"])
            return
        source = text(path)
        if path.endswith(".obj"):
            # 690 的模式附件由原 town_resources.py 独立负责。
            paths = re.findall(r"\[basic (?:motion|action)\]\s+`([^`]+)`", source)
            paths.extend(re.findall(r"`([^`]+\.ptl)`", source, re.I))
        else:
            paths = re.findall(r"`([^`]+\.(?:ani|til))`", source, re.I)
        for name in paths:
            visit(posixpath.join(posixpath.dirname(path), name))
        for name in re.findall(r"\[IMAGE\]\s+`([^`]+)`", source):
            image(name)
        for block in re.findall(r"\[passive object\](.*?)\[/passive object\]", source, re.S):
            for number in block.split()[::4]:
                visit(objects[int(number)])

    objects = listing("passiveobject")
    for path in listing("town").values():
        for name in re.findall(r"\[area\]\s+\d+\s+`([^`]+)`", text(path)):
            visit("map/" + name)
    dungeons = listing("dungeon")
    items = listing("stackable")
    for path in listing("worldmap").values():
        source = text(path)
        image(re.search(r"\[map image\]\s+`([^`]+)`", source)[1])
        for block in re.findall(r"\[dungeon\](.*?)\[/dungeon\]", source, re.S):
            for number in block.split()[::2]:
                declaration = text(dungeons[int(number)])
                for item in re.findall(r"\[required item\]\s+(\d+)", declaration):
                    read(items[int(item)])
                image(re.search(r"\[worldmap info\](?:\s+-?\d+){4}\s+`([^`]+)`", declaration)[1])
    image("Interface/SelectDungeon.img")
    image("Interface/SelectDungeonWarning.img")
    image("Interface/Community.img")
    image("Interface/DungeonInfo/DungeonInfo.img")
    return images, scripts


def tutorial_dialog(pvf, client, output):
    """0x4408C6 预载表和 dialogwindowimageindex.etc 决定引导对话底图及 NPC 图集。"""
    archive = Archive.open(pvf)
    scripts = {path: archive.read(path) for path in
               ("etc/tutorialinfo.etc", "etc/dialogwindowimageindex.etc")}
    face = re.search(rb"\[npc image index pair\]\s+\x60([^\x60]+)\x60",
                     scripts["etc/dialogwindowimageindex.etc"])[1].decode("ascii")
    images = {"sprite/interface/npc_dialog_ui.img", "sprite/" + face.lower()}
    return build(client, output, images, "town-guide-resources.json",
                 {path: sha(raw) for path, raw in scripts.items()}, prefix="town_guide")


def main():
    """已有清单内的 IMG 复用原包，其余调用维护技能按条目重建。"""
    client = load_sources()["client"]
    output = ROOT / "dnf-client"
    images, scripts = dependencies(output / "Script.pvf")
    for name in ("town", "town-object", "town-player", "game-ui", "ui"):
        existing = json.loads((output / f"{name}-resources.json").read_text("utf8"))
        images.difference_update(existing.get("image_candidates", {}))
    manifest = "town-area-resources.json"
    result = build(client, output, images, manifest, scripts, prefix="town_area", refresh_manifest=True,
                   string_tables=["worldmap.txt", "dungeon.txt", "town.txt", "stackable.txt"])
    guide = tutorial_dialog(output / "Script.pvf", client, output)
    print(json.dumps(dict(packages=len(result["packages"]) + len(guide["packages"]),
                          images=len(images) + len(guide["image_candidates"]),
                          scripts=len(scripts) + len(guide["scripts"]))))


if __name__ == "__main__":
    main()
