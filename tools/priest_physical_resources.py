"""按 Citris-60 圣职者技能入口取主体、武器动作、攻击资料、附层与范围物件。"""
from common_skill_resources import character_paths, registry
from fighter_skill_resources import expand


def resources(pvf):
    """76C7F1、76D9DB、76E294、76CA8B、76E5E1 的两张 CHR 表按原槽独立取值。"""
    chr_path = 'character/priest/priest.chr'
    paths = character_paths(pvf, chr_path, 'etc motion', (1, 7, 8, 9, 11, 14, 16))
    paths.update(character_paths(pvf, chr_path, 'etc attack info', (1, 2, 5, 6, 7, 8, 9, 10)))
    layers = ('antiairupper/front', 'antiairupper/back', 'quakeareaweapon', 'quakeareacrash',
              'luckystraightglowglove', 'secondupper', 'smasher/smasherloop',
              *(f'smasher/smasher{i}' for i in range(1, 6)))
    paths.update(f'character/priest/effect/animation/{layer}.ani' for layer in layers)
    paths.update(f'character/priest/animation/extendedpunch/{name}.ani'
                 for name in ('dashattack', 'secondupper'))
    table = {row['id']: row['path'] for row in registry(pvf, 'passiveobject/passiveobject.lst')}
    paths.update(table[i] for i in (24001, 24031))
    sounds = set('''PR_DATK SUPPER_01 PR_ANTIAIR AUPPER_CRASH PR_SCATCH SMASHER_CATCH SMASHER PR_STHROW
                    PR_MINE QA_JUMP PR_3ATK QA_ATK QA_CRASH SAJAHU_SPREAD PR_LUCKY LSTRAIGHT PR_SE_UPPER DUPPER'''.split())
    return set(expand(pvf, paths, table)), sounds
