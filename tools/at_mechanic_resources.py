"""从本机 Citris-60 原包收集机械之心的动画、PTL、技能图标及声音。"""
import argparse
import json
import re
import struct
from pathlib import Path
from tempfile import TemporaryDirectory

from common_skill_resources import (
    Archive, ROOT, animation_sound_tags, character_paths, hit_wav_tags, parse, registry, sha,
)
from dungeon_resources import audio, collect_maps
from exe_disasm import load_pe
from npk_img_probe import EXE_HASH
from pvf_paths import relative
from version_manifest import load_sources

GROUP = 'at_mechanic'
CHR = 'character/gunner/atgunner.chr'
# 只复用角色、战斗场景、技能栏与觉醒插图入口真正挂载的清单，不扫描废弃增量包。
BASE = ('gunner-skill', 'grappler-storm', 'dungeon-monster-objects', 'dungeon-monsters',
        'job', 'dungeon-death-actions', 'skill-cutscene', 'skill-quickslot')


def resources():
    """从原指令 push/mov 的立即地址解析资源常量，不从贴图或声音名称推断入口。"""
    data, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    if sha(data) != EXE_HASH:
        raise ValueError('意外的 DNF.exe 版本')

    def string(instruction):
        """核对单字节指令并沿立即数取得 UTF-16 字符串。"""
        start = offset(instruction)
        if data[start] not in (0x68, *range(0xb8, 0xc0)):
            raise ValueError(hex(instruction))
        pos = offset(struct.unpack_from('<I', data, start + 1)[0])
        return data[pos:pos + 520].decode('utf-16le', 'replace').split('\0')[0]

    # +2414 选出的语音、G-0 本体和子对象直接播放的效果。ANI 帧自带音见 collect。
    sounds = {string(va) for va in (
        0x711457, 0x71149F, 0x7114D9, 0x7179B3, 0x71A043, 0x708643, 0x708659,
        0x7188AB, 0x7188B6, 0x718A19, 0x718AF9, 0x718BD7,
        0x6FE16D, 0x668B3B, 0x668EC0, 0x66B1F1, 0x66BBD8,
    )}
    paths = {string(va).lower() for va in (0x668920, 0x72AF50, 0x6693D9, 0x44ED03)}
    for va in (0x5D33CF, 0x5D3411, 0x5D3C62):
        paths.update(string(va).lower() % n for n in range(1, 4))
    paths.update(relative(CHR, string(va)) for va in (0x713AC9, 0x713B0F))
    return paths, sounds, string


def collect(pvf):
    """从 CHR、OBJ、MOB、觉醒插图表和 EXE 直接资源入口追到实际 ANI、ATK 与 IMG。"""
    paths, sounds, string = resources()
    paths.update(character_paths(pvf, CHR, 'etc motion', (34, 62, 63)))
    obj = {r['id']: r['path'] for r in registry(pvf, 'passiveobject/passiveobject.lst')}
    mob = {r['id']: r['path'] for r in registry(pvf, 'monster/monster.lst')}
    skl = {r['id']: r['path'] for r in registry(pvf, 'skill/atgunnerskill.lst')}
    paths.update(obj[i] for i in (22269, 22271, 22272))
    paths.update(relative(obj[22269], string(va)) for va in (0x66B119, 0x66B177))
    paths.update(relative(obj[22272], string(0x66A3BF) % n) for n in range(1, 6))
    paths.update(relative(obj[22271], string(va)) for va in (0x66B6E7, 0x66B73F, 0x66B797))
    # 7114AD 的 60041 与 7D0EB8 选择的枪口。子弹和导弹只增加女枪实际使用的槽。
    paths.update((mob[60041], relative(mob[60041], string(0x7D0EB8))))
    for index, slot in ((22224, 0), (22225, 4)):
        block = pvf.read(obj[index]).split(b'[etc motion]')[1].split(b'[/etc motion]')[0]
        paths.add(relative(obj[index], re.findall(rb'`([^`]+)`', block)[slot].decode('ascii')))
    table = 'etc/ultimateskillcutscene.etc'
    for skill in (83, 96):
        pattern = rb'\[SKILL INDEX\]\s+5\s+' + str(skill).encode() + rb'\s+.*?\[ANI FILE\]\s+`([^`]+)`'
        paths.add(re.search(pattern, pvf.read(table), re.S)[1].decode('ascii').lower())
    skills = [skl[i] for i in (27, 28, 29, 42, 43, 46, 50, 59, 63, 79, 80, 81, 83, 91, 95, 96)]
    images = {'sprite/' + p.decode('ascii').lower() for path in skills
              for p in re.findall(rb'`([^`]+\.img)`', pvf.read(path), re.I)}
    pending = list(paths)
    while pending:
        owner = pending.pop()
        body = pvf.read(owner)
        if owner.endswith('.ani'):
            for row in parse(body)['image_paths']:
                image = row['text'].replace('\\', '/').lower()
                if image and '%' not in image:
                    images.add(image if image.startswith('sprite/') else 'sprite/' + image)
            continue
        for name in re.findall(rb'`([^`]+\.(?:ani|atk|act|ptl))`', body, re.I):
            child = relative(owner, name.decode('ascii'))
            if child not in paths:
                pending.append(child)
                paths.add(child)
    sounds.update(animation_sound_tags(pvf, (p for p in paths if p.endswith('.ani'))))
    sounds.update(hit_wav_tags(pvf, (p for p in paths if p.endswith('.atk'))))
    paths.update((*skills, CHR, table, obj[22224], obj[22225], 'data/skill/gunner.sd'))
    return images, sounds, {p: sha(pvf.read(p)) for p in sorted(paths)}


def prepare(client, output, check=False):
    """按增量合并多个原包，检查模式只在临时目录重建并逐字节核对。"""
    images, sounds, scripts = collect(Archive.open(output / 'Script.pvf'))
    if (images, sounds, scripts) != collect(Archive.open(client / 'Script.pvf')):
        raise ValueError('项目与来源 PVF 的女机械资源不同')
    for group in BASE:
        report = json.loads((output / f'{group}-resources.json').read_bytes())
        images.difference_update(e['path'].lower() for p in report['packages'] for e in p['entries'])
    # 22225 的 ETC 4 与男机械共用 TempesterAT 导弹。先装的一方提供正文，后装的一方复用。
    common = output / 'gunner-mechanic-resources.json'
    if common.exists():
        report = json.loads(common.read_bytes())
        images.difference_update(e['path'].lower() for p in report['packages'] for e in p['entries'])
    with TemporaryDirectory() as temp:
        root = Path(temp) if check else output
        (root / 'ImagePacks2').mkdir(exist_ok=True)
        collect_maps(client, root, images, scripts, package_name=GROUP, manifest_name=f'{GROUP}-resources.json')
        sound = audio(client, root, False, shared_root=output, breakables=sounds, breakable_group=GROUP)
        if sound.get('missing_roots') or sound.get('missing_children'):
            raise ValueError('原始音频资料缺失')
        if check:
            for path in root.rglob('*'):
                if path.is_file() and path.read_bytes() != (output / path.relative_to(root)).read_bytes():
                    raise ValueError(path)
    print(len(scripts), '份原始脚本', len(images), '份增量 IMG', len(sounds), '个声音标签')


def check_pair(client, installed):
    """在独立目录重放两套增量包从无到有的构建，比较实装的脚本、声音组与全部正文。"""
    from common_skill_resources import prepare_mechanics
    from reference_npk import filename_key, read_index

    key = filename_key(ROOT / 'raw-exe/DNF.exe')

    def loaded(root):
        """每个 IMG、WAV 和 Ogg 只允许挂载一次。跨组复用的 WAV 可归首次构建它的包。"""
        result = {}
        for group in ('gunner-mechanic', GROUP, 'gunner-mechanic-spirit'):
            kinds = ('audio',) if group == 'gunner-mechanic-spirit' else ('resources', 'audio')
            for kind in kinds:
                name = f'{group}-{kind}.json'
                report = json.loads((root / name).read_bytes())
                old = json.loads((installed / name).read_bytes())
                packages = report['packages']
                if kind == 'audio':
                    report.pop('packages')
                    old.pop('packages')
                if report != old:
                    raise ValueError(f'脚本、图包或声音组不符 {name}')
                for row in packages:
                    path = root / (row.get('output') or row['path'])
                    if sha(path.read_bytes()) != row['sha256']:
                        raise ValueError(f'NPK 摘要不符 {path}')
                    with path.open('rb') as stream:
                        for item in read_index(stream, path.stat().st_size, key):
                            label = item['path'].lower()
                            if label in result:
                                raise ValueError(f'重复挂载 {label}')
                            stream.seek(item['offset'])
                            result[label] = sha(stream.read(item['bytes']))
        return result

    # 只读项目已装的非机械资源，硬链接避免复制 PVF 与其他职业的包。新包均在临时目录中。
    with TemporaryDirectory(dir=installed.parent) as directory:
        output = Path(directory)
        (output / 'ImagePacks2').mkdir()
        (output / 'SoundPacks').mkdir()
        (output / 'Script.pvf').hardlink_to(installed / 'Script.pvf')
        for path in installed.glob('*.json'):
            if not path.name.startswith(('at_mechanic-', 'gunner-mechanic-')):
                (output / path.name).hardlink_to(path)
        for path in (installed / 'ImagePacks2').glob('*.npk'):
            if not path.name.startswith(('at_mechanic.', 'gunner_mechanic_')):
                (output / 'ImagePacks2' / path.name).hardlink_to(path)
        prepare_mechanics(client, output)
        rebuilt = loaded(output)
        if rebuilt != loaded(installed):
            raise ValueError('男女机械师从空目录重建的素材不同')
        print('男女机械师共用和独有正文', len(rebuilt), '项，其中 WAV',
              sum(k.endswith('.wav') for k in rebuilt), 'Ogg', sum(k.endswith('.ogg') for k in rebuilt))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument('--check', action='store_true')
    modes.add_argument('--check-pair', action='store_true')
    args = parser.parse_args()
    if args.check_pair:
        check_pair(load_sources()['client'], ROOT / 'dnf-client')
    else:
        prepare(load_sources()['client'], ROOT / 'dnf-client', args.check)
