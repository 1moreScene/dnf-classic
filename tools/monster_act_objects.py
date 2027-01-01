"""沿 monster.lst 全部登记模板的动作与原生入口 追踪发射物、粒子及附层。"""
import json
import re
from collections import defaultdict

from audit_death_actions import registry, relative
from dungeon_resources import collect_maps, npk, read_index
from town_area_resources import Archive, ROOT, load_sources, parse, sha
from verify_client_resources import DUNGEON_IMAGES


def zepplin_sources(objects):
    """836490、836540 发射弹体，604FA0、6CB520 和 8376E0 在退场时消费另外的动画及粒子。"""
    yield from (objects[n] for n in (30018, 30019, 30020))
    for name in ('bullet', 'bomb', 'zepplindestroyfly', 'zepplindestroydrop',
                 'zepplinexdestroyfly', 'zepplinexdestroydrop'):
        yield f'monster/zepplin/particle/{name}.ptl'
    for name in ('bulletblast', 'bulletsmoke', 'bulletsmoker', 'bulletsmokel'):
        yield f'passiveobject/monster/zepplin/ani/{name}.ani'


def dependencies(pvf, sources=()):
    """从来源 MOB 递归追踪所有动作、换招、物件附层和召唤。"""
    objects = registry(pvf, 'passiveobject')
    monsters = registry(pvf, 'monster')
    # 7F95F0、7F9C50、7F9B90、7FB6C0、7FB7C0 和 6B9EB0。气泡命中动画来自 OBJ 的字符串表。
    todo_doll = [objects[n] for n in (30025, 30056, 30069, 48010, 48013, 48014)]
    todo_doll.extend(['passiveobject/common/particle/stonebubble.ptl',
                      'common/commoneffect/particle/attackpowerup.ptl'])
    todo_doll.extend(f'passiveobject/common/animation/forcefield/{name}.ani'
                     for name in ('dirt', 'blast', 'chargecircle', 'field'))
    # 800373、8511B5 和 6047F0 从构造器取对象及 PTL，MOB 不含对应 ACT。
    todo = [objects[n] for n in (30065, 30077, 30078, 30079, 30301, 30302, 30303, 30304, 30305, 48012, 48029)]
    todo.extend(todo_doll)
    # 城主宫殿的隐式物件和附层来自 808540、809610、7FD480、817770、69B7A0 和 62D4B0。
    todo.extend(objects[n] for n in (23008, 23016, 30071, 30072, 46003))
    todo.extend(('monster/characterstatue/particle/brokenparts.ptl',
                 'character/mage/particle/launchjol.ptl',
                 'monster/lordoflight/lol/die.ani',
                 'monster/lordoflight/lol/guardeffect.ani',
                 'monster/lordoflight/lolparticle/diearmorparticle.ptl',
                 'monster/lordoflight/lolparticle/diehikari.ptl',
                 'common/commoneffect/animation/concentrationeffect.ani',
                 'passiveobject/mapobject/trap/particle/light.ptl'))
    # 7FE5BD、7FE685、7FEB84、7FDE53 和 62395D 的直接引用。
    todo.append(objects[267])
    todo.extend(('monster/draconian/dlani/ef_hallucination1.ani',
                 'monster/draconian/dlani/ef_hallucination2.ani',
                 'monster/draconian/passiveobject/guardeffect.ani',
                 'character/swordman/effect/animation/guard/spark.ani',
                 'passiveobject/mapobject/trap/animation/cageback.ani',
                 'passiveobject/mapobject/trap/particle/cage.ptl',
                 'passiveobject/mapobject/trap/particle/cagedestroy.ptl'))
    # 8039F0、807910、8079A0、80734B 和 806377 的原生投射物、爆炸及碎片。
    todo.extend(objects[n] for n in (30002, 30009, 30022, 30027, 30045, 30055))
    todo.extend('monster/new_golem/particle/' + part + '.ptl' for part in
                ('brgolembullet', 'stonelaser', 'claypiece', 'bronzepiece', 'greatestonepiece', 'bigstonepiece',
                 'platanystonepiece', 'stgolemfire', 'stgolemhikari'))
    todo.extend(('monster/golem/particle/stgolembullet.ptl', 'monster/golem/particle/stonelaser.ptl'))
    # 7DA110、7EA3B0、7F2EA0、804D00、806BC0、81BF50、839C10、847A60、852260。
    # 派生虚表直接装载，落地、预警结束和爆炸创建的子物件也必须进入资源闭包。
    todo.extend(objects[n] for n in (340, 343, 1025, 1029, 30028, 30029, 30003, 30023, 30024, 30026, 30043, 30044, 30059,
                                      30068, 30070, 30100, 30200, 30391, 30401, 30402, 40002, 48043, 8541))
    # 7B2C6B、7B2DD5、7B2F66、7B30D0 在换位前后创建同一原版动画。
    todo.append("monster/thief/commonani/changeeffect.ani")
    # 878FB0、879643 在变犬、移动和还原时直接装入。
    todo.extend(("monster/thief/hakudoanimation/warpcloud.ani", "monster/thief/hakudoanimation/dogmove.ani"))
    # 82BB4F 的吞灵者死亡动画独立于 MOB 动作表。
    todo.append('monster/spirit/souleteranimation/die.ani')
    # 514941…514A51 为脚本霸体创建五份独立动画，IMG 仍通过 ANI 追踪。
    todo.extend('common/commoneffect/animation/newsuperarmor' + suffix + '.ani'
                for suffix in ('large', 'small', 'smalleff', 'smallback', 'smalleffback'))
    # 7EE5B9…7EE754 六组跟随粒子。7ED603 排除中心方向，7ED674 创建 30545。
    # 509C30 的投掷声明另指向球体和定点激光，后者和 30301 共用 ETC 光束。
    todo.extend(objects[n] for n in (30544, 30545, 30546))
    todo.extend('monster/nugol/particle/' + name + '.ptl' for name in (
        'bug-move-kemuri', 'bug-move-stone1', 'bug-move-stone2',
        'bug-twist-kaze11', 'bug-twist-kaze12', 'bug-twist-kaze13'))
    todo.extend(f'monster/nugol/particle/needle{i}.ptl' for i in range(1, 10) if i != 5)
    # CNNugolBall 的 6CC71B 在派生构造中安装飞行粒子。
    todo.append('passiveobject/monster/nugol/animation/bug-growl-ball1.ptl')
    # CNDrake 在 7E2CDD、7E313C、7E4819、7E3472 创建。30511 落地另读 30548。
    todo.extend(objects[n] for n in (30395, 30396, 30511, 30512, 30548))
    todo.extend(monsters[n] for n in (1010, 1011))
    todo.extend(('passiveobject/common/animation/magictargetwarningterrible.ani',
                 'monster/drake/animation_sacrificeofdrake/die.ani',
                 'passiveobject/monster/drake/animation/ground.ani'))
    # 7E5061…7E5246、7E4764、6C7E9F、6C80D8、6C8111。
    todo.extend('monster/drake/particle/' + name + '.ptl' for name in (
        'mouthsmog', 'firebreathfloor', 'dragonfirebreathfloor', 'dragonfirebreathkemuri',
        'breath', 'nosesmog', 'chain'))
    todo.extend('passiveobject/monster/drake/particle/' + name + '.ptl' for name in (
        'returnoriginpos', 'rocks', 'dust'))
    # 605985 为每枚导弹创建独立的图形粒子。
    todo.append('passiveobject/monster/spider/particle/bossmissilesmog.ptl')
    for root, names in (
        ('monster/dingo_humpri', ('minecenter', 'mineleft', 'mineright', 'minelongleft', 'minelongright')),
        ('monster/hunter', ('hunterspittle',)), ('monster/new_golem', ('stoneblade',)),
        ('monster/spider', ('bossmissile1', 'bossmissile3')),
        ('monster/skeleton', ('rollingboneup', 'rollingbonedown')),
        ('passiveobject/common', ('missilegerocenter', 'missilegeroleft', 'missilegeroright')),
    ):
        todo.extend(f'{root}/particle/{name}.ptl' for name in names)
    todo.extend('monster/tau/tangasanimation/' + name + '.ani' for name in (
        'ef_earthquake', 'ef_earthquakestrong', 'tangasaxeafterimage'))
    for name in ('hyde', 'szak', 'zakasiya', 'culad'):
        todo.append(f'monster/skeleton/animation_{name}skeleton/effect_burrowup.ani')
        todo.extend(f'monster/skeleton/animation_{name}skeleton/effect_summonbone{part}.ani'
                    for part in ('floor', 'loop'))
    # 87DDC3…87DDD8 的四个 CNSpirit 不在封印石的 MOB 表内。
    todo.extend(monsters[i] for i in range(600, 604))
    # 81FB33 至 81FC60 的落石增援由罗特斯直接构造。
    todo.extend(monsters[i] for i in (250, 252, 253))
    todo.extend(('monster/goblin/particle/suriken.ptl', 'monster/goblin/particle/aimingbomb.ptl',
                 'passiveobject/common/particle/redrock.ptl'))
    todo.extend('passiveobject/monster/evileye/particle/' + name + '.ptl' for name in (
        'missilegerocenter', 'missilegerocenterleft', 'missilegerocenterright',
        'missilegeroleft', 'missilegeroright', 'vib_rock', 'vib_dust'))
    # 624030 的 CNChandelierWithAction 由普通 MAP 以外的场景复用。
    todo.extend(objects[n] for n in (8566, 8567, 8573))
    # 837B58 投出 30004，眼球及其派生爆炸的主体、附层和命中资料由两个 OBJ 分别声明。
    todo.extend(objects[n] for n in (30004, 30005))
    todo.extend(zepplin_sources(objects))
    # 地图外的召唤物、原生类、无攻击表的对象也必须按自身声明追踪。
    todo.extend(sorted(set(monsters.values())))
    todo.extend(sorted(set(sources)))
    return script_dependencies(pvf, todo, objects, monsters)


def script_dependencies(pvf, sources, objects, monsters, *, include_mob_throws=False):
    """从指定入口展开 OBJ、ACT、附层、粒子和召唤链，按脚本路径去重。"""
    todo = list(sources)
    images, scripts, missing = defaultdict(set), {}, set()

    def registered(owner, kind, index):
        """保留原声明处的无效编号，不用相邻编号或同名脚本填充。"""
        path = (monsters if kind == 'monster' else objects).get(index)
        if path is None:
            missing.add((owner, kind + '.lst', str(index)))
        else:
            todo.append(path)

    while todo:
        owner = todo.pop()
        if owner in scripts:
            continue
        if owner not in pvf.by_path:
            missing.add((owner, "PVF", owner))
            continue
        raw = pvf.read(owner)
        scripts[owner] = sha(raw)
        if owner.endswith('.ani'):
            # 收集路径表不执行未使用的附加动作帧，例如含 GRAPHIC EFFECT 6 的 Scream。
            for field in parse(raw, image_table_only=True)['image_paths']:
                name = field['text'].lower().replace('\\', '/')
                if name:
                    images['sprite/' + name.removeprefix('sprite/')].add(owner)
            continue
        text = raw.decode('cp949', 'replace')
        for name in re.findall(r'`([^`]+\.(?:act|ptl|ani|atk|img))`', text, re.I):
            if name.lower().endswith('.img'):
                images['sprite/' + name.lower().replace('\\', '/').removeprefix('sprite/')].add(owner)
            else:
                path = relative(owner, name)
                root_path = name.lower().replace(chr(92), '/')
                if path in pvf.by_path:
                    todo.append(path)
                elif root_path in pvf.by_path:
                    todo.append(root_path)
                else:
                    missing.add((owner, 'PVF', path))
        # MOB 的投掷表单独登记 OBJ。PTL 文件仅描述轨迹，不能据此推导攻击资料和落地动作。
        if include_mob_throws and owner.endswith('.mob'):
            for block in re.findall(r'\[throw attack\](.*?)\[/throw attack\]', text, re.S | re.I):
                for n in re.findall(r'`\[passive object index\]`\s*(\d+)', block, re.I):
                    registered(owner, 'passiveobject', int(n))
        # 4FAB70 进入战斗后读取独立 MOB，待机和攻击的 ANI 不一定来自地图摆放表。
        for command, body in re.findall(r'\[(CREATE PASSIVEOBJECT|SUMMON MONSTER)\](.*?)\[/\1\]',
                                        text, re.S | re.I):
            kind = 'monster' if command.upper() == 'SUMMON MONSTER' else 'passiveobject'
            # AF506A 的区间和列表沿用全部可能依赖，收集过程不抽取随机数。
            bounds = re.search(r'\[INDEX\]\s*\[RANDOM\]\s*(\d+)\s+(\d+)', body, re.I)
            if bounds:
                lo, hi = sorted(map(int, bounds.groups()))
                for n in range(lo, hi + 1):
                    registered(owner, kind, n)
                continue
            indices = re.search(r'\[INDEX\]\s*(?:\[RANDOM SELECT\]([\s\d]+)|([0-9]+))', body, re.I)
            if not indices:
                raise ValueError(f'{owner} 未解析物件编号')
            for n in (indices[1] or indices[2]).split():
                registered(owner, kind, int(n))
    return images, scripts, missing


def original_images(client):
    """逐份读取原客户端图集索引，区分原包缺失与本地漏包。"""
    key = npk.filename_key(ROOT / 'raw-exe/DNF.exe')
    for pack in (client / 'ImagePacks2').iterdir():
        if pack.suffix.lower() == '.npk':
            with pack.open('rb') as stream:
                for entry in read_index(stream, pack.stat().st_size, key):
                    yield npk.normalize(entry['path'])


def inventory(client, sources=()):
    """只排除在原 PVF、列表或全部原始 NPK 中缺失的项，装包仍检查每个可用图集。"""
    images, scripts, missing = dependencies(Archive.open(client / 'Script.pvf'), sources)
    absent = set(images).difference(original_images(client))
    for path in absent:
        missing.update((owner, 'ImagePacks2', path) for owner in images[path])
    return set(images) - absent, scripts, missing


def missing_table(missing):
    """列出列表和图集缺口，PVF 路径与行号另由 audit_monster_references 复查。"""
    rows = ['原始目录\t引用值\t声明文件']
    for owner, kind, value in sorted(missing, key=lambda row: (row[1], row[2], row[0])):
        if kind != 'PVF':
            rows.append(f'{kind}\t{value}\t{owner}')
    return '\n'.join(rows) + '\n'


def collect(refresh_manifest=False):
    """以完整登记表和其他独立包的额外来源收集，资源清单不参与战斗。"""
    client = load_sources()['client']
    root = ROOT / 'dnf-client'
    sources = set()
    for name in DUNGEON_IMAGES:
        manifest = root / f'{name}-resources.json'
        if name != 'dungeon-monster-objects' and manifest.exists():
            sources.update(path for path in json.loads(manifest.read_bytes()).get('scripts', {})
                           if isinstance(path, str) and path.endswith('.mob'))
    images, scripts, missing = inventory(client, sources)
    for owner, kind, path in sorted(missing):
        print('原版缺少引用', owner, kind, path)
    for group in DUNGEON_IMAGES:
        if group != 'dungeon-monster-objects':
            images.difference_update(json.loads((root / f'{group}-resources.json').read_bytes())['image_candidates'])
    collect_maps(client, root, images, scripts, 'monster-objects', refresh_manifest,
                 package_name='dungeon_monster_objects_{sha256}')
    # 原生发射物的 ATK 只在本轮递归完成后齐备，单独更新物件也要同步命中声。
    from audio_resources import build as build_audio
    build_audio(client, root, False, monster_hits=True, refresh_manifest=refresh_manifest)
    monsters = sorted(path for path in scripts if path.endswith('.mob'))
    print(len(monsters), '份 MOB，', len(scripts), '份脚本，新增', len(images), '份图集')


if __name__ == '__main__':
    collect(refresh_manifest=True)
