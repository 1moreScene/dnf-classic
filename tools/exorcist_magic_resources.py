"""仅声明同版驱魔师符、脉轮、式神与苍龙的角色动作、物件及额外挂接。"""
from common_skill_resources import character_paths, registry
from fighter_skill_resources import expand


def declarations(pvf):
    """按 7748AF、773CB4、778373、7792B6、6A64F5、6B0499 和 6B1BE2 解析 CHR 与物件引用。"""
    chr_path = 'character/priest/priest.chr'
    paths = character_paths(pvf, chr_path, 'etc motion', range(66, 72))
    paths.update(character_paths(pvf, chr_path, 'etc attack info', (58, 59)))
    for phase in (1, 2):
        paths.update(character_paths(pvf, chr_path, f'throw motion 3-{phase}', (0,)))
    table = {row['id']: row['path'] for row in registry(pvf, 'passiveobject/passiveobject.lst')}
    paths.update(table[i] for i in (24009, 24030, 24033, 24034))
    root = 'character/priest/effect/animation/'
    for group in ('cuttingdarkness', 'shikigami', 'bluedragon'):
        paths.update(path for path in pvf.by_path if path.startswith(root + group + '/') and path.endswith('.ani'))
    paths.update(root + name + '/start.ani' for name in ('chakraofpassion', 'chakraofcalmness'))
    root = 'passiveobject/character/priest/'
    paths.update(root + 'particle/' + name + '.ptl' for name in (
        'bluedragontotemstone', 'shikigamifeather', 'shikigamiexppiece',
        'shikigamiexpfeather', 'shikigamifinalexpfeather'))
    paths.update(path for path in pvf.by_path if path.startswith(root + 'animation/shikigami/')
                 and path.rsplit('/', 1)[1].startswith(('bird', 'feather', 'expfeather', 'expiece', 'exppiece',
                                                       'finalexpfeather', 'hiteffect')))
    sounds = set('''BUDD_LIGHTBALL PR_CHA_HOT PR_CHA_COLD PR_SCHUN SHIKIGAMI_BIRD_ATK
                    JAM_GET_01 JAM_GET_02 PR_3ATK PR_4ATK0 DRAGONSPEAR_SPIN DRAGONSPEAR_DRAGON'''.split())
    return expand(pvf, paths, table), sounds
