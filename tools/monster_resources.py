"""收集普通地图怪物的基础动作、装备图层和投掷对象所引用的 IMG。"""
import argparse
import json
import posixpath
import re
import subprocess

from character_resources import build
from dungeon_resources import collect_maps, resource_catalog
from town_area_resources import Archive, ROOT, load_sources, parse, sha


def build_monster_hud(refresh_manifest=False):
    """440526 的 Base.img 已随角色挂载，补入 511B47、A4C4B2、440706 的头像、分类和数字。"""
    root = ROOT / "dnf-client"
    images = {"sprite/monster/monsterface.img", "sprite/common/etc/category.img", "sprite/common/etc/combo.img"}
    return build(load_sources()["client"], root, images, "dungeon-monster-hud.json",
                 prefix="monster_hud", string_tables=["monster.txt", "aicharacter.txt"], refresh_manifest=refresh_manifest)


def build_finale(refresh_manifest=False):
    """按 4C397A 的最后一击 ANI 及 440727 的翻牌图集追踪实际依赖。"""
    from audio_resources import build as build_audio
    client, root = load_sources()["client"], ROOT / "dnf-client"
    path = "common/commoneffect/animation/laststrikeforkillboss.ani"
    data = Archive.open(root / "Script.pvf").read(path)
    images = {"sprite/interface/newresult/reward.img"}
    images.update("sprite/" + item["text"].lower() for item in parse(data)["image_paths"] if item["text"])
    collect_maps(client, root, images, {path: sha(data)}, "finale", refresh_manifest)
    build_audio(client, root, False, finale=True, refresh_manifest=refresh_manifest)


def build_attack_objects(refresh_manifest=False):
    """837B58 的眼球投掷物从 30004 的基本动作追到图集，保留原图像正文。"""
    root = ROOT / "dnf-client"
    pvf = Archive.open(root / "Script.pvf")
    scripts = {}

    def read(path):
        """按实际读取的脚本生成可复核的摘要。"""
        raw = pvf.read(path)
        scripts[path] = sha(raw)
        return raw

    registry = read("passiveobject/passiveobject.lst").decode("cp949")
    owner = "passiveobject/" + re.search(r"(?m)^30004\s+`([^`]+)`", registry)[1].lower()
    body = re.search(r"\[basic motion\]\s+`([^`]+)`", read(owner).decode("cp949"))[1]
    path = posixpath.normpath(posixpath.join(posixpath.dirname(owner), body)).lower()
    images = {"sprite/" + p["text"].lower() for p in parse(read(path))["image_paths"] if p["text"]}
    read("monster/zombie/particle/zombieeye.ptl")
    collect_maps(load_sources()["client"], root, images, scripts, "monster-attacks", refresh_manifest)


def build_zealot_resources(refresh_manifest=False):
    """5E3BF0、5E5CC0 和 82C430/82C5C0 的原生光环及临时装备。"""
    root = ROOT / "dnf-client"
    pvf = Archive.open(root / "Script.pvf")
    images, scripts = set(), {}
    paths = {"common/etc/animation/aura/battleauraminion" + suffix + ".ani" for suffix in ("", "s", "e")}
    paths.update("monster/soceress/animation_keraha/chillingaura" + suffix + ".ani" for suffix in ("", "damage"))
    for name in ("magedarkglow", "magelightglow"):
        base = "equipment/monster/spirit/"
        path = base + name + ".equ"
        raw = pvf.read(path)
        scripts[path] = sha(raw)
        paths.update(base + p.lower() for p in re.findall(r"`([^`]+\.ani)`", raw.decode("cp949"), re.I))
    for path in sorted(paths):
        raw = pvf.read(path)
        scripts[path] = sha(raw)
        animation_resources(raw, images)
    # 主人动画用的 AuraMaster.img 已在 appendage-resources 内。
    collect_maps(load_sources()["client"], root, images, scripts, "zealot", refresh_manifest)


def build_jungle_resources(refresh_manifest=False):
    """81BA50 创建两份公共抓取动画，树针、种子及爆炸使用各自 OBJ 的主体。"""
    root = ROOT / "dnf-client"
    pvf = Archive.open(root / "Script.pvf")
    images, scripts = set(), {}
    for folder, names in (
        ("monster/dendroid/commonani", ("grab", "grabattack")),
        ("passiveobject/monster/dendroid/animation",
         ("dendroidneedle", "rodingloneedle", "blindseed", "blastingseed", "seedboomeffect")),
    ):
        for name in names:
            path = f"{folder}/{name}.ani"
            raw = pvf.read(path)
            scripts[path] = sha(raw)
            animation_resources(raw, images)
    collect_maps(load_sources()["client"], root, images, scripts, "jungle", refresh_manifest)


def build_height_resources(refresh_manifest=False):
    """4CBDCB、80D140 等的特殊身高模板只需要待机主体的第一帧，编号证据见战斗高度模块。"""
    root = ROOT / "dnf-client"
    archive = Archive.open(root / "Script.pvf")
    images, scripts = set(), {}

    def read(path):
        """保留从对象登记到具体帧的脚本摘要。"""
        raw = archive.read(path)
        scripts[path] = sha(raw)
        return raw

    registry = read("monster/monster.lst").decode("cp949", "replace")
    names = {int(i): "monster/" + p.lower().replace("\\", "/")
             for i, p in re.findall(r"(?m)^(\d+)\s+`([^`]+)`", registry)}
    # AIC 召唤物 61342 的主体由等待 ACT 指定。264 已随载具资源挂载。
    for index in (60012, 711, 50064, 50065, 50066, 50067, 50068, 60109, 61342):
        owner = names[index]
        mob = read(owner).decode("cp949", "replace")
        motion = re.search(r"\[waiting motion\]\s+`([^`]+)`", mob, re.I)
        if not motion:
            action = re.search(r"\[waiting action\]\s+`([^`]+)`", mob, re.I)
            if not action:
                raise ValueError(f"{owner} missing waiting action")
            owner = posixpath.normpath(posixpath.join(posixpath.dirname(owner), action[1].replace("\\", "/"))).lower()
            motion = re.search(r"\[base ani\]\s+`([^`]+)`", read(owner).decode("cp949", "replace"), re.I)
        if not motion:
            raise ValueError(f"{owner} missing waiting motion")
        path = posixpath.normpath(posixpath.join(posixpath.dirname(owner), motion[1].replace("\\", "/"))).lower()
        ani = parse(read(path))
        first = ani["frames"][0]["image_path_index"]
        if not 0 <= first < len(ani["image_paths"]):
            raise ValueError(f"{path} missing first frame image")
        key = ani["image_paths"][first]["text"].lower().replace("\\", "/")
        images.add(key if key.startswith("sprite/") else "sprite/" + key)
    # 装备召唤物与地下城主体共用同一个 IMG 时复用已重封的包。
    existing = json.loads((root / "equipment-effect-resources.json").read_bytes())
    images.difference_update(entry["path"] for pack in existing["packages"] for entry in pack["entries"])
    collect_maps(load_sources()["client"], root, images, scripts, "monster-height", refresh_manifest)


def build_action_resources(archive, refresh_manifest=False):
    """从两组已收集的 ACT 复用战斗回放读取器，另打包附加动画与帧声音。"""
    from audio_resources import MONSTER_GROUPS, build as build_audio
    root = ROOT / "dnf-client"
    client = load_sources()["client"]
    scripts, images, mounted = {}, set(), set()
    for group in ("town", "town-area", "town-object", "town-player", "game-ui", "ui", "dungeon",
                  "dungeon-maps", "job", "mastery", "illusion", "hundredsword", *MONSTER_GROUPS):
        report = json.loads((root / f"{group}-resources.json").read_bytes())
        mounted.update(report["image_candidates"])
        if group in MONSTER_GROUPS:
            for path, digest in report["scripts"].items():
                if path.endswith(".act"):
                    if sha(archive.read(path)) != digest:
                        raise ValueError(f"ACT digest mismatch: {path}")
                    scripts[path] = digest
    dependencies = json.loads(subprocess.check_output(
        ["cargo", "run", "--locked", "--offline", "-q", "-p", "dnf-game", "--example",
         "monster_action_resources", "--", root / "Script.pvf"],
        input=json.dumps(sorted(scripts)).encode(), cwd=ROOT))
    for path in dependencies["missing"]:
        print("missing optional ACT sub animation", path)
    for path in dependencies["animations"]:
        raw = archive.read(path)
        scripts[path] = sha(raw)
        for entry in parse(raw)["image_paths"]:
            key = entry["text"].lower().replace("\\", "/")
            if key:
                images.add(key if key.startswith("sprite/") else "sprite/" + key)
    images.difference_update(mounted)
    collect_maps(client, root, images, scripts, "monster-actions", refresh_manifest,
                 package_name="dungeon_monster_actions")
    audio = build_audio(client, root, False, breakables=set(dependencies["sounds"]),
                        breakable_group="monster-action", refresh_manifest=refresh_manifest)
    print(dict(sub_animations=len(dependencies["animations"]), images=len(images), tags=len(audio["tags"])))


def animation_resources(raw, images, sounds=None):
    """同时收集主体、附层和额外动作的图集及 ANI 帧声音。"""
    ani = parse(raw)
    for item in ani["image_paths"]:
        key = item["text"].lower().replace("\\", "/")
        if key:
            images.add(key if key.startswith("sprite/") else "sprite/" + key)
    if sounds is not None:
        for frame in ani["frames"]:
            for param in frame["parameters"]:
                if param["tag"] == "[PLAY SOUND]" and (name := param["value"]["value"]["text"]):
                    sounds.add(name)


def monster_dependencies(archive, *, missing_animations=None, all_motions=False, sounds=None):
    """入口补包与完整怪物包共用 MOB、EQU、投掷对象和动作解析。"""
    images, scripts, visited = set(), {}, set()

    def read(path):
        """记录脚本摘要。"""
        data = archive.read(path)
        scripts[path] = sha(data)
        return data

    drops = {0}
    objects = {int(i): "passiveobject/" + p for i, p in re.findall(
        r"(\d+)\s+`([^`]+)`", read("passiveobject/passiveobject.lst").decode("cp949", "replace"))}

    def collect(owner):
        """装备相对 equipment 根目录，动画相对各自 MOB、EQU 或 OBJ。"""
        owner = owner.replace("\\", "/").lower()
        if owner in visited:
            return
        visited.add(owner)
        source = read(owner).decode("cp949", "replace")
        for tag, data in re.findall(r"(?ms)^\[([^]]+)\](.*?)(?=^\[|\Z)", source):
            if tag == "item" and owner.endswith(".mob"):
                drops.update(map(int, data.split()[::2]))
            if tag == "equipment":
                for name in re.findall(r"`([^`]+\.equ)`", data, re.I):
                    collect("equipment/" + name)
            if tag == "throw attack":
                if sounds is not None:
                    sounds.update(re.findall(r"\x60\[throw sound\]\x60\s+\x60([^\x60]+)\x60", data))
                for index in re.findall(r"`\[passive object index\]`\s+(\d+)", data):
                    if int(index) in objects:
                        collect(objects[int(index)])
            # 基础包保持原有选取范围。增量包对 MOB 和投掷 OBJ 追踪所有声明的动画，
            # 包括 [add object effect]、[etc motion]、[ready action] 和入场动作。
            if not (all_motions and owner.endswith((".mob", ".obj"))) and tag.replace("action", "motion") not in {
                "waiting motion", "move motion", "damage motion 1", "damage motion 2",
                "attack motion", "basic motion", "down motion", "sit motion", "motion list",
            }:
                continue
            for name in re.findall(r"`([^`]+\.(?:ani|act))`", data, re.I):
                path = posixpath.normpath(posixpath.join(posixpath.dirname(owner), name.replace("\\", "/"))).lower()
                if path.endswith(".act"):
                    ani = re.search(r"\[BASE ANI\]\s+`([^`]+\.ani)`", read(path).decode("cp949", "replace"), re.I)
                    if not ani:
                        continue
                    path = posixpath.normpath(posixpath.join(posixpath.dirname(path), ani[1].replace("\\", "/"))).lower()
                # 4C9660 起身前检查坐下主体是否存在，部分 ACT 只声明了 PVF 中不存在的 ANI。
                if tag in ("sit motion", "sit action") and path not in archive.by_path:
                    print("missing optional sitting ANI", path)
                    continue
                # 全部任务房审计区分 PVF 本身缺失与重封漏项。普通构建仍严格读取。
                if missing_animations is not None and path not in archive.by_path:
                    missing_animations.add(path)
                    continue
                if path in scripts:
                    continue
                animation_resources(read(path), images, sounds)

    return images, scripts, visited, drops, read, collect


def build_monsters(catalog, refresh_manifest=False):
    """按 monster.lst 和 passiveobject.lst 追踪相对引用，单独组合跨原包的动画图集。"""
    from city_hall_resources import collect as collect_city_hall
    collect_city_hall()
    build_monster_hud(refresh_manifest)
    build_attack_objects(refresh_manifest)
    build_zealot_resources(refresh_manifest)
    build_jungle_resources(refresh_manifest)
    build_finale(refresh_manifest)
    root = ROOT / "dnf-client"
    archive = Archive.open(root / "Script.pvf")
    images, scripts, visited, drops, read, collect = monster_dependencies(archive)
    for path in sorted(set(catalog["monsters"]["sources"].values())):
        collect(path)
    stackables = {int(i): "stackable/" + p for i, p in re.findall(
        r"(\d+)\s+`([^`]+)`", read("stackable/stackable.lst").decode("utf8", "replace"))}
    # 普通金币使用 gold.stk 的图标，有场地图的堆叠物品使用 field image。
    for item in sorted(drops & stackables.keys()):
        source = read(stackables[item].lower()).decode("cp949", "replace")
        tag = "field image" if "[field image]" in source else "icon"
        name = re.search(r"\[" + tag + r"\]\s+`([^`]+)`", source)[1]
        images.add("sprite/" + name.lower())
    read("data/ui/newresult.sd")
    images.add("sprite/interface/newresult/result.img")
    for group in ("town", "town-area", "town-object", "town-player", "game-ui", "ui", "dungeon", "dungeon-maps", "job"):
        images.difference_update(json.loads((root / (group + "-resources.json")).read_bytes())["image_candidates"])
    collect_maps(load_sources()["client"], root, images, scripts, "monsters", refresh_manifest,
                 package_name="dungeon_monsters_v2")
    print(dict(monster_scripts=len(scripts), monster_images=len(images)))

    # 9041F3 登记召唤技能的属性行。复用 MOB 动作扫描，仅补齐普通地图清单里没有的图。
    scripts.clear()
    images.clear()
    visited.clear()
    read("passiveobject/passiveobject.lst")
    registry = read("monster/monster.lst").decode("cp949", "replace")
    for name in re.findall(r"\d+\s+`([^`]+\.mob)`", registry, re.I):
        path = posixpath.normpath("monster/" + name.replace("\\", "/")).lower()
        if b"[summon skill status up rate]" in archive.read(path):
            collect(path)
    for group in ("town", "town-area", "town-object", "town-player", "game-ui", "ui", "dungeon", "dungeon-maps",
                  "job", "dungeon-monsters"):
        images.difference_update(json.loads((root / (group + "-resources.json")).read_bytes())["image_candidates"])
    collect_maps(load_sources()["client"], root, images, scripts.copy(), "summons", refresh_manifest)
    print(dict(summon_scripts=len(scripts), summon_images=len(images)))
    build_action_resources(archive, refresh_manifest)

    # 511B0B、8817B7 用 MOB 第二个整数构造图集路径，MonsterDiePiece.ani 自身没有 IMG。
    images.clear()
    scripts.clear()
    registry = read("monster/monster.lst").decode("cp949", "replace")
    for name in re.findall(r"\d+\s+`([^`]+\.mob)`", registry, re.I):
        path = posixpath.normpath("monster/" + name.replace("\\", "/")).lower()
        row = re.search(rb"\[die effect\]\s+(-?\d+)\s+(\d+)\s+(-?\d+)", archive.read(path))
        if row and int(row[2]) and not int(row[3]) & 1:
            read(path)
            images.add(f"sprite/monster/common/m{int(row[2]):04d}.img")
    animations = {"monster/common/animation/monsterdieflash.ani"}
    for name in ("piece", "blood", "smoke"):
        path = f"monster/common/particle/monsterdie{name}.ptl"
        source = read(path).decode("cp949")
        for ani in re.findall(r"`([^`]+\.ani)`", source, re.I):
            animations.add(posixpath.normpath(posixpath.join(posixpath.dirname(path), ani)).lower())
    for path in sorted(animations):
        for item in parse(read(path))["image_paths"]:
            if item["text"]:
                images.add("sprite/" + item["text"].lower())
    for group in ("town", "town-area", "town-object", "town-player", "game-ui", "ui", "dungeon", "dungeon-maps",
                  "job", "dungeon-monsters", "dungeon-summons"):
        images.difference_update(json.loads((root / (group + "-resources.json")).read_bytes())["image_candidates"])
    collect_maps(load_sources()["client"], root, images, scripts, "deaths", refresh_manifest)
    print(dict(death_scripts=len(scripts), death_images=len(images)))
    # 末动作的复活路径还要读取地图控制对象，放在共享战斗图集之后去重。
    from death_action_resources import collect as collect_death_actions
    collect_death_actions(refresh_manifest)
    from monster_act_objects import collect as collect_act_objects
    collect_act_objects(refresh_manifest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--refresh-manifests', action='store_true', help='仅刷新派生清单，不覆盖不同的素材正文')
    parser.add_argument('--height-only', action='store_true', help='只收集特殊高度模板的待机主体首帧')
    args = parser.parse_args()
    if not args.height_only:
        build_monsters(resource_catalog(ROOT / "dnf-client/Script.pvf"), args.refresh_manifests)
    build_height_resources(args.refresh_manifests)
    if not args.height_only:
        from monster_equipment import build as build_equipment
        build_equipment(args.refresh_manifests)
