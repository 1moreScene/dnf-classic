"""从 Citris-60 读取圣骑士施法层、圣愈之风与灵魂牺牲的原始媒体。"""
import argparse
import fcntl
from fighter_skill_resources import (
    ROOT, Archive, character_paths, expand, registry, collect_paths, build, audio, load_sources,
)


def dependencies(pvf):
    """按 775568、77150E 和 77A408 的实际范围枚举格式化路径。"""
    owner = 'character/priest/priest.chr'
    paths = character_paths(pvf, owner, 'etc motion', (64, 65))
    for action in (3, 4):
        for phase in (1, 2):
            paths.update(character_paths(pvf, owner, f'throw motion {action}-{phase}', (0,)))
    paths.add('character/priest/effect/particle/sacrificeofsoulparticle.ptl')
    paths.add('character/priest/effect/animation/sacrificeofsoulbuff.ani')
    layers = {
        'hpmaxup': 'personalcast1 personalcast2 light_bg partyblast',
        'revengeoflight': 'cast1 cast2 cast3',
        'emblemofsafeguard': 'emblemofsafeguardcast1 emblemofsafeguardcast2',
        'fountainoflife': 'h_send1 h_send2',
        'gloriousbless': 'cast1 cast2 appear_stick appear_sword appear_floor',
        'healwind': 'guardcast guardlight',
        'sacrificeofsoul': 'light_circle ring angel_normal angel_dodge light_bg angel_rainbow1 angel_rainbow2 body',
    }
    for base, count in [('healcast', 3), ('healblast', 3), ('healfloor', 2), ('guardloop', 5),
                        ('guardfloor', 7), ('guardfloordisappear', 6)]:
        layers['healwind'] += ''.join(f' {base}{i+1}' for i in range(count))
    layers['sacrificeofsoul'] += ''.join(f' light_line{i+1}' for i in range(10))
    for folder, names in layers.items():
        paths.update(f'character/priest/effect/animation/{folder}/{name}.ani' for name in names.split())
    table = {v['id']: v['path'] for v in registry(pvf, 'passiveobject/passiveobject.lst')}
    return expand(pvf, paths, table)


def prepare(client=None, output=None):
    """锁内重读本地现有资源，重打实际缺失的图像与音效。"""
    output = output or ROOT / 'dnf-client'
    client = client or load_sources()['client']
    pvf = Archive.open(output / 'Script.pvf')
    paths = dependencies(pvf)
    sounds = set('''PR_SACR PR_HWIND HW_GET HW_OUT PR_MELODY MOH_OUT FOL_TING PR_HARMONY ROL_GET
                 HOH_OUT POPAIN_GET BOG_OUT PR_MOONLIGHT PR_REVENGE R_PR_GUARD EOS_OUT
                 R_PR_HEART FOL_GET FOL_OUT_01 PR_LIGHT DL_OUT GET_02'''.split())
    with (ROOT / 'artifacts/priest-parallel.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        images, scripts, tags = collect_paths(pvf, output, paths, ('elementalist',), sounds)
        build(client, output, images, 'crusader-blessings-resources.json', scripts,
              'crusader_blessings', refresh_manifest=True)
        audio(client, output, False, refresh_manifest=True, breakables=tags, breakable_group='crusader-blessings')
    print(len(scripts), '脚本', len(images), '图像', len(tags), '声音标签')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    if parser.parse_args().build:
        prepare()
    else:
        print(*sorted(dependencies(Archive.open(ROOT / 'dnf-client/Script.pvf'))), sep='\n')
