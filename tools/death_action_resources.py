"""从 Citris-60 追踪投石车、伪装者与复仇骑士的末动作、复活及其房间依赖。"""
from collections import Counter
import json
import re
import xml.etree.ElementTree as ET

from audio_resources import build as build_audio
from audit_death_actions import COMMAND, ENTRY, placements, registry, relative
from dungeon_resources import collect_maps
from town_area_resources import Archive, ROOT, dependencies, load_sources, parse, sha


# 只在对应 MAP 的实际摆放中选择起点。后续按 ACT 编号递归，复活循环不重复处理。
ROOMS = {
    9001: {("passiveobject", 8104)},
    9005: {("passiveobject", 8104)},
    7104: {("monster", 61000), ("monster", 56801)},
    7106: {("monster", 56408), ("monster", 61004)},
    16205: {("monster", 61347), ("monster", 61348), ("monster", 61349), ("passiveobject", 8599)},
}

# 角色、城镇、地下城和战斗入口实际挂载的共享清单，不以目录中存在任意同名图集为准。
SHARED = (
    "town-area", "job", "reflectguard", "wavehop", "waveeye", "equipment-effect",
    "equipment-warning", "dungeon", "dungeon-maps", "dungeon-special-rooms",
    "dungeon-breakable", "dungeon-monsters", "dungeon-monster-actions", "dungeon-deaths",
    "dungeon-sealed", "dungeon-monster-equipment", "item-summon", "asurawave",
)


def collect(refresh_manifest=False):
    """房间、通道共用地图解析器，战斗对象从登记表和相对文件路径取依赖。"""
    client = load_sources()["client"]
    root = ROOT / "dnf-client"
    pvf = Archive.open(client / "Script.pvf")
    catalogs = {kind: registry(pvf, kind) for kind in ("map", "dungeon", "monster", "passiveobject")}
    gates, actors = set(), set()
    for room, required in ROOMS.items():
        source = pvf.read(catalogs["map"][room]).decode("cp949")
        if not required <= set(placements(source)):
            raise ValueError(f"末动作来源与地图 {room} 不符")
        actors.update(required)
        group = re.search(r"\[dungeon\](.*?)\[/dungeon\]", source, re.S)[1]
        for dungeon in map(int, group.split()):
            data = pvf.read(catalogs["dungeon"][dungeon])
            rows = re.search(rb"\[pathgate object\]((?:\s+-?\d+){10})", data)[1]
            gates.update(n for n in map(int, rows.split()) if n >= 0)
    images, scripts, sounds = dependencies(
        client / "Script.pvf", catalog={"maps": sorted(ROOMS), "gates": sorted(gates)}
    )
    # 地图解析器只跟踪静态显示。已读过基础动作的 OBJ 仍需继续读它的末动作和子对象。
    visited = set()

    def image(name):
        """统一 ANI、PTL 和头像引用的图集路径。"""
        if name:
            name = name.lower().replace("\\", "/")
            images.add(name if name.startswith("sprite/") else "sprite/" + name)

    def visit(path, *, direct=False):
        """沿动作切换、附层、投射物和召唤指令读取每个被引用脚本一次。"""
        if path in visited:
            return
        visited.add(path)
        raw = pvf.read(path)
        scripts[path] = sha(raw)
        if path.endswith(".ani"):
            ani = parse(raw)
            for entry in ani["image_paths"]:
                image(entry["text"])
            for frame in ani["frames"]:
                for field in frame["parameters"]:
                    if field["tag"] == "[PLAY SOUND]":
                        sounds.add(field["value"]["value"]["text"])
            return
        text = raw.decode("cp949")
        for name in re.findall(r"`([^`]*)`", text):
            if name.lower().endswith(".ani"):
                child = relative(path, name)
                if direct and child not in pvf.by_path:
                    # 56106 的末动作主体在原档缺失，两个附层仍要独立核对。
                    print("原版 PVF 缺少动画", path, child)
                    continue
                visit(child)
            elif not direct and name.lower().endswith((".act", ".ptl", ".atk", ".ai")):
                visit(relative(path, name))
            elif name.lower().endswith(".img"):
                image(name)
        if not direct:
            for command, index in COMMAND.findall(text):
                kind = "monster" if command.upper() == "SUMMON MONSTER" else "passiveobject"
                visit(catalogs[kind][int(index)])
        for tag, body in re.findall(r"(?ms)^\[([^]]+)\](.*?)(?=^\[|\Z)", text):
            if "sound" in tag.lower() or tag in ("string data", "hit wav"):
                sounds.update(re.findall(r"`([A-Z_0-9]+)`", body))

    for kind, index in sorted(actors):
        visit(catalogs[kind][index])
    # 先完成以上对象的所有子动作，再补全其他 MOB 的末动作主体、附层和声音。
    # 共享 ACT 在 visited 中只计一次，登记模板个数另计。
    owners = set()
    for index, path in catalogs["monster"].items():
        if path not in pvf.by_path:
            continue
        raw = pvf.read(path)
        for tag, name in ENTRY.findall(raw.decode("cp949")):
            if tag.lower() == "last action":
                scripts[path] = sha(raw)
                owners.add(index)
                visit(relative(path, name), direct=True)
    scripts["monster/monster.lst"] = sha(pvf.read("monster/monster.lst"))
    for name in [f"{group}-resources.json" for group in SHARED] + ["dungeon-monster-hud.json"]:
        images.difference_update(json.loads((root / name).read_bytes())["image_candidates"])

    # 不能按同名标签猜选文件。原表 MEGAIRA_ATK_01 同时对应两份不同的 WAV。
    counts = Counter(node.attrib["ID"] for node in ET.parse(client / "audio.xml").getroot())
    ambiguous = {tag for tag in sounds if counts[tag] > 1}
    if ambiguous:
        print("原版 audio.xml 中重复声明，未选取", sorted(ambiguous))
    collect_maps(client, root, images, scripts, "death-actions", refresh_manifest)
    audio = build_audio(client, root, False, breakables=sounds - ambiguous,
                        breakable_group="death-actions", refresh_manifest=refresh_manifest)
    print("末动作模板", len(owners), "战斗依赖", Counter(q.rsplit(".", 1)[-1] for q in visited),
          "新增 IMG", len(images), "WAV", sum(len(row["entries"]) for row in audio["packages"]))


if __name__ == "__main__":
    collect()
