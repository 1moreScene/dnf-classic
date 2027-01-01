"""按当前城镇 MAP、界面事件及角色已发出的声音标签重建 Citris-60 音频资源。"""
import argparse
import json
import os
import posixpath
import re
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path

from version_manifest import ROOT, load_sources

sys.path.insert(0, str(ROOT / '.agents/skills/dnf-npk-maintenance/scripts'))
sys.path.insert(0, str(ROOT / 'tests'))
import npk_maintenance as npk
from reference_pvf import Archive

# EXE 调用点见 audio-exe.json；动作标签取自现有公共动作输出和六职业登记。
INTERFACE = """CLICK_BUTTON2 CLICK_BUTTON3 CLICK_BUTTON4 TAB_SELECT SCROLL_ARROW WINDOW_CLOSE
WINDOW_SHOW MAP_APPEAR MAP_DISAPPEAR MOUSE_OVER MAP_MOUSEOVER SELECT_CHARACTER CHARACTER_CREATED
CHARACTER_DELETED M_CHARACTER_SELECT WRITE_CHAR_LOOP LETTER_FADE_IN_01 M_TOWN_GHOST"""
ACTION = """SM_DIE PR_DIE WZ_DIE R_FT_DIE R_GN_DIE R_FG_DIE SM_UPPER_SLASH JUMP_START JUMP_END
PR_4ATK0 G_WALK_FLOOR_LOOP R_WALK_SNOW_LOOP WALK_STONE_LOOP WALK_SOIL_LOOP
G_RUN_FLOOR_LOOP R_RUN_SNOW_LOOP RUN_STONE_LOOP RUN_SOIL_LOOP RUN_GRASS_LOOP"""
# 六职业初装的动作、武器和受击入口见 docs/resources/combat-audio.md。
COMBAT = """R_SM_ATK UPPER_SLASH_01 R_SM_JUMP_ATK SM_THRUST SM_JUMP SM_BACKSTEP R_MINERALSWDA MINERALSWDB R_MINERALSWDA_HIT MINERAL_SWDB_HIT
FT_UPPER_READY FT_UPPER_SWING SWING_UPPER FT_JUMP FT_BACKSTEP R_FT_PAM_BREAST R_FT_KICK_JUMP JUMP_KICK R_FT_ATK R_FT_KICK_AX KICK_AX R_KNUCKLEA R_KNUCKLEB R_KNUCKLEA_HIT R_KNUCKLEB_HIT JUMP_KICK_HIT SHOULDER_HIT KICK_AX_HIT
R_FG_MROSE R_GN_JACKSPIKE JACKSPIKE_SWING JACKSPIKE_HIT FG_JUMP GN_JUMP FG_BSTEP GN_BACK_STEP R_FG_SLIDING R_GN_SLIDING R_SLIDING_HIT SLIDING GUN_DRAW1 GUN_DRAW3 GUN_GRAB G_WREVOLVERA G_WREVOLVERB R_GUN_HIT R_FG_FINALSHOT R_GN_FINAL_SHOT
WZ_JUMP_ATK WZ_JUMP WZ_BACKSTEP WZ_DASH_ATK R_WZ_ATK R_WZ_LAST_ATK R_SPEAR R_SPEAR_HIT WZ_PRE_HEAVENHIT HEAVEN_HIT_MOVE HEAVEN_HIT WZ_HEAVEN_HIT WZ_DASH_HIT WZ_DASH_FALL
PR_JUMP PR_BSTEP PR_DATK PR_JATK_01 PR_ANTIAIR AUPPER_CRASH SUPPER_01 R_PR_ATK_01 R_PUNCH12 R_PR_ATK_02 PUNCH3 PR_3ATK DUPPER R_CROSS R_CROSS_HIT R_PUNCH12_HIT PUNCH3_HIT UPPER_HIT SUPPER_HIT_01
STUCK_BLADE STUCK_BLUNT R_PR_DMG R_WZ_DMG R_SM_DMG R_FT_DMG R_GN_DMG R_FG_DMG DOWN_LIGHT DOWN_MIDDLE DOWN_HEAVY"""
# 保留原 XML 及归档内名称。信件音使用指定同包替代，开包音补齐归档中的扩展名。
SAMPLE_OVERRIDES = {'sounds/ui/letter_fade_in_01.wav': 'sounds/ui/letter_fade_in.wav',
                    'sounds/effect/gift_open': 'sounds/effect/gift_open.wav'}


def town_tags(pvf):
    """沿原 TWN 引用查找所有 MAP 声音，保留 GROUP 和 MUSIC 混合的记录。"""
    archive = Archive.open(pvf)
    for town in re.findall(rb'`([^`]+\.twn)`', archive.read('town/town.lst'), re.I):
        script = archive.read('town/' + town.decode('ascii').lower())
        for name in re.findall(rb'\[area\]\s+\d+\s+`([^`]+)`', script):
            data = archive.read('map/' + name.decode('ascii').lower())
            for block in re.findall(rb'\[sound\](.*?)\[/sound\]', data, re.S):
                for value in re.findall(rb'`([^`]+)`', block):
                    yield value.decode('ascii')


def registered_tags(xml):
    """BE9AB0 经 BEA420 查询已有哈希记录，重复 ID 销毁新对象，保留先登记的声明。"""
    database = {}
    for node in ET.fromstring(xml):
        database.setdefault(node.attrib['ID'], node)
    return database


def resolve(xml, roots, *, missing_children=None):
    """按原登记顺序选择声明，登记 XML 未定义的子项，检查根标签和循环引用。"""
    database = registered_tags(xml)
    result = {}

    def visit(name, parents):
        """按 ID 递归展开 ITEM 引用，不依赖文件夹或标签前缀猜测类型。"""
        if name in parents:
            raise ValueError(f'cyclic audio tag {name}')
        if name in result:
            return
        tag = database.get(name)
        if tag is None and parents and missing_children is not None:
            missing_children.add(name)
            return
        if tag is None:
            raise ValueError(f'unknown audio tag {name}')
        result[name] = tag
        for child in tag:
            visit(child.attrib['TAG'], parents | {name})

    for name in sorted(roots):
        visit(name, set())
    return result


def item_move_tags(output):
    """487221 从实际移动实例取 +40，按 EQU 和 STK 注册表收集非空的 [move wav]。"""
    from item_script_research import decode, registry
    archive = Archive.open(output / 'Script.pvf')
    tags = set()
    for folder in ('equipment', 'stackable'):
        rows = registry(archive, f'{folder}/{folder}.lst')
        for path in {row['path'] for row in rows}:
            text = decode(archive.read(path))[1]
            text = re.sub(r'//[^\n]*|/\*.*?\*/', '', text, flags=re.S)
            tags.update(re.findall(r'\[move wav\]\s+`([^`]+)`', text, re.I))
    return tags


MONSTER_GROUPS = ('dungeon-monsters', 'dungeon-summons')
MONSTER_ATTACK_GROUPS = ('dungeon-monster-objects',)
PASSIVE_GROUPS = ('equipment-effect', 'equipment-warning', 'equipment-object',
                  'equipment-attack', 'equipment-apc', 'passive-special')


def attack_hit_tags(output, groups, suffixes, *, attack_groups=()):
    """合并 MOB、OBJ 的相对引用和已递归解析的 ATK，按文件去重收集命中声。"""
    archive = Archive.open(output / 'Script.pvf')
    attacks = set()
    for group in attack_groups:
        manifest = json.loads((output / f'{group}-resources.json').read_bytes())
        attacks.update(path for path in manifest['scripts'] if path.endswith('.atk'))
    for group in groups:
        manifest = json.loads((output / f'{group}-resources.json').read_bytes())
        for owner in manifest['scripts']:
            if not owner.endswith(suffixes):
                continue
            text = archive.read(owner).decode('cp949', 'replace')
            for block in re.findall(r'(?ms)^\[attack info\](.*?)(?=^\[|\Z)', text):
                for name in re.findall(r'\x60([^\x60]+\.atk)\x60', block, re.I):
                    path = posixpath.join(posixpath.dirname(owner), name.replace('\\', '/'))
                    attacks.add(posixpath.normpath(path).lower())
    return hit_wav_tags(archive, attacks)


def monster_damage_tags(output):
    """904037 沿怪物注册表读取受击声，包含地图摆放以外的派生怪物。"""
    from item_script_research import registry
    archive = Archive.open(output / 'Script.pvf')
    paths = {row['path'] for row in registry(archive, 'monster/monster.lst')}
    return {tag.decode('ascii') for path in paths
            for tag in re.findall(rb'(?mi)^\[damage sound\]\s+\x60([^\x60]+)\x60', archive.read(path))}


def hit_wav_tags(archive, attacks):
    """角色、怪物和被动对象共用 ATK 声明的命中声，空标签不发声。"""
    return {tag.decode('ascii') for path in attacks
            for tag in re.findall(rb'\[hit wav\]\s+\x60([^\x60]+)\x60', archive.read(path))}


def native_monster_tags():
    """收集原生怪物与物件直接使用的音效标签，供打包和安装校验共同使用。"""
    requested = set()
    # 7EE537、7EC8C9、7ECF10、7ED16D 的入场、攻击与吞食。
    requested.update('R_B_IMAGO IMAGO_STONE R_B_IMAGO_ATK R_B_IMAGO_EAT R_B_IMAGO_OVEREAT'.split())
    # 878ED0、879390、879450 的遇敌、攻击、反击、变身和死亡声。
    requested.update("HAKUDO_MEET HAKUDO_DIE R_HAKUDO_HIT R_THIEF_KNIFE_HIT R_THIEF_KNIFE_ATK HAKUDO_LAUGH HAKUDO_SKILL WAVE_CREATE SQUARESWDC_01".split())
    # 5E3E55、833572、833599 的光环和护盾。
    requested.update(('AURA_POWER_SET','SHIELD_ICE','WINDSHIELD_LOOP'))
    # 82ACD0、82AFA0 登记的精灵出生、待机、攻击及受击声音。
    requested.update(f'{element}SOUL_{key}' for element in ('DARK','LIGHT')
                     for key in ('01_LOOP','CREATE','DMG','DIE','ATK_1_READY','ATK_1',
                                 'ATK_2_READY','ATK_2'))
    # 809130 覆盖受击声。8084D0、808930、808E70、809B30、816CB0、8179D0、69B240 处理入场、换招和对象音效。
    requested.update(('R_ZIEG_DMG ZIEG_FLOAT_LOOP SHIELD_FLASH ZIEG_LASER_READY_LOOP ZIEG_CAST_LASER ZIEG_NOVA_READY_LOOP '
                      'ZIEG_CAST_NOVA ZIEG_LAUGH ZIEG_DIE_VOICE ZIEG_DIE_EFFECT LEVEL_UP ZIEG_NOVA_FIRE ZIEG_LASER_FIRE '
                      'G_WALK_FLOOR_LOOP R_EXPELLER_ALIVE LANTURN_FIRE').split())
    # 809FB3 的移动、810059 → 80B76F 的追击和 5BBBC7 的附加霸体。
    requested.update(('AMOR_AMB_LOOP', 'R_EXPELLER_AMB_LOOP', 'SUPERARMOR'))
    # 7FCE00、7FE190、623620、801EC0 直接引用的声音组。
    requested.update('DRGM_ATK1 DRGM_ATK2 DRGM_SHIELD_LOOP DRAGONMAN_ILLUSION_LOOP DRAGONMAN_STATIC DRAGONMAN_DMG DRAGONMAN_DIE DRAGONMAN_FIND DRAGONMAN_STATIC_READY_LOOP DRAGONMAN_ATK DRAGONMAN_ATK_SHORT DRAGONMAN_ATK_LONG DRAGONMAN_CAST DRAGONMAN_JAIL DRAGONMAN_SPARK_LOOP SWD_GUARDED JAIL_BREAK JAIL_CRASH FLYDRAGON_FLAP FLYDRAGON_BITE FLYDRAGON_CRY FLYDRAGON_DMG FLYDRAGON_DIE FLYDRAGON_HIT'.split())
    # 控偶师施法、指令和物件回调 7F9E20、7FBCB0、6B7620、6B9E60。
    requested.update('GOLEM_DMG GOLEM_DIE GOLEM_WALK GOLEM_02 GOLEM_DOWN GOLEM_SOUL STONE_DIE SWING_LONG STONE_LASER_READY STONE_LASER_FIRE RAIZO_01 BIGGOLEM_ATK_02 C_BERSERK'.split())
    requested.update('DOLL_CAST DOLL_FLOAT_LOOP DOLL_COMMAND DOLL_SUMMON STONE_SET STONE_DMG SWING_SHORT JEWEL_HIT CLAY_SHOOT CLAY_HIT FORCE_FIELD_CIRCLE FORCE_FIELD_FIRE DOLL_STONE TRAP_STONE_BREAK'.split())
    # 7D8BAA、7DAD43、852D14。派生状态发声，ANI 和 ATK 中没有引用。
    # 80D7F3、7FF737、7FFA53、7FFB0E 和 800498…80052F 的怪物音效。
    requested.update('VINO_CAST VINO_COMMAND KERA_CAST KERA_COMMAND SOR_SPIN AURA_FURY SIZZLE_HIT'.split())
    requested.update('LEGION_SHOUT EYE_APPEAR EYE_SHOT EVIL_SHOUT EVIL_DMG EYE_WRIGGLE AMOR_HIT'.split())
    requested.update(('BORROW_DOWN', 'BORROW_UP', 'BEFORE_THUNDER'))
    # 8442C7 和 8440DF 后由抛出者和受体分别发声。
    requested.update(('RISE_UP', 'FALL_DOWN'))
    # 82ED20 设定死亡声。82E46F、82EFBC、82F359、82DE96、830B5F 直接请求其余声组。
    requested.update('ZGM_DIE R_ZGM_HIT ZGM_ATTACK HOLD ZGM_ATTACH ZGM_ATK ZGM_SPRING'.split())
    # 81D457 在检查夜叉系的跳跃开关前发声。
    requested.add('HUNT_JUMP')
    # 837B6D 拔眼和 6D20BA 爆炸分别发声，保留原版 EXPLOTION 的拼写。
    requested.update(('ZOMBIE_EYEPULL', 'ZOMBIE_EYEEXPLOTION', 'ZOMBIE_BITE', 'TAU_EQUAKE'))
    # 8389B1 和 8389C6 在卡尔扎克成长时依次请求。
    requested.update(("KALKAZAK_01", "ENLARGE"))
    # 838BAB…838C20 设置发现、受击、死亡和攻击声。
    requested.update(('ZOMBIE_FIND', 'ZOMBIE_DMG', 'ZOMBIE_DIE', 'ZOMBIE_ATK'))
    # 树精丛林原生状态、受击、移动循环及机关。仍按 XML 声组解析随机子项。
    requested.update(('DENDROID_ATK DENDROID_DRIVE_01 DENDROID_SWISH_01 DENDROID_SWISH_02 '
                      'DENDROID_01_LOOP DENDROID_SPIT R_DENDROID_DMG DENDROID_DIE '
                      'HUNTER_READY HUNTER_SPIT HUNT_BREATH_LOOP HUNTER_ATK HUNTER_DIE HUNTER_DMG '
                      'HUNTER_FIND HUNT_HARD_BREATH_LOOP HUNTER_SCREAM ROLLING_HUNTER_LOOP '
                      'FOX_ATK FOX_CURE GDRAL_01 B_KUROGARU_01 FOX_BITE_LOOP R_FOX_TALK R_FOX_DMG '
                      'FOX_DIE WALK_VINE_LOOP AUPPER_HIT R_STICKC_HIT EARTHFIRE_LOOP').split())
    # 6CA525、6C9FEC、6CA2FE。
    requested.update(('TRAP_OCTOPUS_SWING', 'TRAP_OCTOPUS_CATCH', 'TRAP_OCTOPUS_TIGHTEN'))
    return requested


def build(client: Path, output: Path, check: bool, dungeon_sounds=None, *, shared_root=None, refresh_manifest=False, content_addressed=False, combat=False, initial_skills=False, throws=False, quickslot=False, party=False, town_move=False, experience=False, experience_book=False, permanent=False, stamina=False, avatar=None, emblem=False, item_drag=False, channel=False, default_weapon=None, dungeon_maps=None, monster_hits=False, passive_hits=False, finale=False, active_status=None, appendage=None, passive_object=False, equipment_weapon=None, use_feedback=False, breakables=None, breakable_group='breakable', quest=False, tutorial=False):
    """重新构建选中的 NPK，只创建新文件或核对已有内容，永不写入来源。"""
    def install(path, data, *, previous=None):
        """素材需逐字节一致，只替换已核对的旧版清单或明确刷新时的副本清单。"""
        dest = output / path
        if dest.exists() or check:
            current = dest.read_bytes()
            if current != data:
                if check or not (current == previous or (refresh_manifest and path == manifest)):
                    raise ValueError(f'audio resource mismatch: {dest}')
                with tempfile.NamedTemporaryFile(dir=dest.parent, prefix=dest.name+'.', delete=False) as temporary:
                    temporary.write(data)
                os.replace(temporary.name, dest)
        else:
            dest.parent.mkdir(parents=True, exist_ok=True)
            npk.write_new(dest, data)
        return {'path': path, 'sha256': npk.digest(data)}

    shared_root = shared_root or output
    key = npk.filename_key(ROOT / 'raw-exe/DNF.exe')
    xml = (client / 'audio.xml').read_bytes()
    drag_tags = {'ICON_PICK', 'ICON_DROP'}
    seal_tags = {'SEAL_ON', 'SEAL_OFF'}
    missing_roots = set()
    if breakables is not None:
        declared = {node.attrib['ID'] for node in ET.fromstring(xml)}
        roots, missing_roots = breakables & declared, breakables - declared
        prefix, manifest = breakable_group + '_', breakable_group + '-audio.json'
    elif use_feedback:
        # 4EEAFB、488C8E、48A4EE 和六职业 +688/+68C 构造登记。
        from use_feedback_evidence import evidence
        roots = {s for s in evidence()['strings'].values() if not s.startswith('[')}
        prefix, manifest = 'use_feedback_', 'use-feedback-audio.json'
    elif equipment_weapon is not None:
        roots, prefix, manifest = set(equipment_weapon), 'equipment_weapon_', 'equipment-weapon-audio.json'
    elif finale:
        # 430449 收到通知 50 时播放 ICON_KEY。4C3F 领主最后一击走独立的随机音效组。
        # AA0B5D 评分闪光，AA745F 精英头像入箱。
        roots = {"ICON_KEY", "R_STAGE_FINALE", "RESULT_CHARACTER", "RESULT_FLASH", "RESULT_SCORE_UP_LOOP",
                 "RESULT_RANK1", "RESULT_RANK2", "REWARD_ICON_OFF", "REWARD_BOX_GLITTER", "REWARD_DIVIDE"}
        # ACACB0、ACB070、ACC513、ACD192。两塔的记录、翻牌和经验音效共用原随机组。
        roots.update(("M_RESULT", "EVILTOWER_UI_NEW", "R_EVILTOWER_UI_OPEN", "EVILTOWER_UI_FLASH"))
        # AA729F、AA7AC3 的两个 SET 标签未在本版 XML 登记，保留原名并沿用查表失败时的静音。
        requested = {"REWARD_BOX_SET", "REWARD_DIVIDE_SET"}
        missing_roots = requested - registered_tags(xml).keys()
        roots.update(requested - missing_roots)
        prefix, manifest = "finale_", "dungeon-finale-audio.json"
    elif monster_hits or passive_hits or item_drag:
        if monster_hits:
            # 7FFB82 等原生入口直接创建物件，MOB 本身没有对应的 ATK 引用。
            requested = attack_hit_tags(output, MONSTER_GROUPS, ('.mob', '.obj'),
                                        attack_groups=MONSTER_ATTACK_GROUPS)
            requested.update(monster_damage_tags(output))
            requested.update(native_monster_tags())
            prefix, manifest = 'monster_hit_', 'monster-hit-audio.json'
        elif passive_hits:
            requested = attack_hit_tags(output, PASSIVE_GROUPS, ('.obj',))
            prefix, manifest = 'passive_hit_', 'passive-hit-audio.json'
        else:
            requested = item_move_tags(output)
            prefix, manifest = 'item_drag_', 'item-drag-audio.json'
        declared = {node.attrib['ID'] for node in ET.fromstring(xml)}
        missing_roots = requested - declared
        roots = requested & declared
        if item_drag:
            # 94F405 的拾取声独立于移动成功后读取的脚本标签。
            roots.add('ITEM_PICK')
    elif dungeon_maps is not None:
        roots, prefix, manifest = dungeon_maps, 'dungeon_maps_', 'dungeon-maps-audio.json'
    elif passive_object:
        # 6BF0AA、6B9238..6B92AB 和 MUCU LIMIT CONTROL。与已打包的投掷物音效共用样本。
        roots = {'THUNDER_STRIKE', 'FIRE_EXPLOSION_CREATE', 'NAPALM_EXPLOSION',
                 'ASTORM_EXP_LIGHT', 'BOMB_03', 'CHANGE_SILENCE', 'SSTAR_DROP', 'SSTAR_HIT', 'CLOUD_KILL_LOOP',
                 'TAU_CRASH', 'TAU_EQUAKE', 'TAU_STONEDROP', 'DENDROID_DRIVE_02', 'LOTUS_THRUST',
                 'G_ICEWAVE_MOVING', 'ICEWAVE_CREATE', 'ICE_NIDDLE_HIT', 'VOID', 'BOMB_EXPLOSION', 'CV_HIT_FIN', 'TIE_VINE', 'THROW_FIRELOCK',
                 'FIRELOCK_ROLLING_LOOP', 'LANTURN_FIRE'}
        prefix, manifest = 'passive_object_', 'passive-object-audio.json'
    elif appendage is not None:
        roots, prefix, manifest = set(appendage), 'appendage_', 'appendage-audio.json'
    elif active_status is not None:
        roots = set(active_status)
        prefix, manifest = 'active_status_', 'active-status-audio.json'
    elif default_weapon is not None:
        roots = set(default_weapon)
        prefix, manifest = 'default_weapon_', 'default-weapon-audio.json'
    elif emblem == 'window':
        # A2AB4D 打开镶嵌窗，A2AEA8 成功放入临时格；保留旧的应答声音包。
        roots = {'CLICK_BUTTON1', 'NAVATA_EMBLEM_MOVE'}
        prefix, manifest = 'emblem_window_v2_', 'emblem-window-audio.json'
    elif emblem:
        # 414FDF 在命令 214 成功后播放。
        roots = {'NAVATA_EMBLEM_OK'}
        prefix, manifest = 'emblem_', 'emblem-audio.json'
    elif avatar is not None:
        roots = set(avatar)
        prefix, manifest = 'avatar_', 'avatar-audio.json'
    elif stamina:
        # 425816..42582C 在通知 4 的体力值为 100 时播放。
        roots = {'STAMINA_RECOVER'}
        prefix, manifest = 'stamina_', 'stamina-audio.json'
    elif permanent:
        # 5AAC90 经 47F700 播放两类永久增长物品的 [use wav]。SP_GET 已在升级包内。
        roots = {'SP_UP_ITEM', 'ABILITY_UP_ITEM'}
        prefix, manifest = 'permanent_', 'permanent-audio.json'
    elif experience_book:
        # 5AACD0 城镇限制和四本经验书的 [use wav]。RECIPE_NOTICE 复用组队包样本。
        roots = {'EXPERIENCE_UP_ITEM', 'RECIPE_NOTICE'}
        prefix, manifest = 'experience_book_', 'experience-book-audio.json'
    elif experience:
        # 原 42C9BB..42C9C4 在 SP 余额增加时播放一次。
        roots = {'SP_GET'}
        prefix, manifest = 'experience_', 'experience-audio.json'
    elif tutorial:
        # 9EF093 漫画翻页，9EF267 播放开场音乐。
        roots = {'TUTORIAL', 'M_TUTORIAL'}
        prefix, manifest = 'tutorial_', 'tutorial-audio.json'
    elif quest:
        # 41697C 接取、9B018B 放弃、416BE5 达成和 416D16 交付共用 4498C0。
        roots = {'QUEST_ACCEPT', 'QUEST_ABANDON', 'QUEST_COMPLETE1', 'QUEST_COMPLETE2'}
        prefix, manifest = 'quest_', 'quest-audio.json'
    elif town_move:
        # 953F05 在地图落点通过检查后播放一次。
        roots = {'CLICK_MOVE'}
        prefix, manifest = 'town_move_', 'town-move-audio.json'
    elif channel:
        # B0C080 的刷新、频道格和确认按钮，A5D511 收到悄悄话。
        roots = {'CLICK_BUTTON1', 'BUTTON_02', 'BUTTON_04', 'CHAT_MESSAGE'}
        prefix, manifest = 'channel_', 'channel-audio.json'
    elif party:
        # A73170、A743B9、A6E48B、426535、426732、4268DC。两个名册标签引用同一 WAV。
        roots = {'COMMAND_SHOW', 'COMMAND_SELECT', 'PARTY_JOIN', 'PARTY_LEAVE'}
        prefix, manifest = 'party_', 'party-audio.json'
    elif quickslot:
        # 561EC6..561EDF 仅在技能指令封印实际改变时播放对应音效。
        roots = drag_tags | seal_tags
        prefix, manifest = 'quickslot_', 'quickslot-audio.json'
    elif throws:
        roots=set('R_WZ_MAGIC_MISSILE_READY R_WZ_MAGIC_MISSILE MAGIC_MISSILE FIRE_EXPLOSION_CREATE PR_SCATCH SMASHER SMASHER_CATCH SMASHER_HIT PR_STHROW DUPPER_HIT'.split())
        prefix, manifest = 'throw_', 'throw-audio.json'
    elif initial_skills:
        roots = {'R_SM_GUE', 'FT_HAMMER_KICK', 'FG_RISINGSHOT', 'R_GN_RISING_SHOT'}
        prefix, manifest = 'initial_skill_', 'initial-skill-audio.json'
    elif combat:
        roots, prefix, manifest = set(COMBAT.split()), 'combat_', 'combat-audio.json'
    elif dungeon_sounds is not None:
        roots, prefix, manifest = dungeon_sounds, 'dungeon_', 'dungeon-audio.json'
    else:
        roots = set((INTERFACE + ' ' + ACTION).split()) | set(town_tags(output / 'Script.pvf'))
        prefix, manifest = '', 'audio-resources.json'
    # 机关和怪物共用随机音效表。保留原 XML 缺失的子项记录，不用其他样本替换。
    missing_children = set() if dungeon_maps is not None or monster_hits or breakables is not None else None
    tags = resolve(xml, roots, missing_children=missing_children)
    if prefix:
        base = json.loads((shared_root / 'audio-resources.json').read_text('utf8'))
        for name in base['tags']:
            tags.pop(name, None)
    if dungeon_maps is not None:
        common = json.loads((output / 'dungeon-audio.json').read_bytes())
        for name in common['tags']:
            tags.pop(name, None)
    if emblem == 'window':
        # 频道已经提供 CLICK_BUTTON1，镶嵌窗口只增加独有的标签和声音。
        shared = json.loads((output / 'channel-audio.json').read_bytes())
        for name in shared['tags']:
            tags.pop(name, None)
    files = {npk.normalize(t.attrib['FILE']) for t in tags.values() if t.tag in ('EFFECT', 'AMBIENT')}
    overrides = {k: v for k, v in SAMPLE_OVERRIDES.items() if k in files}
    files = {overrides.get(path, path) for path in files}
    if dungeon_maps is not None:
        for dependency in (base, common):
            files.difference_update(name for p in dependency['packages'] for name in p['entries'])
    if permanent or experience_book or avatar is not None or default_weapon is not None or monster_hits or passive_hits or finale or active_status is not None or appendage is not None or passive_object or equipment_weapon is not None or item_drag or use_feedback or breakables is not None:
        for existing in shared_root.glob('*audio*.json'):
            if existing.name == manifest:
                continue
            other = json.loads(existing.read_bytes())
            files.difference_update(name for p in other.get('packages', []) for name in p.get('entries', []))
    if combat:
        files.difference_update(name for p in base['packages'] for name in p['entries'])
    # 刷新增量清单时只允许扩充原有目录。旧包必须能从同版来源逐字节重建。
    old_packages = {}
    if refresh_manifest and (breakables is not None or monster_hits or finale) and (output / manifest).is_file():
        old_packages = {p['path']: p for p in json.loads((output / manifest).read_bytes())['packages']}
    packages = []
    pick = npk.normalize(tags['ITEM_PICK'].attrib['FILE']) if item_drag else None
    move_sources = []
    seal_files = {npk.normalize(tags[name].attrib['FILE']) for name in seal_tags} if quickslot else set()
    split = False
    old_quest = None
    old_quest_tags = ['QUEST_ABANDON', 'QUEST_ACCEPT']
    for path in sorted((client / 'SoundPacks').glob('sounds_*.npk')):
        raw = npk.read_bytes(path)
        entries, _ = npk.parse(raw, key)
        selected = files.intersection(npk.normalize(e['path']) for e in entries)
        # 称号原包只有一条，按移动事件把各来源实际引用的 WAV 合为一个增量包。
        if item_drag and (moving := selected - {pick}):
            move_sources.append((path, moving))
            files.difference_update(moving)
            selected.difference_update(moving)
        if not selected:
            continue
        if len(selected) == len(entries):
            raise ValueError(f'whole source pack selected: {path}')
        target = 'SoundPacks/' + prefix + path.name
        parts = [(target, selected)]
        if channel:
            # 保留已经发布的频道按钮包。悄悄话单独重打包，旧目录和新目录得到相同清单。
            chat = {npk.normalize(tags['CHAT_MESSAGE'].attrib['FILE'])}
            if chat < selected:
                parts = [(target, selected - chat), ('SoundPacks/chatting_' + path.name, chat)]
        # 旧开发目录的拖动包不可覆盖。只有逐字节匹配原素材重建结果时才另建增量包。
        if seal_files and seal_files < selected and (output / target).is_file():
            drag = selected - seal_files
            original, _ = npk.rebuild(raw, key, include=drag)
            if (output / target).read_bytes() == original:
                parts = [(target, drag), ('SoundPacks/seal_' + path.name, seal_files)]
                split = True
        for name, group in parts:
            packed, plan = npk.rebuild(raw, key, include=group)
            previous = None
            old = old_packages.get(name)
            if old and set(old['entries']) < group and old['source_sha256'] == plan['before']['sha256']:
                previous, _ = npk.rebuild(raw, key, include=old['entries'])
                if npk.digest(previous) != old['sha256']:
                    raise ValueError(f'audio package manifest mismatch: {name}')
            if quest:
                # 只更新与原包重建结果逐字节一致的接取、放弃旧包及清单。
                paths = {npk.normalize(tags[t].attrib['FILE']) for t in old_quest_tags}
                if paths < group:
                    previous, _ = npk.rebuild(raw, key, include=paths)
                    old_quest = dict(path=name, sha256=npk.digest(previous),
                                     source_sha256=plan['before']['sha256'], entries=sorted(paths))
            # 范围持续扩大时按正文摘要建立新包，旧 NPK 保持原样；只刷新派生的挂载清单。
            if content_addressed:
                base_name = Path(name)
                name = base_name.with_name(base_name.stem + '_' + npk.digest(packed) + '.npk').as_posix()
                previous = None
            record = install(name, packed, previous=previous)
            record.update(source_sha256=plan['before']['sha256'], entries=sorted(group))
            if content_addressed:
                record['source'] = 'SoundPacks/' + path.name
            packages.append(record)
        files.difference_update(selected)
    missing_files = {}
    if files and (breakables is not None or monster_hits):
        # 记录 XML 有声明但原包缺 WAV 的项。保留其他样本，不以近似名称替换。
        missing_files = {name: t.attrib['FILE'] for name, t in tags.items()
                         if 'FILE' in t.attrib and npk.normalize(t.attrib['FILE']) in files}
        missing_roots.update(missing_files)
        roots.difference_update(missing_files)
        for name, original in missing_files.items():
            del tags[name]
            files.discard(npk.normalize(original))
    if files:
        raise ValueError(f'missing audio: {sorted(files)}')
    if move_sources:
        packed, entries = npk.combine_selected(move_sources, key)
        record = install('SoundPacks/item_move.npk', packed)
        record['sources'] = {npk.normalize(e['path']): e['source'] for e in entries}
        record['entries'] = sorted(record['sources'])
        packages.append(record)
    music = []
    for name, tag in sorted(tags.items()):
        if tag.tag == 'MUSIC':
            path = npk.normalize(tag.attrib['FILE'])
            source, = [p for p in (client / 'Music').glob('*.ogg') if 'music/' + p.name.lower() == path]
            music.append(dict(install('Music/' + source.name, source.read_bytes()), id=name))
    result = dict(database=install('audio.xml', xml), packages=packages, music=music,
                  roots=sorted(roots), tags=sorted(tags), sample_overrides=overrides)
    if missing_roots:
        result['missing_roots'] = sorted(missing_roots)
        # BEA420 的精确 ID 未命中与 BEB050 读取不到样本是两个出口。保留原清单格式。
        unknown = sorted(missing_roots - missing_files.keys())
        if unknown:
            print(manifest, '原始 audio.xml 未登记的 ID', unknown)
        for name in sorted(missing_files):
            print(manifest, '原包缺少所声明的样本', repr(name), missing_files[name])
    if missing_children:
        result['missing_children'] = sorted(missing_children)
        print('原始 audio.xml 未定义的子项', result['missing_children'])
    previous = None
    if old_quest:
        old = dict(result, roots=old_quest_tags, tags=old_quest_tags, packages=[old_quest])
        previous = (json.dumps(old, indent=2) + '\n').encode()
    if item_drag:
        # 仅允许从逐字节重建的单一 ITEM_PICK 清单升级，拒绝覆盖其他本地差异。
        old = dict(result, roots=['ITEM_PICK'], tags=['ITEM_PICK'],
                   packages=[p for p in packages if p['path'].startswith('SoundPacks/item_drag_')])
        old.pop('missing_roots', None)
        previous = (json.dumps(old, indent=2) + '\n').encode()
    if split:
        old = dict(result, roots=sorted(drag_tags), tags=sorted(drag_tags),
                   packages=[p for p in packages if p['path'].startswith('SoundPacks/quickslot_')])
        previous = (json.dumps(old, indent=2) + '\n').encode()
    if channel:
        # 只允许从完整匹配的频道原清单升级。
        old_tags = sorted(roots - {'CHAT_MESSAGE'})
        old = dict(result, roots=old_tags, tags=old_tags,
                   packages=[p for p in packages if p['path'].startswith('SoundPacks/channel_')])
        previous = (json.dumps(old, indent=2) + '\n').encode()
    install(manifest, (json.dumps(result, indent=2) + '\n').encode(), previous=previous)
    return result


def main():
    """使用本机已配置的 Citris-60 并输出本次选择数量。"""
    parser = argparse.ArgumentParser()
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--monster-hits', action='store_true', help='仅核对或增补怪物、攻击物件及其原生动作的声音')
    args = parser.parse_args()
    source = load_sources()['client']
    check = args.check
    if args.monster_hits:
        result = build(source, ROOT / 'dnf-client', check, monster_hits=True, refresh_manifest=not check)
        print({k: len(result[k]) for k in ('packages', 'music', 'tags')})
        return
    options_list = [{}, {'combat': True}, {'initial_skills': True}, {'throws': True}, {'quickslot': True}, {'party': True}, {'town_move': True}, {'quest': True}, {'experience': True}, {'experience_book': True}, {'permanent': True}, {'breakables': {'SHOUTING', 'CHARM_FIRE_USE', 'USE_DEBUFF'}, 'breakable_group': 'combat_items'}, {'stamina': True}, {'item_drag': True}, {'passive_object': True}, {'use_feedback': True}]
    if all((ROOT / 'dnf-client' / f'{group}-resources.json').is_file() for group in MONSTER_GROUPS):
        if all((ROOT / 'dnf-client' / f'{group}-resources.json').is_file() for group in MONSTER_ATTACK_GROUPS):
            options_list.append({'monster_hits': True})
        options_list.append({'finale': True})
    if all((ROOT / 'dnf-client' / f'{group}-resources.json').is_file() for group in PASSIVE_GROUPS):
        options_list.append({'passive_hits': True})
    for options in options_list:
        result = build(source, ROOT / 'dnf-client', check, **options)
        print({k: len(result[k]) for k in ('packages', 'music', 'tags')})


if __name__ == '__main__':
    main()
