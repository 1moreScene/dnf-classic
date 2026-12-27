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


def map_sounds(raw):
    """读取地图所有 sound 段内的音乐与环境音标签。"""
    return {name.decode('ascii') for block in re.findall(rb"\[sound\](.*?)\[/sound\]", raw, re.S)
            for name in re.findall(rb"`([^`]+)`", block)}


def gate_files(source):
    """622650 按字符串槽读取同序的模式和变化值。空槽也消耗一对整数。"""
    files = re.findall(r"`([^`]*)`", re.search(r"\[string data\](.*?)\[/string data\]", source, re.S)[1])
    values = list(map(int, re.search(r"\[int data\](.*?)\[/int data\]", source, re.S)[1].split()))
    return zip(files, values[::2], values[1::2], strict=True)


def dependencies(pvf, dungeon=None, *, catalog=None):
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

    def cutscene(source):
        """TWN 与 DGN 均按脚本路径和帧号取图，完整保留对应 IMG。"""
        for name in re.findall(r"(?m)^\[cutscene image\]\s+`([^`]+)`\s+-?\d+", source):
            image(name)

    def visit(path, variation=None):
        """按 MAP、TIL、ACT、PTL 和 ANI 真实引用追踪初始可见资源。"""
        path = posixpath.normpath(path.replace("\\", "/")).lower()
        if (path, variation) in visited:
            return
        visited.add((path, variation))
        if path.endswith(".ani"):
            try:
                entries = parse(read(path))["image_paths"]
            except ValueError as error:
                raise ValueError(f"{path}: {error}") from error
            for entry in entries:
                name = entry["text"]
                image(name % variation[:name.count('%')] if variation and '%' in name else name)
            return
        source = text(path)
        if path.endswith(".obj"):
            if catalog is not None and path in gate_paths:
                # MAP 也可直接放置通道对象，其变化参数与 DGN 通道一同读取。
                return
            if dungeon is not None:
                paths = re.findall(r"`([^`]+\.(?:ani|til|act|ptl))`", source, re.I)
            elif catalog is not None:
                # 地图初始对象按 MapObject::create 取主体，销毁粒子不属于初始附件。
                paths = re.findall(r"\[basic (?:motion|action)\]\s+`([^`]+)`", source)
                if not paths:
                    for block in re.findall(r"\[string data\](.*?)\[/string data\]", source, re.S):
                        paths.extend(re.findall(r"`([^`]+\.ptl)`", block, re.I))
            else:
                # 690 的模式附件由原 town_resources.py 独立负责。
                paths = re.findall(r"\[basic (?:motion|action)\]\s+`([^`]+)`", source)
                paths.extend(re.findall(r"`([^`]+\.ptl)`", source, re.I))
        else:
            paths = re.findall(r"`([^`]+\.(?:ani|til))`", source, re.I)
            if catalog is not None and path.endswith(".ptl"):
                for name in re.findall(r"`([^`]+\.img)`", source, re.I):
                    image(name)
        for name in paths:
            visit(posixpath.join(posixpath.dirname(path), name))
        if path.endswith(".obj"):
            # 与 ObjectDefinition 一样解析 OBJ 的附加动画，跳过原归档中缺失的引用。
            for block in re.findall(r"\[add object effect\](.*?)\[/add object effect\]", source, re.S):
                for name in re.findall(r"`([^`]+)`", block):
                    effect = posixpath.normpath(posixpath.join(posixpath.dirname(path), name.replace("\\", "/"))).lower()
                    if effect in archive.by_path:
                        visit(effect)
        for name in re.findall(r"\[IMAGE\]\s+`([^`]+)`", source):
            image(name)
        for block in re.findall(r"\[passive object\](.*?)\[/passive object\]", source, re.S):
            for number in block.split()[::4]:
                visit(objects[int(number)])

    objects = listing("passiveobject")
    gate_paths = {objects[n].lower() for n in catalog['gates']} if catalog is not None else set()
    # 496093…4960EC 和 B2160A 都按脚本取帧。城镇和地下城会引用同一插图，
    # 由先挂载的 town-area 统一提供，后续清单按已有目录去重。
    dungeons = listing("dungeon")
    for path in dungeons.values():
        cutscene(text(path))
    image("Common/Etc/MonoLayer.img")
    if dungeon is not None or catalog is not None:
        # B26370 选图请求，B25CF5 倒计时。CLICK_BUTTON2 和 MAP_DISAPPEAR 已在基础包。
        sounds = {'MAP_SELECT', 'MAP_COUNTDOWN'}
        maps = listing("map")
        # 只追踪登记表内显式开启相遇透明度的对象，分别经 basic motion 或 basic action 到达 ANI。
        for path in objects.values():
            if path.lower() not in archive.by_path:
                continue
            tags = re.findall(rb'(?im)^[ \t]*\[transparent on meet player\]\s+([-+]?\d+)\b', archive.read(path))
            if tags and int(tags[-1]) != 0:
                visit(path)
        if catalog is not None:
            # 复用 Rust 的 WDM、DGN、MAP 选择结果，包含显式指定且归属不同的房间。
            selected = [maps[number] for number in catalog['maps']]
            gate_ids = catalog['gates']
        else:
            selected = []
            for path in maps.values():
                if not path.lower().endswith(".map"):
                    continue
                raw = archive.read(path)
                group = re.search(rb"\[dungeon\](.*?)\[/dungeon\]", raw, re.S)
                if b"[dungeon start area]" in raw and group and str(dungeon).encode() in group[1].split():
                    selected.append(path)
            gates = re.search(r"\[pathgate object\]((?:\s+-?\d+){10})", text(dungeons[dungeon]))[1]
            gate_ids = [n for n in map(int, gates.split()) if n != -1]
        for path in selected:
            visit(path)
            sounds.update(map_sounds(archive.read(path)))
        for index in gate_ids:
            path = objects[index]
            # 494CA9 传入关闭状态，622838 用 (0, variation) 载入，622841 仅附加模式 0/1。
            for name, mode, variant in gate_files(text(path)):
                if name and (catalog is not None or name.lower().endswith('.til') or mode in (0, 1)):
                    visit(posixpath.join(posixpath.dirname(path), name), (0, variant))
        return images, scripts, sounds
    # B1EC90 另取版本标识，标题的 IMG 由各自的 ANI 指定。
    image("sprite/nowloading.img")
    for path in listing("town").values():
        source = text(path)
        cutscene(source)
        for name in re.findall(r"\[entering title\]\s+`([^`]+)`", source):
            visit(posixpath.join(posixpath.dirname(path), name))
        for name in re.findall(r"\[area\]\s+\d+\s+`([^`]+)`", source):
            visit("map/" + name)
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


def tutorial_arrow(pvf, client, output):
    """AD3DA7、AD3DEC 的箭头与发光层共享 ANI 声明的图集。"""
    archive = Archive.open(pvf)
    scripts = {path: archive.read(path) for path in
               ("ui/tutorial/downarrow.ani", "ui/tutorial/downarrowdodge.ani")}
    images = {"sprite/" + entry["text"].lower() for raw in scripts.values()
              for entry in parse(raw)["image_paths"]}
    return build(client, output, images, "tutorial-arrow-resources.json",
                 {path: sha(raw) for path, raw in scripts.items()}, prefix="tutorial_arrow")


def party_faces(client, output):
    """CNUser 没有城镇角色对象时，56E06B 按职业读取 defaultfaces.img。"""
    return build(client, output, {"sprite/character/defaultfaces.img"}, "party-resources.json", prefix="party")


def hell_selection(client, output):
    """440656 登记选图底图，B23384 通过同一份循环 ANI 创建五个独立实例。"""
    path = "worldmap/animation/hellfire.ani"
    raw = Archive.open(output / "Script.pvf").read(path)
    images = {"sprite/interface/selectdungeonhell.img"}
    images.update("sprite/" + entry["text"].lower() for entry in parse(raw)["image_paths"])
    return build(client, output, images, "worldmap-hell-resources.json", {path: sha(raw)},
                 prefix="worldmap_hell")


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
    arrow = tutorial_arrow(output / "Script.pvf", client, output)
    party = party_faces(client, output)
    hell = hell_selection(client, output)
    print(json.dumps(dict(packages=sum(len(m["packages"]) for m in (result, guide, arrow, party, hell)),
                          images=sum(len(m["image_candidates"]) for m in (result, guide, arrow, party, hell)),
                          scripts=sum(len(m["scripts"]) for m in (result, guide, arrow, hell)))))


if __name__ == "__main__":
    main()
