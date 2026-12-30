"""从 Citris-60 提取圣骑士攻击技能实际调用的图像和音效。"""
import argparse
from pathlib import Path

from fighter_skill_resources import (
    ROOT, Archive, character_paths, expand, registry, collect_paths, build, audio, load_sources,
)


def dependencies(pvf):
    """依据 CNPriest、物件构造和命中回调取路径，再沿声明解析 ANI、ATK 和 PTL。"""
    owner = 'character/priest/priest.chr'
    paths = character_paths(pvf, owner, 'etc motion', (26,35,36,37,38))
    paths.update(character_paths(pvf, owner, 'etc attack info', (23,29)))
    for n in (1,2):
        paths.update(character_paths(pvf, owner, f'throw motion 3-{n}', (0,)))
    layers = {
        'bladeofpurewhite': 'blade hit1 hit2',
        'spearofvictory': 'spearstart spearloop spearfullcharge charge1 charge2 charge3 throweffect throwspear throwspearfullcharge',
        'hammerofcontrition': 'hammer1 hammer2 effect spark shock1 shock2 disappear buff1 buff2',
        'judgement': 'cast1 cast2 cast3 cast4',
    }
    for skill, names in layers.items():
        paths.update(f'character/priest/effect/animation/{skill}/{name}.ani' for name in names.split())
    paths.update(f'passiveobject/character/priest/animation/judgement/{name}{i}.ani'
                 for name in ('star','sword') for i in (1,2,3))
    paths.update(f'character/priest/particle/{name}.ptl' for name in ('spearofvictory','flashglobe'))
    paths.update(f'character/priest/effect/particle/{name}.ptl' for name in ('hammerofcontrition','hammerofcontritiondisappear'))
    paths.update(f'passiveobject/character/priest/particle/{name}.ptl' for name in ('judgementbreak','judgementglass','deflectwall'))
    table = {row['id']:row['path'] for row in registry(pvf, 'passiveobject/passiveobject.lst')}
    paths.update(table[i] for i in (24004,24005,24022,24023,24026))
    return expand(pvf, paths, table)


def collect(output: Path):
    """从客户端已挂载清单中去重，共用的角色时装按角色系统解析。"""
    pvf = Archive.open(output / 'Script.pvf')
    sounds = set('''R_PR_ATK_01 R_WHITESWORD WSPEAR_GET WSPEAR_THROW_BIG WSPEAR_THROW
        PR_FGLOVE HW_GET FG_OUT FG_EXREADY FG_EXPLOSION DW_OPEN DW_DEFENCE DW_MOVE_LOOP DW_OUT
        R_SQUARESWDC_HIT JUDGMENT_GET PR_JUDGMENT'''.split())
    # 现有技能组只复用三处入口都挂载的同一 IMG，圣骑士自身先打祝福再打攻击。
    shared = ('gunner-skill', 'at_mechanic', 'grappler', 'grappler-storm', 'striker-skill',
              'crusader-blessings')
    return collect_paths(pvf, output, dependencies(pvf), shared, sounds)


def prepare(client: Path, output: Path):
    """重建圣骑士攻击技能独占的增量包，不改来源客户端。"""
    images, scripts, sounds = collect(output)
    build(client, output, images, 'crusader-attacks-resources.json', scripts, 'crusader_attacks', refresh_manifest=True)
    audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group='crusader-attacks')
    print(len(scripts), '脚本', len(images), '图像', len(sounds), '声音标签')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    if parser.parse_args().build:
        prepare(load_sources()['client'], ROOT / 'dnf-client')
    else:
        print(*sorted(collect(ROOT / 'dnf-client')[0]), sep='\n')
