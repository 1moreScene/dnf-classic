"""校验客户端清单引用的素材。缺失、正文不一致及重复声明冲突均阻止发布。"""
from collections import Counter
import csv
import hashlib
import json
import posixpath
import re
import sys
import xml.etree.ElementTree as ET

from version_manifest import DEFAULT_MANIFEST, ROOT, sha256
from client_images import CLIENT, baseline, check_owners, rust_images, verify_images
from resource_inventory import DIALOG_FAMILY, DIALOG_FONT, DIALOG_PROFILE, FONT_NAMES, WARROOM_CAPTIONS

sys.path.insert(0, str(ROOT / "tests"))

# 旧安装目录可以逐个生成这些副本的补充图包，最终校验仍要求全部存在。
MAGE_IMAGES = ('mage', 'elementalist', 'summoner', 'battle-mage', 'witch')
DUNGEON_IMAGE_SUPPLEMENTS = ('dungeon-fortress', 'dungeon-charnak', 'dungeon-antberr', 'dungeon-gbl',
                              'dungeon-object-layers',
                              *MAGE_IMAGES)
# 这些清单在选角、战斗和界面入口直接加载。独立校验，不改变旧地图生成器的去重范围。
SKILL_GROUPS = ('priest_common', 'priest_awakening', 'crusader-blessings', 'priest-protection', 'priest_monk', 'crusader-attacks', 'priest_area', 'exorcist', 'gunner-skill', 'gunner-spitfire', 'at_spitfire', 'gunner-launcher', 'at_launcher', 'gunner-ranger-shot', 'at_ranger_dance', 'gunner_ranger_rapid', 'gunner-ranger-awakening', 'gunner-mechanic', 'at_mechanic', 'gunner-ranger-hawk', 'at_ranger_sonic', 'at_ranger', 'fighter-skill', 'nen-skill', 'striker-skill', 'grappler', 'brawler-skill')
EXTRA_IMAGES = (*SKILL_GROUPS, 'ghost', 'grappler-storm', 'passive-special', 'bloodcolumn', 'counted-gauge', 'pvp-90cn')
# 只复用进入房间时实际挂载的清单。其他场景的同名 IMG 不能代替这里的依赖。
DUNGEON_IMAGES = ('town', 'town-area', 'town-object', 'town-player', 'game-ui', 'ui', 'job',
                  'dungeon', 'dungeon-maps', 'dungeon-room-edges', 'dungeon-monsters', 'dungeon-monster-actions', 'dungeon-monster-objects',
                  'dungeon-monster-equipment', 'dungeon-sealed', 'dungeon-special-rooms',
                  'dungeon-death-actions', 'dungeon-vehicle', 'dungeon-summons', 'dungeon-breakable',
                  'dungeon-mechanism', 'dungeon-monster-sources', 'dungeon-starfish', 'dungeon-devices',
                  'dungeon-tombstone', 'dungeon-deaths', 'dungeon-underfoot', *DUNGEON_IMAGE_SUPPLEMENTS, 'dungeon-screaming-cave',
                  'dungeon-event', 'dungeon-noirpera-apc', 'equipment-buff', 'appendage',
                  'dungeon-monster-attacks', 'dungeon-monster-height', 'dungeon-zealot', 'dungeon-jungle', 'equipment-apc', 'mastery',
                  'illusion', 'hundredsword', 'reflectguard', 'asurawave')
DUNGEON_AUDIO = ('audio-resources', 'dungeon-audio', 'dungeon-maps-audio', 'monster-action-audio', 'noirpera-audio', 'noirpera-native-audio', 'mage-audio', 'elementalist-audio', 'summoner-audio', 'battle-mage-audio', 'naias-audio', 'underfoot-audio', 'fortress-audio', 'charnak-audio', 'antberr-audio', 'gbl-audio', 'vilmark-audio', 'screaming-cave-audio', 'spine-lotus-audio', 'appendage-audio')


DUNGEON_AUDIO += ('witch-audio', 'monster-apc-audio')


def check_audio(root, manifests, errors):
    """校验跨清单复用的声音正文，避免迁移时丢失提供样本的其他声音包。"""
    if not (root / 'audio.xml').is_file():
        return
    tags, samples, overrides = set(), set(), {}
    for manifest in manifests:
        tags.update(manifest['tags'])
        overrides.update(manifest.get('sample_overrides', {}))
        for package in manifest['packages']:
            for path in package['entries']:
                if path in samples:
                    errors.append(f'重复挂载 WAV {path}')
                samples.add(path)
        samples.update(row['path'].lower() for row in manifest['music'])
    # BE9AB0 只保留首次登记的 ID，安装检查与抽取共用同一份注册表。
    from audio_resources import registered_tags
    for tag, node in registered_tags((root / 'audio.xml').read_bytes()).items():
        if tag not in tags or 'FILE' not in node.attrib:
            continue
        path = node.attrib['FILE'].lower().replace('\\', '/')
        if overrides.get(path, path) not in samples:
            errors.append(f'{tag} 未挂载 {path}')


def reviewed_monster_gaps(pvf):
    """只识别同版原档已核对的声明文件、登记表或图包目录和引用值。"""
    baseline = json.loads(DEFAULT_MANIFEST.read_bytes())
    digest = next(row['sha256'] for row in baseline['files']
                  if row['source'] == 'client' and row['path'] == 'Script.pvf')
    # patch_scenes.verify_scope 逐项对比了目录和未修订的正文，怪物引用与原档相同。
    from reference_pvf import scene_revisions
    if hashlib.sha256(pvf.data).hexdigest() not in scene_revisions(digest):
        return set()
    evidence = ROOT / 'docs/pvf-script/evidence/monster-missing-assets.tsv'
    with evidence.open(encoding='utf-8', newline='') as stream:
        return {(row['声明文件'], row['原始目录'], row['引用值'])
                for row in csv.DictReader(stream, delimiter='\t')}


def report_monster_gaps(gaps):
    """逐项报告原始缺口，避免将未提供的资源计作已打包。"""
    if gaps:
        print(f'原版全登记表中有 {len(gaps)} 处缺失引用，未在地下城入口依赖中发现：')
        for owner, kind, value in sorted(gaps):
            print(f'  {owner} → {kind} 缺少 {value}')


def check_dungeon_dependencies(root, manifests, audio, errors, *, packaged=None):
    """从安装版 PVF 重新追踪地图音频和怪物动作，避免清单与抽取器同时漏项。"""
    from audit_death_actions import placements
    from reference_ani import parse
    from reference_pvf import Archive

    pvf = Archive.open(root / 'Script.pvf')
    # 共用已打开的 PVF 展开怪物死亡图集编号。下面的进图依赖仍只接受进图时挂载的组。
    if packaged is not None:
        for name, sites in rust_images(pvf).items():
            if name not in packaged:
                errors.append(f'{min(sites)} 未打包 IMG {name}')
    mounted = {row['path'].lower().replace('\\', '/') for data in manifests.values()
               for package in data['packages'] for row in package['entries']}
    if packaged is not None:
        # 入口 MAP 遍历不包含 APC KEY、销毁回调和临时换装。按当前 PVF 复核实际取图链。
        from battle_object_resources import dependencies
        required, sources = dependencies(pvf)
        for path in sorted(required - mounted):
            errors.append(f'地图与战斗物件缺少 IMG {path}')
        if sources != manifests['dungeon-object-layers'].get('scripts'):
            errors.append('物件引用脚本已变更，请核对后运行 tools/battle_object_resources.py')
    scripts = manifests['dungeon-entry']['scripts']
    tags = {name for data in audio for name in data['tags']}
    absent = {name for data in audio for name in data.get('missing_roots', ())}
    nodes = ET.fromstring((root / 'audio.xml').read_bytes())
    declared = Counter(node.attrib['ID'] for node in nodes)
    # 同客户端 unavailable_samples。空样本只认可原包缺项记录和唯一的叶子声明。
    unavailable = {node.attrib['ID'] for node in nodes
                   if node.tag in ('EFFECT', 'AMBIENT') and node.get('FILE')
                   and declared[node.attrib['ID']] == 1 and node.attrib['ID'] in absent}

    # MOB 和 ATK 没有写入原生回调直接启动的声组。旧包内部摘要一致也可能少了整个声组。
    from audio_resources import native_monster_tags, resolve
    requested = native_monster_tags()
    native = resolve((root / 'audio.xml').read_bytes(), requested.intersection(declared),
                     missing_children=set())
    for tag in sorted((set(native) | requested) - tags - unavailable):
        if tag in declared or tag not in absent:
            errors.append(f'怪物原生动作 未挂载 {tag}')

    def registry(folder):
        """读取本版 LST 的编号，保持 PVF 相对路径。"""
        raw = pvf.read(f'{folder}/{folder}.lst').decode('cp949')
        return {int(i): folder + '/' + path.lower().replace('\\', '/') for i, path in re.findall(
            r'(\d+)\s+\x60([^\x60]+)\x60', raw)}

    listed = registry('monster')
    owners = set()
    placed = set()
    for path in sorted(p for p in scripts if p.endswith('.map')):
        raw = pvf.read(path)
        for block in re.findall(rb'\[sound\](.*?)\[/sound\]', raw, re.S):
            for tag in re.findall(r'\x60([^\x60]+)\x60', block.decode('ascii')):
                if tag not in tags and (tag in declared or tag not in absent):
                    errors.append(f'{path} 未挂载 {tag}')
        for kind, number in placements(raw.decode('cp949', 'replace')):
            if kind == 'monster':
                owners.add(listed[number])
            else:
                placed.add(number)
    if not owners:
        errors.append('地下城入口清单缺少怪物来源地图')
        return set()
    for path in sorted(owners - scripts.keys()):
        errors.append(f'地下城入口清单缺少 {path}')
    objects = registry('passiveobject')
    # monster-objects 扫描全部 monster.lst，单独登记不等于有地图或召唤入口。
    # deaths 也读非入口 MOB 的尸块。先走实际使用者，避免共用动作漏检。
    active = {p for group, data in manifests.items() if group not in ('dungeon-monster-objects', 'dungeon-deaths')
              for p in data.get('scripts', {}) if isinstance(p, str)}
    other_monsters = {p for p in active if p.endswith('.mob')} - owners
    catalog = manifests['dungeon-monster-objects']['scripts']
    monsters = {p for p in catalog if p.endswith('.mob')}
    for path in sorted(set(listed.values()) - monsters):
        errors.append(f'怪物全表清单缺少 {path}')
    monsters.update(listed.values())
    # 投掷物从 MOB 重新查编号，不能依赖抽取器已经登记了被投掷的 OBJ 或其附层。
    for mob in sorted(monsters | owners | other_monsters):
        raw = pvf.read(mob)
        for tag in re.findall(rb'\x60\[throw sound\]\x60\s+\x60([^\x60]+)\x60', raw):
            if tag.decode('ascii') not in tags:
                errors.append(f'{mob} 未挂载 {tag.decode("ascii")}')
        for number in re.findall(rb'\x60\[passive object index\]\x60\s+(\d+)', raw):
            owners.add(objects[int(number)])

    visited = set()
    reviewed = reviewed_monster_gaps(pvf)
    gaps = set()
    candidates = {p for data in manifests.values() for p in data.get('image_candidates', {})}
    catalog_only = False

    def missing(path, kind, value, message):
        """入口、额外使用者、已在原包定位的图集和未核对的引用始终报错。"""
        key = (path, kind, str(value))
        if (catalog_only and path not in active and path in catalog and key in reviewed
                and not (kind == 'ImagePacks2' and value in candidates)):
            gaps.add(key)
        else:
            errors.append(f'{path} {message} {value}')

    def inspect(path, *, images_only=False, variation=None):
        """检查脚本相对引用。原始 PVF 不含的可选动画由构建工具单列。"""
        if (path, variation, False) in visited or (path, variation, images_only) in visited:
            return
        visited.add((path, variation, images_only))
        raw = pvf.read(path)
        if path.endswith('.ani'):
            for row in parse(raw, image_table_only=images_only)['image_paths']:
                image = row['text'].lower().replace('\\', '/')
                if variation is not None and '%d' in image:
                    image = image % (0, variation)[:image.count('%d')]
                if image and not image.startswith('sprite/'):
                    image = 'sprite/' + image
                if image and image not in mounted:
                    missing(path, 'ImagePacks2', image, '未打包')
            return
        # 附加对象的原路径由构造函数给出，独立验证受体 PTL 引用的每个 ANI。
        if path.endswith('.act') and b'[ICE APPENDAGE]' in raw.upper():
            for tag in ('AURA_ICE_SET', 'AURA_ICE_DMG'):
                if tag not in tags:
                    errors.append(f'{path} 未挂载 {tag}')
            for resource in ('animation/aura/iceauramaster.ani',
                             'particle/aura/iceauraminionsnowflake.ptl',
                             'particle/aura/iceauraminionsteam.ptl'):
                inspect('common/etc/' + resource)
        if path.endswith('.act') and b'[CAMOUFLAGE]' in raw.upper():
            for name in ('camouflage', 'decamouflage'):
                inspect('common/commoneffect/animation/' + name + '.ani')
        text = raw.decode('cp949', 'replace')
        if checking_objects:
            for block in re.findall(r'(?mis)^\[(?:sound(?: probability| category)?|hit wav|(?:attack|ambient|appear|damage|die) sound)\](.*?)(?=^\[|\Z)', text):
                for tag in set(re.findall(r'`([A-Z_0-9]+)`', block)):
                    if tag not in tags and tag not in unavailable and (tag in declared or tag not in absent):
                        errors.append(f'{path} 未挂载 {tag}')
        for command, block in re.findall(r'\[(CREATE PASSIVEOBJECT|SUMMON MONSTER)\](.*?)\[/\1\]',
                                         text, re.S | re.I):
            # 不使用资源收集器的脚本路径表，直接从创建参数和注册号重算闭包。
            summon = command.upper() == 'SUMMON MONSTER'
            table = listed if summon else objects
            match = re.search(r'\[INDEX\]\s*(\[RANDOM(?: SELECT)?\])?\s*([\d\s]+)', block, re.I)
            if not match or not match[2].strip():
                errors.append(f'{path} {command} 缺少编号')
                continue
            ids = list(map(int, match[2].split()))
            if (match[1] or '').upper() == '[RANDOM]':
                ids = range(min(ids), max(ids) + 1)
            for number in sorted(set(ids)):
                if number not in table:
                    if summon:
                        missing(path, 'monster.lst', number, '未登记 MOB')
                    else:
                        missing(path, 'passiveobject.lst', number, '未登记 OBJ')
                elif table[number] in pvf.by_path:
                    inspect(table[number], images_only=True)
        for name in re.findall(r'\x60([^\x60]+\.(?:ani|act|ptl|atk))\x60', text, re.I):
            child = posixpath.normpath(posixpath.join(posixpath.dirname(path), name.replace('\\', '/'))).lower()
            if child not in pvf.by_path:
                child = name.replace('\\', '/').lower()
            if child in pvf.by_path:
                inspect(child, images_only=images_only)

    # 494CA9、622838 与 pathgate_object 按 (0, variation) 展开通道附件。
    gates = {n for path in scripts if path.endswith('.dgn')
             for block in re.findall(rb'\[pathgate object\]((?:\s+-?\d+){10})', pvf.read(path))
             for n in map(int, block.split()) if n >= 0}
    checking_objects = True
    for number in sorted(placed):
        path = objects[number]
        if number not in gates:
            inspect(path, images_only=True)
            continue
        text = pvf.read(path).decode('cp949')
        names = re.findall(r'`([^`]*)`', re.search(r'\[string data\](.*?)\[/string data\]', text, re.S)[1])
        values = list(map(int, re.search(r'\[int data\](.*?)\[/int data\]', text, re.S)[1].split()))
        if len(values) != 2 * len(names):
            errors.append(f'{path} 通道参数不完整')
            continue
        for name, variant in zip(names, values[1::2], strict=True):
            if name.lower().endswith('.ani'):
                child = posixpath.normpath(posixpath.join(posixpath.dirname(path), name.replace('\\', '/'))).lower()
                inspect(child, variation=None if variant == -1 else variant)
    checking_objects = False
    for path in sorted(owners):
        inspect(path)
    # 额外动作可能含本版不执行的帧指令，资源校验只需完整读取路径表。
    for path in sorted(other_monsters):
        inspect(path, images_only=True)
    catalog_only = True
    for path in sorted(monsters - owners - other_monsters):
        inspect(path, images_only=True)
    return gaps


def verify(root, *, windows=False, embedded=None, missing_fonts=frozenset(), include_sound_packages=False):
    """按安装目录内的相对路径校验，返回外部图包。发行暂存还需要本次核验的声音包。"""
    root = root.resolve()
    if not missing_fonts <= FONT_NAMES.keys():
        raise ValueError('只允许重建时报告两份外部字体缺失')
    expected = {}
    audio = []
    images = {}
    errors = []

    def register(owner, row):
        """合并跨清单的相同引用，不允许同一路径依赖两份不同的正文。"""
        path = row.get('output') or row['path']
        if not (root / path).resolve().is_relative_to(root):
            raise ValueError(f'{owner}: {path}')
        digest = row['sha256']
        old, previous = expected.setdefault(path, (digest, owner))
        if old != digest:
            errors.append(f'{path} 摘要冲突 {previous} / {owner}')

    required = {'town-disguise-resources.json', 'town-disguise-audio.json', 'ui-font.json', 'monster-hit-audio.json', 'dungeon-entry-audio.json', 'dungeon-entry-resources.json',
                'Script.pvf', 'ChannelScript.pvf', 'native/ui-numbered-override.str'}
    # 清单与它的所有 NPK 一起漏拷时，枚举安装目录找不到这组依赖。
    image_table = baseline()
    check_owners(image_table)
    required.update(row.owner for row in image_table if row.mode != '内嵌')
    image_packages = {row.package for row in image_table if row.mode != '内嵌'}
    required.update(f'{name}-resources.json' for name in DUNGEON_IMAGES)
    required.update(f'{name}-resources.json' for name in EXTRA_IMAGES)
    required.update(('class-change-video-resources.json', 'class-change-videos.json', 'class-change-video-audio.json'))
    required.update(f'{name}-audio.json' for name in SKILL_GROUPS)
    required.add('gunner-mechanic-spirit-audio.json')
    required.add('emoticon-audio.json')
    required.update(f'{name}.json' for name in DUNGEON_AUDIO)
    # 所有客户端的战场都读取同一份 MSungPRC-Xbold，保留 windows 参数供既有工具调用。
    required.update((DIALOG_PROFILE, WARROOM_CAPTIONS))
    captions = root / WARROOM_CAPTIONS
    if captions.is_file():
        try:
            if not captions.read_text(encoding='utf-8-sig').strip():
                errors.append(f'空词条表 {WARROOM_CAPTIONS}')
        except UnicodeDecodeError:
            errors.append(f'战场词条需要 UTF-8 {WARROOM_CAPTIONS}')
    for name in sorted(required):
        if not (root / name).is_file():
            errors.append(f'缺少 {name}')
    for file in sorted(root.glob('*.json')):
        data = json.loads(file.read_bytes())
        if file.name == DIALOG_PROFILE:
            # 与 Assets::title_face 及 PictureFont::load 一致，字面、字号缺失时阻止发布。
            if (not isinstance(data, dict) or data.get('path') != DIALOG_FONT
                    or data.get('family') != DIALOG_FAMILY or data.get('face_index') != 0
                    or type(data.get('height')) is not int or data['height'] <= 0
                    or 'output' in data or not isinstance(data.get('sha256'), str)):
                errors.append(f'{DIALOG_PROFILE} 未正确登记 {DIALOG_FONT}')
            else:
                register(file.name, data)
            continue
        if not isinstance(data, dict):
            continue
        group = file.name.removesuffix('-resources.json')
        if group in (*DUNGEON_IMAGES, 'dungeon-entry'):
            images[group] = data
        if 'database' in data:
            audio.append(data)
        for key in ('packages', 'files', 'music', 'faces', 'fonts'):
            for row in data.get(key, []):
                register(file.name, row)
        for key in ('database', 'native_strings'):
            if key in data:
                register(file.name, data[key])
    for name, (digest, owner) in sorted(expected.items()):
        path = root / name
        if name in missing_fonts and FONT_NAMES[name] == owner and not path.exists():
            continue
        if not path.is_file():
            errors.append(f'{owner} 缺少 {name}')
        elif name not in image_packages and sha256(path) != digest:
            errors.append(f'{owner} 摘要不一致 {name}')
    check_audio(root, audio, errors)
    from monster_apc_resources import validate as validate_monster_apc
    validate_monster_apc(root, errors)
    if errors:
        raise ValueError('\n'.join(errors))
    # 图包的整包摘要、目录和逐条正文用相同的文件快照检查。
    rows = verify_images(root, embedded=root == CLIENT.resolve() if embedded is None else embedded,
                         expected=image_table)
    packaged = {row.path for row in rows if row.mode != '内嵌'}
    report_monster_gaps(check_dungeon_dependencies(root, images, audio, errors, packaged=packaged))
    if errors:
        raise ValueError('\n'.join(errors))
    print(f'已核验 {len(expected.keys() - missing_fonts)} 份客户端素材，{len(image_packages)} 个图包，'
          f'{len(packaged)} 个 IMG 路径')
    if include_sound_packages:
        return image_packages | {pack['path'] for manifest in audio for pack in manifest['packages']}
    return image_packages


if __name__ == '__main__':
    verify(ROOT / 'dnf-client', windows=sys.platform == 'win32')
