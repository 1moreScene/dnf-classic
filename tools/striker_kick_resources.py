"""武神强踢的 CHR、原生附层和 21022 的资源根。"""
from fighter_skill_resources import character_paths, registry


def dependencies(pvf):
    """6F5883 的主体与 6DB530、6FCBB0 的运行时加载项，按实际格式串展开。"""
    fighter = 'character/fighter/fighter.chr'
    paths = character_paths(pvf, fighter, 'etc motion', [28, 29, 30])
    paths.update(character_paths(pvf, fighter, 'etc attack info', [20]))
    paths.update(row['path'] for row in registry(pvf, 'passiveobject/passiveobject.lst')
                 if row['id'] == 21022)
    clips = ['kick', 'charge1', 'charge3', 'charge4']
    clips.extend(f'{stem}{i + 1}' for stem, count in [
        ('stamp', 3), ('ready', 4), ('charge2-', 3), ('back', 3)
    ] for i in range(count))
    paths.update(f'character/fighter/effect/animation/strongestlowkick/{clip}.ani'
                 for clip in clips)
    return paths, {'R_STRONG_LOWKICK_LOOP'}
