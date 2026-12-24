"""校验客户端清单引用的素材。缺失、正文不一致及重复声明冲突均阻止发布。"""
import json
import posixpath
import re
import sys
import xml.etree.ElementTree as ET

from version_manifest import ROOT, sha256

sys.path.insert(0, str(ROOT / "tests"))

# 只复用进入房间时实际挂载的清单。其他场景的同名 IMG 不能代替这里的依赖。
DUNGEON_IMAGES = ('town', 'town-area', 'town-object', 'town-player', 'game-ui', 'ui', 'job',
                  'dungeon', 'dungeon-maps', 'dungeon-monsters', 'dungeon-monster-actions', 'dungeon-monster-objects',
                  'dungeon-monster-equipment', 'dungeon-sealed', 'dungeon-special-rooms',
                  'dungeon-death-actions', 'dungeon-vehicle', 'dungeon-summons', 'dungeon-breakable',
                  'dungeon-underfoot', 'dungeon-event', 'dungeon-noirpera-apc', 'equipment-buff', 'appendage',
                  'dungeon-monster-attacks', 'dungeon-monster-height', 'equipment-apc', 'mastery',
                  'illusion', 'hundredsword', 'reflectguard')
DUNGEON_AUDIO = ('audio-resources', 'dungeon-audio', 'dungeon-maps-audio', 'monster-action-audio', 'noirpera-audio', 'noirpera-native-audio', 'naias-audio', 'underfoot-audio', 'appendage-audio')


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


def check_dungeon_dependencies(root, manifests, audio, errors):
    """从安装版 PVF 重新追踪地图音频和怪物动作，避免清单与抽取器同时漏项。"""
    from reference_ani import parse
    from reference_pvf import Archive

    pvf = Archive.open(root / 'Script.pvf')
    mounted = {row['path'].lower().replace('\\', '/') for data in manifests.values()
               for package in data['packages'] for row in package['entries']}
    scripts = manifests['dungeon-entry']['scripts']
    tags = {name for data in audio for name in data['tags']}
    absent = {name for data in audio for name in data.get('missing_roots', ())}
    declared = {node.attrib['ID'] for node in ET.fromstring((root / 'audio.xml').read_bytes())}

    def registry(folder):
        """读取本版 LST 的编号，保持 PVF 相对路径。"""
        raw = pvf.read(f'{folder}/{folder}.lst').decode('cp949')
        return {int(i): folder + '/' + path.lower().replace('\\', '/') for i, path in re.findall(
            r'(\d+)\s+\x60([^\x60]+)\x60', raw)}

    listed = registry('monster')
    owners = set()
    for path in sorted(p for p in scripts if p.endswith('.map')):
        raw = pvf.read(path)
        for block in re.findall(rb'\[sound\](.*?)\[/sound\]', raw, re.S):
            for tag in re.findall(r'\x60([^\x60]+)\x60', block.decode('ascii')):
                if tag not in tags and (tag in declared or tag not in absent):
                    errors.append(f'{path} 未挂载 {tag}')
        for _, block in re.findall(rb'\[(monster(?: condition)?)\](.*?)\[/\1\]', raw, re.S):
            for number in re.findall(rb'(-?\d+)\s+(?:-?\d+\s+){7}\x60\[(?:fixed|ratio|half)\]\x60', block):
                owners.add(listed[int(number)])
    if not owners:
        errors.append('地下城入口清单缺少怪物来源地图')
        return
    for path in sorted(owners - scripts.keys()):
        errors.append(f'地下城入口清单缺少 {path}')
    objects = registry('passiveobject')
    # 投掷物从 MOB 重新查编号，不能依赖抽取器已经登记了被投掷的 OBJ 或其附层。
    monsters = {p for data in manifests.values() for p in data.get('scripts', {})
                if isinstance(p, str) and p.endswith('.mob')}
    for mob in sorted(monsters | owners):
        raw = pvf.read(mob)
        for tag in re.findall(rb'\x60\[throw sound\]\x60\s+\x60([^\x60]+)\x60', raw):
            if tag.decode('ascii') not in tags:
                errors.append(f'{mob} 未挂载 {tag.decode("ascii")}')
        for number in re.findall(rb'\x60\[passive object index\]\x60\s+(\d+)', raw):
            owners.add(objects[int(number)])

    visited = set()

    def inspect(path, *, images_only=False):
        """检查脚本相对引用。原始 PVF 不含的可选动画由构建工具单列。"""
        if path in visited:
            return
        visited.add(path)
        raw = pvf.read(path)
        if path.endswith('.ani'):
            for row in parse(raw, image_table_only=images_only)['image_paths']:
                image = row['text'].lower().replace('\\', '/')
                if image and not image.startswith('sprite/'):
                    image = 'sprite/' + image
                if image and image not in mounted:
                    errors.append(f'{path} 未打包 {image}')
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
        for block in re.findall(r'\[CREATE PASSIVEOBJECT\](.*?)\[/CREATE PASSIVEOBJECT\]', text, re.S | re.I):
            # 不使用资源收集器的脚本路径表，直接从创建参数和注册号重算闭包。
            match = re.search(r'\[INDEX\]\s*(\[RANDOM(?: SELECT)?\])?\s*([\d\s]+)', block, re.I)
            if not match:
                errors.append(f'{path} 缺少物件编号')
                continue
            ids = list(map(int, match[2].split()))
            if (match[1] or '').upper() == '[RANDOM]':
                ids = range(min(ids), max(ids) + 1)
            for number in ids:
                if number not in objects:
                    errors.append(f'{path} 未登记 OBJ {number}')
                elif objects[number] in pvf.by_path:
                    inspect(objects[number], images_only=True)
        for name in re.findall(r'\x60([^\x60]+\.(?:ani|act|ptl))\x60', text, re.I):
            child = posixpath.normpath(posixpath.join(posixpath.dirname(path), name.replace('\\', '/'))).lower()
            if child in pvf.by_path:
                inspect(child, images_only=images_only)

    for path in sorted(owners):
        inspect(path)
    # 额外动作可能含本版不执行的帧指令，资源校验只需完整读取路径表。
    for path in sorted(monsters - owners):
        inspect(path, images_only=True)


def verify(root, *, windows=False):
    """按安装目录内的相对路径校验，不访问旧电脑路径或原版来源。"""
    root = root.resolve()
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

    required = {'ui-font.json', 'dungeon-entry-audio.json', 'dungeon-entry-resources.json',
                'Script.pvf', 'ChannelScript.pvf', 'native/ui-numbered-override.str'}
    required.update(f'{name}-resources.json' for name in DUNGEON_IMAGES)
    required.update(f'{name}.json' for name in DUNGEON_AUDIO)
    if windows:
        required.add('npc-dialog-font.json')
    for name in sorted(required):
        if not (root / name).is_file():
            errors.append(f'缺少 {name}')
    for file in sorted(root.glob('*.json')):
        data = json.loads(file.read_bytes())
        if not isinstance(data, dict):
            continue
        if file.name == 'npc-dialog-font.json':
            if windows:
                register(file.name, data)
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
        if not path.is_file():
            errors.append(f'{owner} 缺少 {name}')
        elif sha256(path) != digest:
            errors.append(f'{owner} 摘要不一致 {name}')
    check_audio(root, audio, errors)
    if not errors:
        check_dungeon_dependencies(root, images, audio, errors)
    if errors:
        raise ValueError('\n'.join(errors))
    print(f'已核验 {len(expected)} 份客户端素材')


if __name__ == '__main__':
    verify(ROOT / 'dnf-client', windows=sys.platform == 'win32')
