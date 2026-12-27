"""只从固定版本客户端选取破坏动作、碎片、陷阱和掉落引用的资源。"""
import csv
import json
import posixpath
import re
from dungeon_resources import collect_maps, audio
from town_area_resources import Archive, ROOT, load_sources, parse, sha
from item_script_research import registry


# 只复用角色与地下城确实挂载的图包，不能因本地存在其他场景清单漏掉 IMG。
SEALED_SHARED = {
    f'{group}-resources.json' for group in (
        'dungeon-monsters', 'dungeon-monster-actions', 'dungeon-monster-equipment',
        'dungeon-vehicle', 'equipment-warning', 'job', 'town-level-up', 'bloodskills',
        'wavehop', 'vanekhazan',
    )
} | {'dungeon-monster-hud.json'}


def collect(mechanisms=False, vehicles=False, tombstone=False, arena=False, monster_sources=False, eggs=False, devices=False, sealed=False, rooms=False, *, audio_only=False):
    """按原工厂和 MAP 引用选择 OBJ，保留每层相对路径。"""
    root = ROOT / 'dnf-client'
    client = load_sources()['client']
    pvf = Archive.open(root / 'Script.pvf')
    constructors = json.loads((ROOT/'docs/pvf-script/evidence/breakable-exe.json').read_bytes())['allocated_constructors']
    ids = {i for indexes in constructors.values() for i in indexes}
    objects = {r['id']:r['path'] for r in registry(pvf, 'passiveobject/passiveobject.lst')}
    items = {r['id']:r['path'] for r in registry(pvf, 'stackable/stackable.lst')}
    images, tags, scripts = set(), {'WASTE_BOX_HIT'}, {}
    non_img_references = set()

    def visit(path, room=False):
        """解析 OBJ、PTL 和 ANI 的直接依赖，跳过 PVF 本身缺失的引用。"""
        path = posixpath.normpath(path.lower().replace('\\','/'))
        if path in scripts or path not in pvf.by_path:
            return
        raw = pvf.read(path)
        scripts[path] = sha(raw)
        if path.endswith('.ani'):
            for img in parse(raw)['image_paths']:
                if img['text']:
                    name = img['text'].lower().replace('\\','/')
                    name = name if name.startswith('sprite/') else 'sprite/' + name
                    if sealed and not name.endswith('.img'):
                        non_img_references.add(name)
                        continue
                    images.add(name)
            return
        text = raw.decode('cp949','replace')
        # 空字符串也占一对反引号，不能从右引号开始匹配后一个资源名。
        for name in re.findall(r'`([^`]*)`', text):
            # --rooms 已收集常驻怪物的直接动画和粒子。这里只扩展其 ACT、投掷、EQU 和命中声。
            if room and name.lower().endswith(('.ani', '.ptl', '.img')):
                continue
            if name.lower().endswith(('.ani','.ptl','.act')):
                visit(posixpath.join(posixpath.dirname(path),name), room)
            elif sealed and name.lower().endswith('.atk'):
                visit(posixpath.join(posixpath.dirname(path),name))
            elif name.lower().endswith('.img'):
                images.add('sprite/'+name.lower().replace('\\','/'))
        if sealed:
            # 905F12 从 equipment 根目录读 MOB 装备。投掷、ACT 创建则按编号查 passiveobject.lst。
            for block in re.findall(r'\[equipment\](.*?)\[/equipment\]', text, re.S):
                for name in re.findall(r'`([^`]+\.equ)`', block, re.I):
                    visit('equipment/' + name)
            for block in re.findall(r'\[throw attack\](.*?)\[/throw attack\]', text, re.S):
                for index in re.findall(r'`\[passive object index\]`\s+(\d+)', block):
                    visit(objects[int(index)])
            for block in re.findall(r'(?ms)^\[(?:SOUND(?: PROBABILITY)?|hit wav)\](.*?)(?=^\[|\Z)', text):
                tags.update(re.findall(r'`([^`]+)`', block))
        if sealed or group == 'breakable':
            # 破坏动作也会按编号创建子对象，递归收集其全部动作，已记录的脚本不再展开。
            for index in re.findall(r'\[CREATE PASSIVEOBJECT\]\s*\[INDEX\]\s*(\d+)', text, re.I):
                visit(objects[int(index)])
        if path.endswith('.obj'):
            for block in re.findall(r'\[sound category\](.*?)\[/sound category\]',text,re.S):
                tags.update(re.findall(r'`([A-Z_0-9]+)`',block))
            for block in re.findall(r'\[string data\](.*?)\[/string data\]',text,re.S):
                tags.update(re.findall(r'`([A-Z_0-9]+)`',block))

    group = 'mechanism' if mechanisms else 'breakable'
    visit('common/commoneffect/animation/trapexclamation.ani')
    # 普通行和特殊行共用同一组可破坏 ACT 对象。
    factories = json.loads((ROOT/'docs/pvf-script/evidence/passive-lifecycle-exe.json').read_bytes())
    actions = {i for i in factories['allocated_constructors']['0x5edff0']
               if i in objects and objects[i] in pvf.by_path and b'[hp destroy]' in pvf.read(objects[i])}
    if rooms:
        # 只展开封印格和战场明示的 MAP，以及各自实际引用的怪物模板。
        from town_area_resources import dependencies
        group = 'special-rooms'
        ids = set()
        maps, mobs = set(), set()
        tags.clear()
        for entry in registry(pvf, "dungeon/dungeon.lst"):
            raw = pvf.read(entry["path"])
            maps.update(int(x) for x in re.findall(rb'\[(?:seal door map index|warroom map index)\]\s*(\d+)', raw))
            for block in re.findall(rb'\[spawn [^\]]+ index\](.*?)\[/spawn ', raw, re.S):
                mobs.update(map(int, re.findall(rb'\d+', block)))
        images, scripts, _ = dependencies(root / 'Script.pvf', catalog={'maps':sorted(maps), 'gates':[]})
        for entry in registry(pvf, 'map/map.lst'):
            if entry['id'] in maps:
                for block in re.findall(rb'\[monster\](.*?)\[/monster\]', pvf.read(entry['path']), re.S):
                    mobs.update(map(int, re.findall(rb'(\d+)\s+(?:-?\d+\s+){7}`', block)))
        for entry in registry(pvf, 'monster/monster.lst'):
            if entry['id'] in mobs:
                visit(entry['path'])
    elif sealed:
        # 6C24A0 的守护者、封印组内 MOB 与独立机关创建的子对象。
        group = 'sealed'
        ids = {40006, 48024}
        scripts.clear()
        images.clear()
        # 0xDCB934、0xDCBAE8 为 EXE 中的声音名，未写入封印门 OBJ。
        tags = {'HELLGATE_OPEN_01', 'HELLGATE_OPEN'}
        mobs = {1006}
        for source in ('etc/hellparty.etc', 'monster/monster.lst', 'passiveobject/passiveobject.lst'):
            scripts[source] = sha(pvf.read(source))
        for block in re.findall(rb'\[group\]\s*`[A-E]`(.*?)\[/group\]', pvf.read("etc/hellparty.etc"), re.S):
            mobs.update(int(i) for i, apc in re.findall(rb'(\d+)\s+([01])\b', block) if apc == b'0')
        monsters = registry(pvf, "monster/monster.lst")
        for entry in monsters:
            if entry['id'] in mobs:
                visit(entry['path'])
        # 封印房间还保留原 MAP 的普通怪物，其 ACT 也可以创建独立的攻击对象。
        maps, residents = set(), set()
        for entry in registry(pvf, 'dungeon/dungeon.lst'):
            raw = pvf.read(entry['path'])
            indices = re.findall(rb'\[seal door map index\]\s*(\d+)', raw)
            if indices:
                maps.update(map(int, indices))
                scripts[entry['path']] = sha(raw)
        for entry in registry(pvf, 'map/map.lst'):
            if entry['id'] in maps:
                raw = pvf.read(entry['path'])
                scripts[entry['path']] = sha(raw)
                for block in re.findall(rb'\[monster(?: condition)?\](.*?)\[/monster', raw, re.S):
                    residents.update(map(int, re.findall(rb'(\d+)\s+(?:-?\d+\s+){7}`', block)))
        for entry in monsters:
            if entry['id'] in residents:
                visit(entry['path'], room=True)
    elif devices:
        # 按 610710 的登记清单、62FD4E 和 625911 等运行时选择补全资源。
        from audio_resources import attack_hit_tags
        group = "devices"
        ids = {258, 261, 262, 263, 264, 268, 270, 340, 799, 804, 805, 819, 829, 832,
               833, 837, 838, 840, 843, 858, 879, 880, 889, 890, 1006, 1007, 1016,
               1017, 1018, 1023, 1051, 1054, 1055, 1061, 1064, 8550, 8566, 8567, 8573,
               1071, 30507, 30518, 30519, 30528, 40002, 40003, 40008}
        # 627ECE、62C7A0、62C940 从机关创建藤蔓、混乱气体、火焰爆炸和地火。
        ids.update((1030, 1070, 48021, 40006))
        scripts.clear()
        images.clear()
        tags = set("TRANSMISSION_OBJECT TRANSMISSION_SUMMON IRON_HIT SPINNER_BREAK TRAP_STONE_ROLLING_LOOP CROSS_CRASH BISHOP_EYE".split())
        tags.update("SPINNER_ON SPINNER_LOOP BURN_VINE SIZZLE_LOOP CHANDELIER_CUT".split())
        tags.update(("TRAP_GRASS_DIE", "TRAP_GRASS_HIT", "WALK_VINE_LOOP"))
        # 62AB34…62AB6D 的两组重力变化音效。633341 的触手循环由 spine-lotus 收集。
        tags.update(("BEHEMOTH_CRY", "ZOOM_UP", "BEHEMOTH_SCREAM", "SUDDEN_DROP"))
        # 62F110 的场景音效、7DF240 的受击和 7DF433 的逃跑标签。缺少的原始声明进入清单。
        tags.update(("R_SIROCO_SCREAM", "R_ROBBER_DMG", "R_ROBBER_RUN"))
        # MAP 已收集主体图像。沿已登记为机关的动作对象读取 ATK 命中声，不重复打包地图图集。
        with (ROOT / 'docs/pvf-script/evidence/dungeon-objects.tsv').open(encoding='utf8') as table:
            device_actions = tuple(row['OBJ路径'] for row in csv.DictReader(table, delimiter='\t')
                                   if row['核对结果'] == 'ACT命中触发')
        tags.update(attack_hit_tags(root, ('dungeon-maps',), device_actions))
        for entry in registry(pvf, "monster/monster.lst"):
            if entry["id"] in (430, 1075, 16, 5006):
                visit(entry["path"])
        for name in ("EyeShineEffect", "DarkCircleEffect"):
            visit(f"passiveobject/mapobject/trap/eyeofobserver/animation/underfoot_{name}.ani")
        for name in ("VictimADie", "VictimFire"):
            visit(f"passiveobject/mapobject/trap/animation/{name}.ani")
        # 61FA28 从 DB8920 直接读取烟雾发射器，和 OBJ 字符串槽 2 的运动 PTL 分开。
        visit("passiveobject/mapobject/trap/particle/fume.ptl")
        # 62EF30、6309DF 的气泡直接取自 EXE，不在 SeaGrass 和 Spiner 的 OBJ 中。
        visit("passiveobject/mapobject/trap/particle/spinerbubble.ptl")
        visit("passiveobject/mapobject/breakableobject/particle/seagrassbubble.ptl")
        tags.add("CHANDELIER_BROKEN")
    elif eggs:
        # 6312B0 的两段循环、破裂音及 63146E 创建的沼泽。
        group = "starfish"
        ids = {1024, 1031}
        scripts.clear()
        images.clear()
        # 83103F、8306C7 分别创建墨汁发射器、启动滚动声组。
        visit("monster/starfish/particle/tentacle.ptl")
        tags = {"WRIGGLE_SLOW_LOOP", "WRIGGLE_FAST_LOOP", "HATCH_EGG", "MOVING_ATTACK_LOOP"}
    elif monster_sources:
        # 629670、62F570 的四项选择表。地图表不包含由 16 运行时生成的怪物。
        group = "monster-sources"
        ids = {817, 1000}
        scripts.clear()
        images.clear()
        tags.clear()
        for entry in registry(pvf, "monster/monster.lst"):
            if entry["id"] in (600, 220, 221):
                visit(entry["path"])
    elif arena:
        # 634E90、634F90、6375F0、638810 和 6BCC3A 使用额外动作和间接生成的模板。
        group = "pvp-objects"
        ids = {269, 1020, 1014, 48012, 48045, *range(2950, 2960)}
        scripts.clear()
        images.clear()
        for name in ("dm_vanish", "dm_floor_vanish"):
            visit(f"passiveobject/mapobject/breakableobject/fairy/animation/{name}.ani")
        tags = set("SWAMP_BUBBLE_LOOP R_WALK_SWAMP_LOOP FAN_ROTATE_LOOP FAN_WIND_BLOW_LOOP CRYSTAL_BREAK THRON_HIT DMATCH_ITEM_GET 5SECOND R_SNOW_SLIDE".split())
    elif tombstone:
        group = "tombstone"
        ids = {20014, 20015}
        scripts.clear()
        images.clear()
        tags = {"TOMBTONE_STUCK", "TOMBSTONE_DIG", "STONE_HIT", "TOMBSTONE_DROP"}
        visit("skill/swordman/tombstonerain.skl")
        visit("passiveobject/character/swordman/attackinfo/tombstone.atk")
    elif vehicles:
        # 7B9840、7B9D60 与子对象创建的实际模板，补齐由 C++ 而非脚本选择的附件。
        group = "vehicle"
        ids = {30014, 30015, 30034, 30035, 30036, 30037, 30041, 30042, 30046, 48029, 30073, 30074}
        scripts.clear()
        images.clear()
        tags = set("EARTHFIRE_LOOP BELIEVER_DMG BELIEVER_DIE BELIEVER_FIND KNIFE_HIT KNIFE_STICK THROW_STONE BELIEVER_COMMAND BELIEVER_PRAY BELIEVER_ATK REPAIR_OBJECT DRGCANNON_MOVE_LOOP DRGCANNON_READY DRGCANNON_BREAK DRGCANNON_SHOOT COWCANNON_READY COWCANNON_SHOOT LASERCANNON_SHOOT LASERCANNON_READY FLAMETHROWER_FIRE FLAMETHROWER_LOOP".split())
        for entry in registry(pvf, "monster/monster.lst"):
            if entry["path"].lower().startswith(("monster/vehicle/", "monster/zealot/")) or entry["id"] in (250,252,602,603):
                visit(entry["path"])
        for name in ("CannonBallAngle", "CannonBallDirect", "EF_Fire", "EF_Hikari", "BATIDestroy",
                     "BATIDamage", "CATADestroy", "LCATADestroy", "FCATADestroy", "FlameThrower", "ani/FireSmoke"):
            visit("monster/vehicle/particle/" + name + (".ani" if "/" in name else ".ptl"))
        visit("monster/zealot/particle/dagger.ptl")
        for name in ("dustmove", "waterbubblemove", "snowmove"):
            visit(f"common/commoneffect/particle/{name}.ptl")
        visit("passiveobject/common/particle/firemissileparticlefloor.ptl")
        visit("common/hiteffect/particle/firehitparticle.ptl")
        visit("common/hiteffect/particle/firehitparticlelight.ptl")
    elif mechanisms:
        # 6360E0 和 539A70 使用当前国服字符串包，不把脚本引用键绘制到界面。
        from character_resources import build
        build(client, root, images=set(), manifest_name="dungeon-fairy-text.json",
              string_tables=["passiveobject.txt"])
        ids = {240, 818, 1015, 8496, 1026, 30095, 30082, 30083, 48023, 48025, 1048, 42001, 40001, 30021, *range(1036,1048)}
        ids.update(i + size for i in range(2000, 2700, 100) for size in (0,1,2,10,11,12))
        scripts.clear()
        images.clear()
        visit("monster/ghoul/particle/ghoulthrowerskull.ptl")
        for file in ("DragonHeadEnergyBall", "DragonHeadEnergyBallVertical", "FlameThrower", "FlameThrowerVertical"):
            visit(f"passiveobject/mapobject/trap/particle/{file}.ptl")
        for file in ("FastThrowStone", "IceMissile", "FireMissile", "AimingBomb"):
            visit(f"passiveobject/mapobject/trap/goblinbunker/particle/{file}.ptl")
        tags = set("TINGKERBELL_FLOAT_LOOP TINGKERBELL_HP_ABSORB TINGKERBELL_MP_ABSORB TINGKERBELL_ALL_ABSORB FOUNTAIN_FLOW_LOOP BUNKER_BREAK BUNKER_OPEN BUNKER_HIT GBN_FRIGHT HIT_BELL BREAK_BELL".split())
    else:
        # 地图清单已沿 [passive object] 解析到 OBJ，但只收集初始外观。
        # 让这些对象与特殊行一起经过 visit，补齐后续动作和销毁粒子。
        map_scripts = json.loads((root / 'dungeon-maps-resources.json').read_bytes())['scripts']
        ids.update(i for i in actions if objects[i] in map_scripts)
    for path in (() if mechanisms or vehicles or tombstone or arena or monster_sources or eggs or devices or sealed or rooms else pvf.by_path):
        if path.endswith('.map'):
            for block in re.findall(rb'\[special passive object\](.*?)\[/special passive object\]',pvf.read(path),re.S):
                ids.update(actions.intersection(map(int, re.findall(rb'(?m)^\s*(\d+)\s+-?\d+\s+-?\d+\s+-?\d+\s+\d+\s+`\[', block))))
                ids.update(map(int,re.findall(rb'`\[trap\]`\s+(\d+)',block)))
        if path.endswith('.dgn'):
            for block in re.findall(rb'\[special passive object item\](.*?)\[/special passive object item\]',pvf.read(path),re.S):
                numbers = iter(map(int,re.findall(rb'-?\d+',block)))
                for _ in numbers:
                    next(numbers)
                    for _ in range(next(numbers)):
                        index = next(numbers)
                        next(numbers)
                        if index in items:
                            visit(items[index])
    for i in sorted(ids & objects.keys()):
        visit(objects[i])
    for path in root.glob('*.json'):
        # 入口增量包最后生成，基础清单不能反向依赖它。
        if path.name == 'dungeon-entry-resources.json':
            continue
        if sealed and path.name not in SEALED_SHARED and 'audio' not in path.name:
            continue
        if path.name != f'dungeon-{group}-resources.json':
            data = json.loads(path.read_bytes())
            if isinstance(data,dict):
                images.difference_update(data.get('image_candidates',{}))
                if (arena or sealed) and path.name != group + '-audio.json':
                    tags.difference_update(data.get('tags', {}))
    print(len(scripts),len(images),tags)
    if not audio_only and (images or not vehicles):
        # 保留已有的本地 NPK，清单仅挂载补齐普通行依赖后的新包。
        package = {'breakable': 'dungeon_breakable_v4', 'sealed': 'dungeon_sealed_v3',
                   'devices': 'dungeon_devices_{sha256}', 'starfish': 'dungeon_starfish_{sha256}'}
        collect_maps(client, root, images, scripts, group, refresh_manifest=group in package,
                     package_name=package.get(group), non_img_references=non_img_references)
    if not monster_sources and not rooms and (tags or not sealed):
        audio(client, root, False, breakables=tags, breakable_group=group, refresh_manifest=group in ('breakable', 'devices', 'sealed', 'starfish'))


if __name__ == '__main__':
    import sys
    collect("--mechanisms" in sys.argv, "--vehicles" in sys.argv, "--tombstone" in sys.argv,
            "--arena" in sys.argv, "--monster-sources" in sys.argv, "--eggs" in sys.argv,
            "--devices" in sys.argv, "--sealed" in sys.argv, "--rooms" in sys.argv,
            audio_only="--audio-only" in sys.argv)
