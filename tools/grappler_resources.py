"""按格斗家动作、物件工厂及附层表收集柔道家和暴风眼的本地资源。"""
import argparse
from audio_resources import build as audio
from character_resources import ROOT, build, load_sources
from fighter_skill_resources import Archive, character_paths, collect_paths, expand, registry


def dependencies(pvf, storm=True):
    """CHR 下标由 6F8890 分派后的 +3B0、537A00 给出。物件附层另查 655BB0、655E90。"""
    chr_path = 'character/fighter/fighter.chr'
    motions = [4, 5, 6, 12, 13, 14, 17, *range(20, 26), 44, 45, 46, 55, *range(67, 78)]
    attacks = [3, 4, 7, 8, 9, 14, 15, 18, 25, *range(34, 38), 45, 46]
    paths = character_paths(pvf, chr_path, 'etc motion', motions)
    paths.update(f'character/mage/effect/animation/magic{phase}charge4{layer}.ani'
                 for phase in ('on', 'full') for layer in (1, 2))
    paths.update(character_paths(pvf, chr_path, 'etc attack info', attacks))
    table = {r['id']: r['path'] for r in registry(pvf, 'passiveobject/passiveobject.lst')}
    paths.update(table[k] for k in [21001, 21003, 21008, 21012, 21016, 21017, 21033, 21034, 21038, 21039, 21040, 48028])

    paths.update(p for p in pvf.by_path if p.startswith('equipment/character/fighter/custom/skill_definitegrab/') and p.endswith('.ani'))
    paths.update('character/fighter/effect/animation/' + effect + '.ani' for effect in """
        gangcast suplexdust jumpsuplex/hit jumpsuplex/rollunder jumpsuplex/rollover
        jumpsuplex/lariat1 jumpsuplex/lariat2 jumpsuplex/grab1 jumpsuplex/grab2
        jumpsuplex/crashunder jumpsuplex/crashover shouldertackle shouldertacklehit
        punchafterreturn/back_01 punchafterreturn/back_02 throwenemy/trygrab
        legsuplexleg legsuplexroll legsuplexgrab legsuplexcrash legsuplexkick
        holdup/hit1 holdup/hit2 holdup/hit3 wildcannonspike/body_fire
        typhoon/trygrab typhoon/finish1 typhoon/finish2 suplexcyclone/01_down_d
        suplexcyclone/01_up_dust suplexcyclone/02_down_d suplexcyclone/02_bool_glow
        """.split())
    paths.update('passiveobject/character/fighter/animation/' + name + '.ani'
                 for name in ['suplexsubpowerup1', 'suplexsubpowerup2', 'legsuplexsubeffect1',
                              'legsuplexsubeffect2', 'throwenemysub1', 'throwenemysub2'])
    paths.update('common/commoneffect/particle/' + name + '.ptl'
                 for name in ('dustmove', 'waterbubblemove', 'snowmove'))
    paths.update('passiveobject/character/fighter/particle/' + name + '.ptl'
                 for name in ['typhoon1', 'typhoon2', 'typhoon3', 'typhoonpaper1', 'typhoonpaper2', 'wildcannonspikeexp'])
    if not storm:
        return expand(pvf, paths, table)
    # 6B60F0、6580EE、658249、65969B 和 65A8B6 的格式化路径不在 OBJ 的动作表中。
    paths.update(f'character/fighter/effect/animation/throwenemy/{kind}{i}.ani'
                 for kind in ('wall', 'floor') for i in range(3))
    paths.update('character/fighter/effect/animation/typhoon/' + name + '.ani'
                 for name in ['spin1-1', 'spin2-1', 'spin3', 'spin4', 'spin1-2', 'spin2-2'])
    paths.update('passiveobject/character/fighter/animation/typhoon/' + name + '.ani'
                 for name in ['spincore', 'spin11', 'spin12', 'spin21', 'spin22', 'spin31', 'spin32'])
    paths.update('passiveobject/character/fighter/animation/wildcannonspike/' + name + '.ani'
                 for name in ['stone1', 'stone2', 'stone3', 'stone1layer', 'stone2layer', 'stone3layer',
                              'stoneexp1', 'stoneexp2', 'stoneexp1layer', 'stoneexp2layer', 'floor',
                              'floordisappear', 'sub2', 'explight1', 'explight2'])
    return expand(pvf, paths, table)


def collect(output):
    """复用同一角色和战斗入口挂载的包，不跨平行职业引用增量。"""
    pvf = Archive.open(output / 'Script.pvf')
    sounds = set("""FT_HOLD FT_SUPLEX G_SUPLEX_START HOLD FT_SUPLEX_CRASH G_BACK_SUPLEX_START
        SUPLEX_CRASH FT_GO_TYPHOON FT_SPIRE SPIRE_UP SPIRE_SPIN_LOOP SPIRE_CRASH FT_ROPLING
        GIGANTIC_TYPHOON_UP GIGANTIC_TYPHOON_LOOP FT_FIN_AIRSTEINER SWING_LONG
        FT_TK_READY FT_TK QUICK_MOTION_02 FT_GO_AIRSTEINER R_AIRSTEINER_ATK NECK_BREAK
        FT_NECK_SNAP DSTRAIGHT FT_BREAKING_ELBOW FT_BREAKING_ELBOW_FIN R_ASTORM_DROP
        FT_SCYCLONE FT_SCYCLONE_FIN BUFF_ICON_SET R_FT_PAM_BREAST ENERGY_CHARGE ENERGY_CHARGE_END""".split())
    return collect_paths(pvf, output, dependencies(pvf), ('fighter-skill', 'nen-skill'), sounds)


def prepare(client, output):
    """只选择增量 IMG 和原声音组，保留原目录、正文哈希和缺失项。"""
    images, scripts, sounds = collect(output)
    pvf = Archive.open(output / 'Script.pvf')
    base, main_scripts, _ = collect_paths(pvf, output, dependencies(pvf, False), ('fighter-skill', 'nen-skill'), set())
    extra = [s for s in scripts if s not in main_scripts]
    build(client, output, base, 'grappler-resources.json', main_scripts, 'grappler', refresh_manifest=True)
    build(client, output, images - base, 'grappler-storm-resources.json', extra, 'grappler_storm', refresh_manifest=True)
    audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group='grappler')
    print(len(scripts), '脚本', len(images), '新增图片', len(sounds), '声音标签')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    if parser.parse_args().build:
        prepare(load_sources()['client'], ROOT / 'dnf-client')
    else:
        print(*sorted(collect(ROOT / 'dnf-client')[0]), sep='\n')
