"""按本地 Citris-60 街霸与毒王的 CHR、工厂、附层和粒子引用重建独立差集。"""
import argparse

from audio_resources import build as audio
from character_resources import ROOT, build, load_sources
from fighter_skill_resources import Archive, character_paths, collect_paths, expand, registry


def dependencies(pvf):
    """保留 CHR 槽号，网的主体命中不创建 21015。附属 OBJ 和 PTL 递归取引用。"""
    fighter = 'character/fighter/fighter.chr'
    paths = character_paths(pvf, fighter, 'etc motion', [7, 8, 9, 10, 16, 19, 26, 27, *range(31, 41)])
    paths.update(character_paths(pvf, fighter, 'etc attack info', [5, 13, 17, 21, 22, 23]))
    table = {row['id']: row['path'] for row in registry(pvf, 'passiveobject/passiveobject.lst')}
    paths.update(table[i] for i in [21013, 21014, 21018, 21019, 21020, *range(21024, 21030)])
    paths.update('common/commoneffect/animation/' + name + '.ani' for name in ('camouflage','decamouflage'))
    paths.update('character/fighter/effect/animation/' + name + '.ani' for name in (
        'grabexplosion1 grabexplosion2 grabexplosion3 mounttry mountend crazymountstart '
        'crazymountlleft crazymountright crazymountdown crazymountend '
        'provocation1 provocation2 provocation3 provocationed throwwebnormal throwweblineardodge '
        'blockbusterblock1 blockbusterblock2 blockbusterglow hiddenstingpin hiddenstingdrop').split())
    paths.update('character/fighter/particle/' + name + '.ptl'
                 for name in ('poisonmistarea', 'junkspinthrowobject'))
    paths.update('passiveobject/character/fighter/' + name for name in (
        'particle/blockbusterpiece.ptl', 'particle/poisonmasteryblood.ptl',
        'animation/blockbusterdust.ani', 'animation/blockbusterpieceglow.ani'))
    for folder in ('character/fighter/effect/animation/poisonmist/', 'character/fighter/effect/animation/venommine/',
                   'character/fighter/effect/animation/junkspin/', 'passiveobject/character/fighter/animation/poisonmist/'):
        paths.update(p for p in pvf.by_path if p.startswith(folder)
                     and p.endswith('.ani') and not p.endswith('/backback.ani'))
    return expand(pvf, paths, table)


def collect(output):
    """只减去各入口实际挂载的图像，缺失原始声音保留在清单中。"""
    pvf = Archive.open(output / 'Script.pvf')
    sounds = set('''R_FT_POISON_SPREAD BUFF_POISON_SPREAD BUFF_ICON_SET
        FT_NET NET_OUT FT_NET_PULL NET_IN FT_BLOCKBUSTER FT_LEAP_BUFF HS_ATK HS_HIT BRICK_BREAK
        R_FT_ATK FT_GRIP SKYRADE_SWING BURN_ATK FT_BAST RIDE FT_MOUNTAIN R_FT_MOUNTAIN_ATK
        FT_CRAZY_VOLCAN CV_HIT CV_ATK CV_GET CV_HIT_FIN FT_POISON_MIST CLAY_SHOOT VM_THROW VM_PUNCH
        JS_TYPHOON_LOOP VM_CRASH VM_MINE POISON_SWAMP POISON_EXPLOSION POISON_OUT POISON_DISAPPEAR POISON_FLOAT_LOOP'''.split())
    return collect_paths(pvf, output, dependencies(pvf), ('fighter-skill', 'nen-skill'), sounds)


def prepare(client, output):
    """调用项目既有 NPK 维护器，按原始条目和声音组生成增量。"""
    images, scripts, sounds = collect(output)
    build(client, output, images, 'brawler-skill-resources.json', scripts, 'brawler_skill', refresh_manifest=True)
    audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group='brawler-skill')
    print(len(scripts), '脚本', len(images), '新增图像', len(sounds), '声音标签')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    if parser.parse_args().build:
        prepare(load_sources()['client'], ROOT / 'dnf-client')
    else:
        print(*sorted(collect(ROOT / 'dnf-client')[0]), sep='\n')
