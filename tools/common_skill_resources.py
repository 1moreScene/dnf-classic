"""从六职业共用的附加对象动画闭合原图，使用原音频表登记的声音。"""
import argparse
import sys
import re
import posixpath
from item_script_research import registry
from character_resources import ROOT, build, load_sources, sha
from audio_resources import build as audio, hit_wav_tags
from mastery_action_resources import animation_groups
sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive
from reference_ani import parse


def disjoint_shop(client, output, pvf):
    """49E304 的店铺实例持有动画，单独生成摊位所需的原始图包。"""
    path = 'character/expertjob/disjointshop.ani'
    body = pvf.read(path)
    images = {'sprite/' + image['text'].lower().replace(chr(92), '/')
              for image in parse(body)['image_paths']}
    images.add('sprite/character/common/privatestore/donkey/store.img')
    scripts = [dict(path=path, sha256=sha(body), bytes=len(body))]
    build(client, output, images, 'disjoint-shop-resources.json', scripts, 'disjoint_shop', refresh_manifest=True)


def quest_selection_resources(client, output):
    """98690C 的可选奖励指示仅使用原版 ItemSelect 图集。"""
    build(client, output, {'sprite/interface/itemselect.img'},
          'quest-selection-resources.json', [], 'quest_selection', refresh_manifest=True)


def quest_resources(client, output):
    """440646 的转职奖励及 A13F09 的两类非 NPC 头像，仅重包索引实际使用的图集。"""
    from class_change_video_resources import prepare
    prepare(client, output)
    build(client, output, {'sprite/interface/' + name + '.img' for name in (
        'questreward', 'apcdialogface', 'monsterdialogface')},
        'quest-dialog-resources.json', [], 'quest_dialog', refresh_manifest=True)
    build(client, output, {'sprite/interface/questwindow.img'},
          'quest-slot-resources.json', [], 'quest_slot', refresh_manifest=True)
    quest_selection_resources(client, output)


def window_resources(client, output):
    """只封装制作、任务、分解与公会窗口实际使用的图集。"""
    quest_resources(client, output)
    images = {'sprite/interface/' + name + '.img' for name in (
        'expertjob/expertproducewindow', 'expertjob/privatedisjointshop',
        'quest/reformquestwindow', 'quest/quest_tag', 'guildwindow_addition')}
    build(client, output, {'sprite/interface/compound.img'}, 'compound-resources.json', [], 'compound', refresh_manifest=True)
    images.add('sprite/common/etc/getgold.img')
    build(client, output, images, 'common-window-resources.json', [], 'common_window', refresh_manifest=True)


def prepare_mechanics(client, output):
    """22225 与 G 系先登记共用正文，女机械按已挂载图集与音频的实际目录去重。"""
    from gunner_mechanic_resources import prepare as mechanic
    mechanic(client, output)
    from at_mechanic_resources import prepare as at_mechanic
    at_mechanic(client, output)


def prepare_launchers(client, output):
    """先建立男女共用的重火器资源，再由女枪炮师扣除已经挂载的图像和音频。"""
    from gunner_launcher_resources import prepare as launcher
    from at_launcher_resources import prepare as at_launcher
    launcher(client, output)
    at_launcher(client, output)


def prepare(client, output):
    """只重包公共附加动画，角色的 buff motion 复用已有的装备整图。"""
    quest = (client / 'Strings' / 'quest.txt').read_bytes()
    target = output / 'Strings' / 'quest.txt'
    if not target.exists():
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(quest)
    elif target.read_bytes() != quest:
        raise ValueError('本地任务词条与指定客户端不同')
    pvf = Archive.open(output / 'Script.pvf')
    disjoint_shop(client, output, pvf)
    window_resources(client, output)
    images, scripts = set(), []
    for name in ('selfbuff_start', 'selfbuff_loop', 'selfbuff_end', 'buffstarticon',
                 'buffstarticonglow', 'buffendicon', 'buffendiconglow', 'quickstandingeffect',
                 'superarmoreffect', 'status_effect/silence'):
        path = f'common/commoneffect/animation/{name}.ani'
        body = pvf.read(path)
        scripts.append(dict(path=path, sha256=sha(body), bytes=len(body)))
        for image in parse(body)['image_paths']:
            images.add('sprite/' + image['text'].lower().replace(chr(92), '/'))
    objects = {row['id']: row['path'] for row in registry(pvf, 'passiveobject/passiveobject.lst')}
    seen = set()

    def visit(path):
        """递归解析投掷物引用的动作、运动和动画，原包缺失的引用不增加替代图片。"""
        path = posixpath.normpath(path.lower().replace(chr(92), '/'))
        if path in seen or path not in pvf.by_path:
            return
        seen.add(path)
        body = pvf.read(path)
        scripts.append(dict(path=path, sha256=sha(body), bytes=len(body)))
        if path.endswith('.ani'):
            for image in parse(body)['image_paths']:
                if image['text']:
                    images.add('sprite/' + image['text'].lower().replace(chr(92), '/'))
            return
        for name in re.findall(r'`([^`]*)`', body.decode('cp949', 'replace')):
            if name.lower().endswith(('.ani', '.ptl', '.act')):
                visit(posixpath.join(posixpath.dirname(path), name))
            elif name.lower().endswith('.img'):
                images.add('sprite/' + name.lower().replace(chr(92), '/'))

    for row in registry(pvf, 'stackable/stackable.lst'):
        if row['path'] not in pvf.by_path:
            continue
        body = pvf.read(row['path']).decode('cp949', 'replace')
        if re.search(r'\[stackable type\]\s+`\[(throw|set)\]', body):
            if index := int(body.split('[int data]')[1].split()[0]):
                visit(objects[index])
            for path in re.findall(r'`([^`]*\.ptl)`', body, re.I):
                visit(path)
    build(client, output, images, 'common-skill-resources.json', scripts, 'common_skill', refresh_manifest=True)
    audio(client, output, False, breakables={'MOON_CURTAIN_LIGHT', 'BUFF_ICON_SET',
          'BUFF_LEAP', 'BUFF_INTUP'}, breakable_group='common-skill')
    swordman_audio(client, output)
    from gunner_skill_resources import prepare as gunner_skills
    gunner_skills(client, output)
    # 装填、手雷、狙击和散弹枪为同一套资源，先重包共用条目再补女枪的差异。
    from gunner_spitfire_resources import collect as spitfire
    shots, declarations, voices = spitfire(output)
    build(client, output, shots, 'gunner-spitfire-resources.json', declarations,
          'gunner_spitfire', refresh_manifest=True, extend_packages=True)
    audio(client, output, False, refresh_manifest=True, breakables=voices, breakable_group='gunner-spitfire')
    from at_spitfire_resources import prepare as at_spitfire
    at_spitfire(client, output)
    prepare_mechanics(client, output)
    from fighter_skill_resources import prepare as fighter_skills
    fighter_skills(client, output)
    from nen_skill_resources import prepare as nen_skills
    nen_skills(client, output)
    from brawler_skill_resources import prepare as brawler_skills
    brawler_skills(client, output)
    from striker_skill_resources import prepare as striker_skills
    striker_skills(client, output)
    from grappler_resources import prepare as grappler_skills
    grappler_skills(client, output)
    # 女枪炮师复用暴风眼等已挂载的资源，必须在 grappler-storm 清单就绪后收集。
    prepare_launchers(client, output)
    from gunner_ranger_resources import prepare as ranger_shot
    ranger_shot(client, output)
    from gunner_ranger_rapid_resources import prepare as rapid
    rapid(client, output)
    from gunner_ranger_awakening_resources import prepare as desperado
    desperado(client, output)
    from gunner_ranger_hawk_resources import prepare as hawk
    hawk(client, output)
    from at_ranger_sonic_resources import prepare as air_raid
    air_raid(client, output)
    from priest_crusader_blessings import prepare as crusader_blessings
    crusader_blessings(client, output)
    from priest_common_resources import prepare as priest_common
    priest_common(output, True, client)
    from priest_protection_resources import prepare as priest_protection
    priest_protection(client, output)
    from monk_resources import prepare as priest_monk
    priest_monk(client, output)
    from priest_crusader_attack_resources import prepare as crusader_attacks
    crusader_attacks(client, output)
    from priest_area_resources import prepare as priest_area
    priest_area(client, output)
    from priest_awakening_resources import prepare as priest_awakening
    priest_awakening(client, output)
    from exorcist_resources import prepare as exorcist
    exorcist(output, True)
    from at_ranger_resources import prepare as twin_gunblade
    twin_gunblade(client, output)
    from at_ranger_dance_resources import prepare as random_shoot
    random_shoot(client, output)
    # A18353、A1837A 首次创建与复用另一对白窗的不同翻页声音。
    audio(client, output, False, breakables={'OTHER_PAGE', 'NEXT_PAGE_BUTTON'}, breakable_group='npc-dialog')
    audio(client, output, False, breakables={'POTION_PRODUCTION','DOLL_PRODUCTION'}, breakable_group='expert-production')


def character_paths(pvf, character, section, indices):
    """按 CHR 的动作或攻击下标取路径，保留空槽位置，路径相对角色脚本解析。"""
    text = pvf.read(character).decode('cp949')
    block = text.split(f'[{section}]', 1)[1].split(f'[/{section}]', 1)[0]
    slots = re.findall(r'`([^`]*)`', block)
    folder = posixpath.dirname(character)
    return {posixpath.normpath(posixpath.join(folder, slots[i].replace('\\', '/'))).lower()
            for i in indices if slots[i]}


def animation_sound_tags(pvf, paths):
    """收集 ANI 帧声明的非空声音，播放时机仍由动画时间轴决定。"""
    return {p['value']['value']['text'] for path in paths
            for frame in parse(pvf.read(path))['frames'] for p in frame['parameters']
            if p['tag'] == '[PLAY SOUND]' and p['value']['value']['text']}


def swordman_audio(client, output):
    """79FA46、7922D0、7924D6 由职业入口和施法完成回调分别播放。"""
    pvf = Archive.open(output / 'Script.pvf')
    character = 'character/swordman/swordman.chr'
    # techniques.rs 装载的主体动作，包括满月斩追加动作和暴风式准备至终结。
    motions = character_paths(pvf, character, 'etc motion',
                              (*range(12), 14, 15, 16, *range(23, 56),
                               *range(17, 23), *range(57, 89)))
    motions.update(character_paths(pvf, character, 'etc motion', range(89, 97)))
    for paths in animation_groups(pvf).values():
        motions.update(paths)
    sounds = animation_sound_tags(pvf, motions)
    # 对应 techniques.rs 中沿用 ATK 命中声的三段斩、拔刀斩、裂波斩、上挑追击、
    # 十字斩、破军升龙击、幻影剑舞和极鬼剑术终结斩。猛龙等用武器命中声的动作不在此列。
    attacks = character_paths(pvf, character, 'etc attack info',
                              (*range(2, 9), 17, 18, 19, 22, 24, 42, 43, 47, 48, 53, 57, 61, 62))
    attacks.update(character_paths(pvf, character, 'etc attack info', range(63, 67)))
    attacks.update(p for p in pvf.by_path if p.startswith((
        'passiveobject/character/swordman/attackinfo/waveeye',
        'passiveobject/character/swordman/attackinfo/reflectguard')) and p.endswith('.atk'))
    sounds.update(hit_wav_tags(pvf, attacks))
    sounds.update(('A_DARK', 'A_GLASS_BREAK', 'A_FIREWAVE', 'A_FINISH'))
    audio(client, output, False, refresh_manifest=True,
          breakables=sounds | {'SM_SACRIFICE_CAST', 'SACRIFICE_BEGIN', 'SACRIFICE_CURED', 'OUTRAGE_SWING',
                      'CCRASH_CRASH','OUTRAGE_CRASH','SM_BLOOD_RAVE_STORM','FLENSE_SUCK','FLENSE_FLASH','B_FIRE_COLUMN_LOOP', 'BLOODYR_BLACKHOLE_LOOP','DRAWING_SWORD','SM_BLOOD_RAVE_ATK','OUTRAGE_READY','SM_BLOOD_CAST', 'BLOOD_CIRCLE_CREATE', 'FIRE_PILLAR_UP', 'SM_FLENSE', 'FLENSE_GET', 'FLENSE_CHARGE', 'SM_CONGESTION', 'BUFF_CONGESTION', 'SM_OVERDRIVE', 'BUFF_OVERDRIVE', 'AUTO_GUARD', 'SM_HITBACK',
                      'SKYRADE_SWING', 'SAJAHU_SPREAD', 'THRUST_BEAMS', 'SM_TRIPLE1', 'SM_TRIPLE2', 'SM_TRIPLE3',
                      'SWD_GUARD', 'SM_GUARD', 'SWD_GUARDED', 'SM_UPPERSLASH_ADD',
                      'SM_BAL_READY', 'SM_BAL_SHOT', 'SM_CHARGE_CRASH', 'SM_CHARGE_CRASH_UP',
                      'SM_CHARGE_CRASH_DOWN', 'CCRASH_MOVING', 'CCRASH_GET', 'CCRASH_CRASH', 'JAKYEOL_SWING',
                      'SM_MENGRYONG_START', 'SM_MENGRYONG_FIN', 'R_SM_MENGRYONG', 'MENGRYOUNG_ATK',
                      'MOON_ATK_01', 'SM_MOON_ATK', 'MOON_ATK_02', 'SM_FULLMOON_ATK',
                      'SM_HOANYOUNG_START', 'R_SM_HOANYOUNG', 'SM_HOANYOUNG_FIN',
                      'HOANYOUNG_WAVE', 'HOANYOUNG_HIT', 'R_W_MOVING_ATK',
                         'W_GET_SPIRITS', 'W_SPIRITS_FLASH', 'W_WEAPON_MOVING', 'SM_GORECROSS', 'R_TSLASH', 'R_GORECROSS_HIT',
                         'HADOUKEN', 'FLAMES_HIT', 'SM_BOONGSAN',
                         'SM_MUSSANG_START', 'SM_MUSSANG_WEAK', 'MUSSANG_ATK_01', 'MUSSANG_ATK_02',
                         'SM_JAKYEOL_WAVE_01', 'JAKYEOL_FLASH', 'SM_JAKYEOL_WAVE_02', 'JAKYEOL_LAND',
                         'JAKYEOL_SWING', 'JAKYEOL_HIT', 'BUDD_LIGHTBALL', 'R_GHOSTRUN_HIT', 'BL_SHELL_HIT',
                         'SM_BOODONG_START', 'BOODONG_CIRCLE_LOOP', 'SM_BOODONG_EXLPOSION', 'BOODONG_BALL',
                         'BOODONG_EXPLOSION', 'R_BOODONG_HIT', 'FLAMES_HIT',
                         'GHOST_SAYA', 'SM_GHOST_SAYA', 'WAVE_HIT',
                         'FIRE_EXPLOSION_CREATE', 'SM_RETURN_DISK','GHOST_BALL','SM_WAVE_CARVING', 'WAVE_CARVING_GET', 'WAVE_CARVING', 'WAVE_CARVING_END',
                         'WAVE_CARVING_LOOP', 'SM_KILL_WAVE', 'KILL_WAVE_LOOP', 'QUAKE_WAVE_LOOP', 'HOOP_SHIELD',
                         'SM_KEIGA', 'SM_GHOSTSTEP', 'KEIGA_OUT', 'KEIGA_IN', 'KEIGA_ATK',
                         'KEIGA_SUMMON', 'KEIGA_SHIELD_SUMMON', 'KEIGA_SHIELD_LOOP', 'SM_RASA', 'SM_STONE_SHOWER',
                         'SM_MOON_CURTAIN', 'BUFF_MOONCURTAIN', 'KALA_THROW', 'GHOST_DRIVE_HIT', 'SM_KALRA_ATK', 'SM_KALRA_FIN', 'KALA_READY', 'KALA_ATK_12', 'KALA_ATK_3',
                         'SM_KALRA_01', 'SM_KALRA_02', 'KALA_SUMMON', 'S_SWAMP_CREATION', 'S_SWAMP',
                         'S_LAND', 'GHOST_DRIVE_KHAZAN', 'GHOST_DRIVE_SAYA', 'GHOST_DRIVE_BREMEN',
                         'SM_ICEWAVE', 'SM_FIREWAVE', 'ICEWAVE_CREATE', 'G_ICEWAVE_MOVING', 'R_SLASH_HIT',
                         'GHOST_BREMEN', 'SM_GHOST_BREMEN', 'SM_GUE_CHARGE', 'AIR_SWORD_READY',
                         'SM_SURA_JINGONG', 'SM_JINGONG', 'AIR_SWORD', 'BLOODR_GET', 'BLOOD_SUCK',
                         'BLOODR_FIRE', 'FIRE_PILLAR_HIT', 'GHOSTSLASH_CHARGE_END', 'GHOSTSLASH_CRY',
                         'GHOST_KAJAN', 'SM_GHOST_KAZHAN', 'SM_YEOLPA_UP', 'SM_YEOLPA_DOWN',
                         'UPPER_SLASH01', 'UPPER_SLASH_02', 'YEOLPA_WIND', 'YEOLPA_WIND_HIT'},
          breakable_group='swordman-skill')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--swordman', action='store_true', help='仅生成剑魂技能音频')
    action = swordman_audio if parser.parse_args().swordman else prepare
    action(load_sources()['client'], ROOT / 'dnf-client')
