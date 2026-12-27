"""从 Citris-60 的魔道学者施法、动作和装置引用重建独立资源包。"""
import json
import re
from audio_resources import build as build_audio
from character_resources import build
from noirpera_apc_audit import Archive, ROOT, collect_apcs, registry
from noirpera_apc_resources import mounted_images
from version_manifest import load_sources

SOUNDS = """WZ_SWEET_CANDYBAR SWEETCANDYBAR_CREATE SWEETCANDYBAR_LOOP SWEETCANDYBAR_DISAPPEARANCE
WZ_IMPROVED_SHURURU ACIDCLOUD_CREATE WZ_ACID_CLOUD THUNDERC_ATK_1 WZ_LAVA_POTION PRICK
THUNDERC_ELEC_HIT THUNDERC_LIGHTNING ACIDCLOUD_DISAPPEARANCE LAVA_MEDICINE_CREATE
LAVA_MEDICINE_DISAPPEARANCE SHU_DIE FIRE_EXPLOSION_CREATE
MANTLE_THROW BROOM_CONTROL_DASH BROOM_CONTROL_JUMP FLAPPER_HIT A_WHEEL_HIT SUPLEX_CRASH
WZ_BROOM_CONTROL_JUMP MANTLE_TIGHTEN ASTORM_EXP_DARK WZ_BROOM_SPIN_DIZZY WZ_DMG_01
BROOM_SPIN_DIZZY WZ_BLACK_MANTEAU WZ_BROOM_SPIN_LANDING WZ_BROOM_SPIN WZ_FLAPPER UPPER_SLASH_01 DOUBLE_JUMP
WZ_ANTIGRAVITY_STARTER WZ_FH_FURNACE HFURNACE_CRATE WZ_MEGA_DRILL MEGA_DRILL_LOOP MEGA_DRILL_STARTING
ANTIGRAVITY_EXP THUNDERC_ELEC_LOOP CONDTION_LIGHT FCRAFT_CIRCLE_LOOP FCRAFT_FROST_LOOP
FCRAFT_FROST_START HFURNACE_SUCC_LOOP HFURNACE_GREAT_LOOP HFURNACE_FAIL CLAY_SHOOT BROOM_SPIN
BECK_FIREBALL GOURD_HIT_02 ASTORM_HIT_FIRE BECK_HIT SUMMON_EQUIPMENT FCRAFT_PLUTO_PUNCH_READY FCRAFT_FIN
WZ_ENHANCED_MISSILE ROBOT_MOVE_LOOP ROBOT_EX_01 ROBOT_EX_SET ROBOT_EX_READY""".split()
FAMILIES = (
    'blackmantle', 'broomspin', 'equipbroom', 'transformflapper', 'chillingpowder', 'deathpowder',
    'sweetcandybar', 'successpremonition', 'familiar', 'acidcloud', 'acidrain', 'lavapotion', 'shururu', 'provocationdoll',
    'antigravity', 'megadrill', 'fluorecollider', 'heatingfurnace', 'fusioncraft', 'fluorerasa',
    'lanternfactory', 'frostspin', 'plutopunch', 'enhancedmagicmissile',
)


def collect(pvf):
    """OBJ 递归到 ATK、主附 ANI；另外登记 EXE 自行构造文件名的 PTL 和动作组。"""
    objects = registry(pvf, 'passiveobject')
    roots = {objects[i] for i in (23017, *range(23038, 23068))}
    monsters = registry(pvf, 'monster')
    roots.update(monsters[i] for i in (906, 61411, 61154, 60042))
    # 693BB5→6B93A0 的类型零使用 Fire，四次爆炸复用同一套四份 PTL。
    roots.update(f'passiveobject/common/particle/fireexplosionparticle{i}.ptl' for i in range(1,5))
    for path in pvf.by_path:
        if not path.endswith(('.ani', '.ptl', '.atk')):
            continue
        if path.startswith('monster/mage/animation/provocationdoll'):
            roots.add(path)
        if not path.startswith(('character/mage/', 'passiveobject/character/mage/')):
            continue
        if any(s in path for s in FAMILIES) or path.endswith(('/warpcloud.ani', '/smoke.ptl')):
            roots.add(path)
        if path.startswith(('character/mage/animation/', 'character/mage/attackinfo/')) and re.search(
                'airdash|airfloating|powder|jumpattacksecond', path):
            roots.add(path)
    return collect_apcs(pvf, {}, [dict(file=p) for p in sorted(roots)], [dict(tag=t) for t in SOUNDS])


def main():
    """只补正式房间未挂载的 IMG 和音效，原包正文由 npk_maintenance 逐项核验。"""
    root = ROOT / 'dnf-client'
    client = load_sources()['client']
    report = collect(Archive.open(root/'Script.pvf'))
    direct = {'sprite/character/mage/effect/' + name + '.img'
              for name in ('megadrill/body_particle', 'fluorecollider/parts', 'heatingfurnace/piece')}
    images = (set(report['images']) | direct) - mounted_images(root, 'witch')
    tags = set(report['sound_tags'])
    for manifest in root.glob('*-audio.json'):
        if manifest.name != 'witch-audio.json':
            tags.difference_update(json.loads(manifest.read_bytes()).get('tags', {}))
    print('scripts', len(report['scripts']), 'IMG', len(images), 'audio', len(tags), 'missing', report['missing'],
          'rejected', report['rejected_animations'], flush=True)
    if report['missing'] or report['rejected_animations']:
        raise ValueError('魔道学者脚本有缺项')
    build(client, root, images, 'witch-resources.json', report['scripts'], 'witch', refresh_manifest=True,
          extend_packages=True)
    build_audio(client, root, False, refresh_manifest=True, content_addressed=True,
                breakables=tags, breakable_group='witch')


if __name__ == '__main__':
    main()
