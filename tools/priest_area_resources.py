"""按 777B23、777B7B 和两份 OBJ 的引用重包恶魔之手和升天阵的资源。"""
import argparse
import fcntl
import json
import os
from pathlib import Path
import posixpath
import re
from tempfile import TemporaryDirectory
from character_resources import ROOT, build, load_sources, sha
from common_skill_resources import Archive, registry
from audio_resources import build as audio
from fighter_skill_resources import collect_paths

GROUP = 'priest_area'


def dependencies(pvf):
    """主体两组附层由状态 10 装入，OBJ 还要读取两个攻击脚本和七条 ANI。"""
    paths = {r['path'] for r in registry(pvf, 'skill/priestskill.lst') if r['id'] in (64, 99)}
    paths.update(f'character/priest/effect/animation/grasphandofanger/{phase}{i}.ani'
                 for phase in ('cast', 'blast') for i in (1, 2))
    for row in registry(pvf, 'passiveobject/passiveobject.lst'):
        if row['id'] in (24003, 24032):
            path = row['path']
            paths.add(path)
            for rel in re.findall(rb'`([^`]+\.(?:ani|atk))`', pvf.read(path), re.I):
                paths.add(posixpath.join(posixpath.dirname(path), rel.decode('ascii').lower()))
    return sorted(paths)


def collect(client, output):
    """逐条比较原档与运行脚本，已装入的图像沿用原清单。"""
    source = Archive.open(client / 'Script.pvf')
    pvf = Archive.open(output / 'Script.pvf')
    paths = dependencies(source)
    for path in paths:
        if source.read(path) != pvf.read(path):
            raise ValueError(path)
    # 法阵 IMG 同时被落雷符引用，重建顺序固定为本组在前，不能依据旧包存在与否改变归属。
    sounds = {'GHOANGER_HIT_02', 'PR_LAUGH_01', 'GHOANGER_GET', 'GHOANGER', 'PR_SCHUN'}
    return collect_paths(source, output, paths, ('initial-skill', 'common-skill', 'priest_common'), sounds)


def prepare(client, output):
    """复用公共脚本按引用分包，只在核对旧清单与替换本组文件时持有互斥锁。"""
    images, scripts, sounds = collect(client, output)
    lock = ROOT / 'artifacts/priest-parallel.lock'
    lock.parent.mkdir(exist_ok=True)
    with TemporaryDirectory(dir=lock.parent) as temp:
        stage = Path(temp)
        build(client, stage, images, GROUP + '-resources.json', scripts, GROUP)
        audio(client, stage, False, shared_root=output, breakables=sounds, breakable_group=GROUP)
        with lock.open('a') as handle:
            fcntl.flock(handle, fcntl.LOCK_EX)
            for suffix in ('resources', 'audio'):
                manifest = GROUP + '-' + suffix + '.json'
                key = 'output' if suffix == 'resources' else 'path'
                previous = output / manifest
                if previous.exists():
                    for old in json.loads(previous.read_bytes())['packages']:
                        if sha((output / old[key]).read_bytes()) != old['sha256']:
                            raise ValueError(f'本地包已修改 {old[key]}')
                for row in json.loads((stage / manifest).read_bytes())['packages']:
                    rel = row[key]
                    assert Path(rel).name.startswith(GROUP + '_')
                    (output / rel).parent.mkdir(exist_ok=True)
                    os.replace(stage / rel, output / rel)
                os.replace(stage / manifest, previous)
    print(len(scripts), '脚本', len(images), '新增图像', *sorted(sounds))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    client = load_sources()['client']
    output = ROOT / 'dnf-client'
    if parser.parse_args().build:
        prepare(client, output)
    else:
        print(*sorted(collect(client, output)[0]), sep='\n')
