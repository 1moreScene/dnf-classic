"""按 Citris-60 驱魔师物理、符咒、式神和精通的实际加载路径重包增量资源。"""
import argparse
import fcntl
import functools
import json
import os
import re
from pathlib import Path
from tempfile import TemporaryDirectory

from audio_resources import build as audio
from character_resources import ROOT, build, filename_key, load_sources, read_index, sha
from common_skill_resources import Archive, character_paths, parse, registry
from fighter_skill_resources import collect_paths, expand
from exorcist_magic_resources import declarations as magic

GROUP = 'exorcist'
CHR = 'character/priest/priest.chr'
MOTIONS = (4, 5, 6, 23, 24, 25, *range(29, 35), 45, 46, 47, 53, 54, 56, 57, 58)
ATTACKS = (3, 4, 20, 21, 22, 26, 27, 28, 39, 40, 41, 47, 48, 49, 50, 51, 52)
OBJECTS = (24010, 24011, *range(24013, 24022), 24027, 24028)
LOCK = ROOT / 'artifacts/priest-parallel.lock'


def declarations(pvf):
    """75B1F2、75B5F8、76C7F1、771E50 和物件工厂使用的原 CHR 额外槽及路径。"""
    paths = character_paths(pvf, CHR, 'etc motion', MOTIONS)
    paths.update(character_paths(pvf, CHR, 'etc attack info', ATTACKS))
    for phase in (1, 2):
        paths.update(character_paths(pvf, CHR, f'throw motion 2-{phase}', (0,)))
    table = {row['id']: row['path'] for row in registry(pvf, 'passiveobject/passiveobject.lst')}
    paths.update(table[i] for i in OBJECTS)
    paths.update(('character/priest/particle/throwweapon.ptl',
                  'passiveobject/character/priest/particle/baekho.ptl',
                  'passiveobject/character/priest/particle/baekhothundersmoke.ptl',
                  'passiveobject/character/priest/animation/baekhothundersend.ani'))
    # 直接登记的原生附层、粒子和声音尚未列在 CHR 中，不扫描其他职业或测试数据。
    src = ROOT / 'crates/game/src'
    modules = [src / 'jobs/priest/exorcist', src / 'jobs/priest/exorcist_mastery',
               src / 'passive_object/exorcist_field', src / 'jobs/priest/exorcist_magic',
               src / 'passive_object/exorcist_magic', src / 'passive_object/exorcist_weapon']
    spells, sounds = magic(pvf)
    paths.update(spells)
    sounds.update("""LIGH_OPEN LIGH_CIRCLE_01_LOOP LIGH_CIRCLE_02_LOOP LIGH_BURN_01 LIGH_BURN_02
                     THUNDER_STRIKE BECK_CHANGE BECK_CIRCLE_LOOP HYUN_JUMP HYUN_LOCK
                     HYUN_LOCK_LOOP HYUN_OUT HYUN_IN JAM_GET_01 JAM_GET_02 PR_CIRCLE WIND_SPIN
                     WIND_THROW AUPPER_SWING_2 STAR_ATK PR_STAR_THROW PR_STAR_THROW_FULL PR_STAR_ATK
                     STAR_THROW_MON""".split())
    for module in modules:
        for file in (module.with_suffix('.rs'), *sorted(module.rglob('*.rs'))):
            if file.name == 'tests.rs' or 'tests' in file.parts:
                continue
            body = file.read_text('utf8').split('#[cfg(test)]')[0]
            # include_str! 等工程路径不属于原音效，保留测试函数之后的正式代码。
            body = re.sub(r'env!\(\s*"[A-Z][A-Z0-9_]+"\s*\)', '', body)
            for name in re.findall(r'"([^"\n]+)"', body):
                path = name.lower()
                if '{' not in path and path.startswith(('character/', 'passiveobject/', 'common/')) and path.endswith(('.ani', '.ptl')):
                    paths.add(path)
                if re.fullmatch('[A-Z][A-Z0-9_]{3,}', name):
                    sounds.add(name)
    return expand(pvf, paths, table), sounds


def weapon_paths(pvf, target, output):
    """6B2C3E…6B2D44 只对投掷帧使用的装备动作核对原图，复用已经挂载的装备索引。"""
    groups = ('equipment-runtime', 'avatar-equipment-runtime', 'appearance-resources',
              'default-weapon-resources', 'character-resources', 'job-resources', 'town-player-resources')
    installed = set()
    for name in groups:
        for package in json.loads((output / (name + '.json')).read_bytes())['packages']:
            if (output / package['output']).is_file():
                installed.update((e if isinstance(e, str) else e['path']).lower() for e in package['entries'])

    @functools.cache
    def original(path):
        """核对同版目标 PVF，避免同一套 LAY、ANI 被多重装备层反复解码。"""
        raw = pvf.read(path)
        if raw != target.read(path):
            raise ValueError(f'投掷武器脚本不同于原客户端 {path}')
        return raw

    @functools.cache
    def image_template(path):
        """AD8030(4) 从第五帧取实际 IMG 路径，不硬填图像编号。"""
        ani = parse(original(path))
        index = ani['frames'][4]['image_path_index']
        if index is None or index < 0:
            raise ValueError(f'装备动作缺少武器帧 {path}')
        return ani['image_paths'][index]['text'].replace(chr(92), '/').lower()

    original('data/skill/priest.sd')
    images = set()
    equipment = layers = 0
    for declaration in registry(pvf, 'equipment/equipment.lst'):
        path = declaration['path']
        if not path.startswith('equipment/character/priest/weapon/'):
            continue
        equipment += 1
        text = re.sub(rb'//[^\n]*|/\*.*?\*/', b'', original(path), flags=re.S).lower()
        variation = re.search(rb'\[variation\]\s+(\d+)\s+(\d+)', text)
        entries = re.findall(rb'\[layer variation\]\s+-?\d+\s+`([^`]+)`\s+<include>\s+`([^`]+)`', text)
        if text.count(b'[layer variation]') != len(entries) or (entries and not variation):
            raise ValueError(f'装备图层解析失败 {path}')
        for folder, include in entries:
            layers += 1
            lay = original(include.decode().replace(chr(92), '/'))
            motions = re.search(rb'\[attack motion\]\s+`[^`]+`\s+`([^`]+)`', lay)
            motion = (motions[1] % folder).decode().replace(chr(92), '/').lower()
            image = image_template(path.rsplit('/', 1)[0] + '/' + motion)
            image %= tuple(map(int, variation.groups()))[:image.count('%')]
            images.add(image if image.startswith('sprite/') else 'sprite/' + image)
    print('巨旋风', equipment, 'EQU', layers, '装备层', image_template.cache_info().currsize,
          'ANI', len(images), 'IMG', len(images - installed), '缺少挂载')
    return images - installed


def check_index(out, manifest, group):
    """核实已安装包与清单，拒绝写入未在本组登记的路径。"""
    file = out / manifest
    packages = json.loads(file.read_bytes())['packages'] if file.exists() else []
    records = {}
    for row in packages:
        rel = row[group]
        if not Path(rel).name.startswith(GROUP + '_') or sha((out / rel).read_bytes()) != row['sha256']:
            raise ValueError(f'资源不同于原清单 {rel}')
        records[rel] = row
    return records


def compare_packages(client, output, key):
    """重新解析两个目录的 NPK，核实每条 IMG、WAV 都来自清单声明的原包且内容未变。"""
    sources = {p.name.lower(): p for p in (client / 'SoundPacks').iterdir()}
    for kind, field in (('resources', 'output'), ('audio', 'path')):
        manifest = f'{GROUP}-{kind}.json'
        records = check_index(output, manifest, field)
        entries = 0
        for name, row in records.items():
            source = (client / row['source'] if kind == 'resources' else
                      sources[Path(name).name.removeprefix(GROUP + '_').lower()])
            if row['source_sha256'] != sha(source.read_bytes()):
                raise ValueError(f'原资源包摘要不匹配 {source}')
            target = output / name
            with source.open('rb') as src, target.open('rb') as dst:
                origin = {i['path'].lower(): i for i in read_index(src, source.stat().st_size, key)}
                generated = read_index(dst, target.stat().st_size, key)
                expected = {(e['path'] if isinstance(e, dict) else e).lower() for e in row['entries']}
                if {i['path'].lower() for i in generated} != expected or len(generated) != len(expected):
                    raise ValueError(f'目录不匹配 {name}')
                for entry in generated:
                    original = origin[entry['path'].lower()]
                    src.seek(original['offset'])
                    dst.seek(entry['offset'])
                    if src.read(original['bytes']) != dst.read(entry['bytes']):
                        raise ValueError(f"资源内容不匹配 {entry['path']}")
                    entries += 1
        print(kind, len(records), '增量包', entries, '条原包资源逐字节一致')


def prepare(output, install, check=False):
    """脚本与同步副本逐字节核对，构建在锁外进行，短锁内只校验和发布本组文件。"""
    client = load_sources()['client']
    pvf = Archive.open(client / 'Script.pvf')
    target = Archive.open(output / 'Script.pvf')
    paths, roots = declarations(pvf)
    for path in paths:
        if pvf.read(path) != target.read(path):
            raise ValueError(f'当前 Script.pvf 脚本不同于同版来源 {path}')
    # 升天阵与落雷符共用法阵图像。星落打 Hit2 另复用 priest_monk 的 bigbangpunch/light.img。
    shared = ('initial-skill', 'common-skill', 'priest_monk', 'priest_area', 'at_mechanic', 'at_spitfire',
              'bloodcolumn', 'striker-skill', 'dungeon-noirpera-apc', 'passive-special')
    images, scripts, sounds = collect_paths(pvf, output, paths, shared, roots)
    images.update(weapon_paths(pvf, target, output))
    print(len(scripts), '脚本', len(images), '增量图像', len(sounds), '声音标签')
    print('声音', sorted(sounds))
    if check:
        data = json.loads((output / 'exorcist-audio.json').read_bytes())
        if data.get('missing_roots') or data.get('missing_children') or set(data['roots']) != set(sounds):
            raise ValueError('驱魔师音效未闭合')
        if sha((output / 'audio.xml').read_bytes()) != data['database']['sha256']:
            raise ValueError('音效数据库与同版清单不符')
        data = json.loads((output / 'exorcist-resources.json').read_bytes())
        if scripts != data['scripts'] or set(data['image_candidates']) != set(images):
            raise ValueError('驱魔师图像和脚本依赖与已装清单不符')
        compare_packages(client, output, filename_key(ROOT / 'raw-exe/DNF.exe'))
    if not install:
        return
    LOCK.parent.mkdir(exist_ok=True)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    with TemporaryDirectory(dir=LOCK.parent) as tmp:
        stage = Path(tmp)
        build(client, stage, images, GROUP + '-resources.json', scripts, GROUP)
        audio(client, stage, False, shared_root=output, breakables=sounds, breakable_group=GROUP)
        sounds_index = json.loads((stage / 'exorcist-audio.json').read_bytes())
        if sounds_index.get('missing_roots') or sounds_index.get('missing_children'):
            raise ValueError(f"缺少原包音效 {sounds_index.get('missing_roots')} {sounds_index.get('missing_children')}")
        with LOCK.open('a') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            changes = []
            for part, field in (('resources', 'output'), ('audio', 'path')):
                manifest = f'{GROUP}-{part}.json'
                previous = check_index(output, manifest, field)
                new = check_index(stage, manifest, field)
                if previous.keys() - new.keys():
                    raise ValueError(f'不得减少已安装包 {previous.keys() - new.keys()}')
                for rel, row in new.items():
                    if rel not in previous and (output / rel).exists():
                        raise ValueError(f'目标已存在 {rel}')
                    if part == 'resources':
                        with (stage / rel).open('rb') as stream:
                            index = read_index(stream, (stage / rel).stat().st_size, key)
                        if {e['path'].lower() for e in index} != {e['path'].lower() for e in row['entries']}:
                            raise ValueError(f'原包目录核对失败 {rel}')
                    changes.append(rel)
                changes.append(manifest)
            for rel in changes:
                (output / rel).parent.mkdir(parents=True, exist_ok=True)
                if not (output / rel).exists() or (stage / rel).read_bytes() != (output / rel).read_bytes():
                    os.replace(stage / rel, output / rel)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--build', action='store_true')
    mode.add_argument('--check', action='store_true')
    args = parser.parse_args()
    prepare(ROOT / 'dnf-client', args.build, args.check)
