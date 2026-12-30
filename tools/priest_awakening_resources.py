"""Citris-60 天启者 84、86 的本地增量资源，不修改原包。"""
import fcntl
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from character_resources import ROOT, build, filename_key, load_sources, read_index, sha
from common_skill_resources import Archive, character_paths, animation_sound_tags, parse, registry
from audio_resources import build as audio, hit_wav_tags
from fighter_skill_resources import expand

GROUP = 'priest_awakening'


def resources(pvf):
    """按 7742A8、6A18AF、6A1C96、5DC021 的实际加载点补充 CHR 和 OBJ 外部的图层。"""
    table = {row['id']: row['path'] for row in registry(pvf, 'passiveobject/passiveobject.lst')}
    paths = character_paths(pvf, 'character/priest/priest.chr', 'etc motion', (55,))
    assert 'character/priest/animation/apocalypse.ani' in paths
    paths.add(table[24029])
    for folder, stem, count in [
        ('character/priest/effect/animation/apocalypse/', 'cast', 2),
        ('character/priest/effect/animation/auraoffaith/', 'buff', 2),
        ('passiveobject/character/priest/animation/apocalypse/', 'buff', 3),
        ('passiveobject/character/priest/animation/apocalypse/', 'lasertail', 4),
        ('passiveobject/character/priest/animation/apocalypse/', 'laserexp', 5),
    ]:
        paths.update(f'{folder}{stem}{i}.ani' for i in range(1, count+1))
    paths.add('character/priest/effect/animation/auraoffaith/aura.ani')
    sounds = set('APOCAL_BUFF_LOOP APOCAL_FLASH APOCAL_LASER_SHOT APOCAL_LASER_LOOP'.split())
    return set(expand(pvf, paths, table)), sounds


def prepare(client, output):
    """按原脚本和现有包目录去重，在临时目录构建并在锁内重新核对本组交付物。"""
    pvf = Archive.open(client / 'Script.pvf')
    target = Archive.open(output / 'Script.pvf')
    paths, sounds = resources(pvf)
    sounds.update(animation_sound_tags(pvf, [p for p in paths if p.endswith('.ani')]))
    sounds.update(hit_wav_tags(pvf, [p for p in paths if p.endswith('.atk')]))
    images, scripts = set(), []
    for path in sorted(paths):
        raw = pvf.read(path)
        assert raw == target.read(path), path
        scripts.append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
        if path.endswith('.ani'):
            for entry in parse(raw)['image_paths']:
                name = entry['text'].lower().replace(chr(92), '/')
                if name and '%' not in name:
                    images.add(name if name.startswith('sprite/') else 'sprite/' + name)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    for pack in (output / 'ImagePacks2').glob('*.npk'):
        if not pack.name.startswith(GROUP + '_'):
            with pack.open('rb') as file:
                images.difference_update(e['path'].lower() for e in read_index(file, pack.stat().st_size, key))
    lock = ROOT / 'artifacts/priest-parallel.lock'
    lock.parent.mkdir(exist_ok=True)
    with TemporaryDirectory(dir=lock.parent) as temp:
        stage = Path(temp)
        build(client, stage, images, GROUP + '-resources.json', scripts, GROUP)
        audio(client, stage, False, shared_root=output, breakables=sounds, breakable_group=GROUP)
        with lock.open('a') as handle:
            fcntl.flock(handle, fcntl.LOCK_EX)
            for suffix, key in [('resources', 'output'), ('audio', 'path')]:
                manifest = GROUP + '-' + suffix + '.json'
                previous = output / manifest
                if previous.exists():
                    for old in json.loads(previous.read_bytes())['packages']:
                        if sha((output / old[key]).read_bytes()) != old['sha256']:
                            raise ValueError(f'本地包已修改 {old[key]}')
                for row in json.loads((stage / manifest).read_bytes())['packages']:
                    rel = row[key]
                    assert Path(rel).name.startswith(GROUP + '_')
                    os.replace(stage / rel, output / rel)
                os.replace(stage / manifest, previous)
    print(len(scripts), '脚本', len(images), '新增图像', len(sounds), '声音标签')


if __name__ == '__main__':
    prepare(load_sources()['client'], ROOT / 'dnf-client')
