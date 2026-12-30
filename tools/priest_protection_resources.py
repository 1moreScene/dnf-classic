"""从本地 Citris-60 仅重打圣职者受体附层、粒子、预警及落雷依赖。"""
import argparse
import fcntl
import re
from fighter_skill_resources import ROOT, Archive, expand, registry, collect_paths, build, audio, load_sources


def dependencies(pvf):
    """以运行时的实参表为准，展开 48012、24012 的 OBJ、ATK 和三份 PTL。"""
    source = ROOT / 'crates/game/src/jobs/priest/crusader/protection/visual.rs'
    text = source.read_text()
    paths = set(re.findall(r'"(character/priest/effect/particle/[^"]+\.ptl)"', text))
    for name in re.findall(r'"([\w/]+)"', text.split('clips![')[1].split('];')[0]):
        paths.add(f'character/priest/effect/animation/{name}.ani')
    table = {v['id']: v['path'] for v in registry(pvf, 'passiveobject/passiveobject.lst')}
    paths.update(table[i] for i in (48012, 24012))
    return expand(pvf, paths, table)


def resources(pvf, output, paths):
    """按普通房间实际挂入的依赖取差集，资源校验与构建使用同一套图包和声音。"""
    tags = set('DL_MOVE_LOOP DL_DEFENCE EOS_TAKE EOS_CROSS FOL_OUT_02 ROL_DEFENCE ROL_OUT'.split())
    return collect_paths(pvf, output, paths, extra_groups=(
        'priest_common', 'crusader-blessings', 'nen-skill', 'striker-skill', 'passive-special'),
        extra_sounds=tags)


def prepare(client, output, write=True):
    """短锁内重读已有的场景图包，重新收集受体所需差集与声音。"""
    pvf = Archive.open(output / 'Script.pvf')
    paths = dependencies(pvf)
    (ROOT / 'artifacts').mkdir(exist_ok=True)
    with (ROOT / 'artifacts/priest-parallel.lock').open('a') as stream:
        fcntl.flock(stream, fcntl.LOCK_EX)
        images, scripts, sounds = resources(pvf, output, paths)
        print(len(scripts), '脚本', sorted(images), '图像', sorted(sounds), '声音')
        if write:
            build(client, output, images, 'priest-protection-resources.json', scripts,
                  'priest_protection', refresh_manifest=True)
            audio(client, output, False, refresh_manifest=True, breakables=sounds,
                  breakable_group='priest-protection')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    prepare(load_sources()['client'], ROOT / 'dnf-client', parser.parse_args().build)
