"""CNFighter 连击阶段的 CHR 槽、独立图形与原生声音根。"""
from common_skill_resources import character_paths


def dependencies(pvf):
    """6F1D67、6F2C3E、6F34B0 和 FE7F98、FE8038 均按原始调用选取。"""
    fighter = 'character/fighter/fighter.chr'
    paths = character_paths(pvf, fighter, 'etc motion', [3, *range(56, 62)])
    paths.update(character_paths(pvf, fighter, 'attack motion', [3]))
    paths.update(character_paths(pvf, fighter, 'etc attack info', [19, *range(26, 30)]))
    effects = ['lightningdancekick1', 'lightningdanceapply']
    effects.extend(f'lightningdancehit{i}' for i in range(1, 4))
    effects.extend(f'lightningdancemove{i}' for i in range(1, 5))
    effects.extend('randomkick/' + name for name in (
        'kick', 'turn', 'spin-punch1', 'spin-punch2', 'kick_dust_foot', 'kick_dust_foot_left',
        'randomkickpunch', 'kick_dust_turn', 'kick_dust_foot_right'))
    effects.extend('risingupper/' + name for name in (
        'move', 'dodge1', 'dodge2', 'dust-2', 'risingupperdustleft', 'risingupperdustright'))
    paths.update(f'character/fighter/effect/animation/{name}.ani' for name in effects)
    sounds = set('FT_LIGHTNING_DANCE R_FT_KICK_LOW R_LIGHTNING_DANCE FT_BEAT_DRIVE '
                 'FT_BEAT_DRIVE_SPIN CHASERP_SWING FT_BEAT_DRIVE_FIN H_COUNTER '
                 'FT_RISING_KNUCKLE_DASH FT_RISING_KNUCKLE_ATTACK YELLOWD_ATK'.split())
    return paths, sounds
