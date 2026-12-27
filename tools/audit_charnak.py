"""沿 Charnak.wdm、任务迷宫、封印房、地图原行与动作引用复核斯顿雪域。"""
import argparse
import hashlib
import json
import re
from pathlib import Path

from audit_death_actions import placements, registry, relative
from audit_underfoot import ROOT, Archive, run_example, strings
from audio_resources import build as build_audio, registered_tags
from dungeon_resources import collect_maps
from monster_act_objects import script_dependencies, original_images
from noirpera_apc_audit import collect_apcs, parse
from noirpera_apc_resources import mounted_images
from version_manifest import load_sources

DATA = ROOT / 'dnf-client'
WORLD = 'worldmap/charnak.wdm'
OUT = ROOT / 'artifacts/charnak'

# 查理的波次、冰之心和玩具兵、拉比纳的雪崩及预警由虚表发起，不能只遍历 MAP 和 ACT。
# 867EB0、86A4F0、861F50、863DB0、862FD0。声音取同版 EXE 中的字符串和调用处。
NATIVE_MONSTERS = (1022, 1031, 1032, 1033, 50078)
NATIVE_OBJECTS = (8140, 30058, 30070, 30094, 30371, 30417, 30418, 30419, 30420, 30421, 30422, 30423, 30424, 30508, 30509,
                  30510, 30535, 30560, 30561, 30562, 40008, 48012, 48023, 48028, 48045, 48049, 48053, 50590)
NATIVE_FILES = (
    # 84E770 的投掷物和 84FB1A 的冰盾使用独立于 MOB 动作表的资源。
    'passiveobject/common/particle/icemissile.ptl',
    'common/commoneffect/animation/command.ani',
    'common/commoneffect/animation/commandreceive.ani',
    # 6BAD30 的两份附加粒子，正文内声明各自使用的 ANI。
    'passiveobject/common/particle/icemissileparticlelight.ptl',
    'passiveobject/common/particle/icemissileparticletail.ptl',
    'monster/goblin/animation_islandgoblin/chillingaura.ani',
    'monster/goblin/animation_islandgoblin/chillingauradamage.ani',
    # 6B6169 在墙面碰撞和落地附伤时分别取 Wall、Floor 系列。
    *(f'character/fighter/effect/animation/throwenemy/{kind}{i}.ani'
      for kind in ('wall', 'floor') for i in range(3)),
    'common/commoneffect/animation/itbitelayer.ani',
    'common/commoneffect/animation/sbitelayer.ani',
    'monster/spirit/wateranimation/die.ani',
    'monster/coldheart/particle/coldheartpiece.ptl',
    'monster/coldboy/particle/coldboykemuri.ptl',
    'monster/coldboy/particle/punchkemuri.ptl',
    'monster/coldboy/particle/dashkemuri.ptl',
    'monster/toy/particle/thunderbolt.ptl',
    'monster/toy/particle/toyparticle.ptl',
    'passiveobject/monster/toy/particle/dropbombtail.ptl',
    'passiveobject/monster/toy/animation/toyerasedust.ani',
    'passiveobject/monster/toy/animation/toyerasesmoke.ani',
    'passiveobject/monster/toy/animation/toyerasewave.ani',
    'monster/bantu/bmlanimation/bonethrow/skel-st.ani',
    'monster/bantu/bmlanimation/bonethrow/skel-at.ani',
    'monster/bantu/bmlanimation/specialballoon.ani',
    'monster/bantu/bmlanimation/chillingballoon.ani',
    'monster/bantu/bmlanimation/boneballoon.ani',
    'monster/bantu/bmlanimation/uppereffect/uppunch.ani',
    'monster/bantu/bmlanimation/beastaura/crystal.ani',
    'monster/bantu/bmlanimation/summon/shout.ani',
    'monster/bantu/bmlanimation/summon/auraobject.ani',
    'monster/bantu/bmlanimation/summon/magic.ani',
    'monster/bantu/bmlanimation/beastaura/target-r.ptl',
    'monster/bantu/bmlanimation/beastaura/target-g.ptl',
    'monster/bantu/bmlanimation/beastaura/effect-g.ptl',
    'monster/bantu/bmlanimation/beastaura/effect-r.ptl',
    'monster/bantu/beanimation/shaftballoon.ani',
    'monster/bantu/beanimation/specialballoon.ani',
    'monster/bantu/labinaanimation/avalancheballoon.ani',
    'monster/bantu/labinaanimation/specialballoon.ani',
)
NATIVE_AUDIO = set('''GOBLIN_COMMAND SHIELD_ICE WINDSHIELD_LOOP ICICLE_CREATE ICICLE_HIT ATK_WATER COLDBOY_APPEAR COLDBOY_INVOKE_02 COLDBOY_INVOKE_03 COLDBOY_INVOKE_04
    NORMALTOY_ERASER THROW_GRENADE_LOOP EXPENTOY_BUFF R_EXPENTOY_ATK R_CHEAPTOY_ATK R_NORMALTOY_DMG
    NANK_CRASH R_AMAZONES_DMG AMAZONES_DIE R_AMAZONES_ATK R_AMAZONES
    R_ICETIGER_DMG ICETIGER_DIE R_ICETIGER_ATK R_ICETIGER ICETIGER_DASH_HIT
    ICETIGER_DASH R_ICETIGER_DASHATK DDASH ICETIGER_JUMP R_ICETIGER_BITE HOLD
    BONE_HIT_01 BONE_HIT_02 THROW_BONE THROW_BONE_READY R_LOOGER_THROW_BONE R_LOOGER_ATK
    LOOGER_BUFF LOOGER_BUFF_VOICE LOOGER_SUMMON R_LOOGER_SUMMON_VOICE R_C_UPPER_HIT R_BANTU_BODYATK
    COLDBOY_BLIZZARD POWER_STEP COLDBOY_PUNCH_READY COLDBOY_PUNCH COLDBOY_ATK COLDBOY_DIE
    COLDBOY_DMG COLDBOY_RELEASE GIGANTIC_TYPHOON_UP THRON_HIT R_SNOW_SLIDE_VOICE
    R_EMRE_MOVINGATK R_LOOGER_UP R_LOOGER_DOWN R_LABINA_UP R_LABINA_DOWN R_SNOW_SLIDE R_BANTU AMAZONES ICETIGER STRONG_LOWKICK_SWING'''.split())
NATIVE_AUDIO.update(f'HEARTBEAT_{hp}_LOOP' for hp in range(20, 101, 20))
NATIVE_AUDIO.update('HIDDEN_' + letter + suffix for letter in 'ABCD' for suffix in ('', '_ATK', '_DMG', '_DIE'))


def digest(data):
    """统一记录实际读取的字节摘要，保留原 PVF 和项目宽屏 MAP 的差别。"""
    return hashlib.sha256(data).hexdigest()


def audit(census):
    """用正式地图库限定房间，按原行记录重复摆放以及任务房 APC 的领主标志。"""
    client = load_sources()['client']
    origin = Archive.open(client / 'Script.pvf')
    pvf = Archive.open(DATA / 'Script.pvf')
    tables = {k: registry(pvf, k) for k in ('dungeon', 'monster', 'aicharacter', 'passiveobject')}
    names = {k: strings(k) for k in tables}

    def label(kind, index):
        """找不到名称键时保留脚本路径。"""
        path = tables[kind][index]
        body = pvf.read(path).decode('cp949', 'replace')
        key = re.search(r'\[(?:name|minimum info)\]\s*<\d+::([^>]+)>', body)
        return names[kind].get(key[1], path) if key else path

    entries = re.search(rb'\[dungeon\](.+?)\[/dungeon\]', origin.read(WORLD), re.S)[1].split()
    roots, apcs, summary, maps = set(NATIVE_FILES), {}, {}, {}
    for ident, quest in zip(entries[::2], entries[1::2], strict=True):
        dungeon = int(ident)
        data = census['dungeons'][str(dungeon)]
        if data['errors'] or data['layouts'] < data['mazes']:
            raise ValueError(data)
        mobs, objects, characters = set(), set(data['gates']), set()
        rooms = sorted(set(data['rooms'] + data['seals'] + data['specified']))
        for room in rooms:
            path = census['maps'][str(room)]['path']
            body = pvf.read(path).decode('cp949', 'replace')
            rows = list(placements(body))
            mobs.update(n for k, n in rows if k == 'monster')
            objects.update(n for k, n in rows if k == 'passiveobject')
            actors = []
            for block in re.findall(r'\[ai character\](.*?)\[/ai character\]', body, re.S):
                tokens = iter(block.split())
                for row in zip(*([tokens] * 8), strict=True):
                    n = int(row[0])
                    characters.add(n)
                    apcs[n] = tables['aicharacter'][n]
                    actors.append([n, row[4], row[5]])
            traps = [list(map(int, parts)) for parts in
                     re.findall(r'`\[trap\]`\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(-?\d+)', body)]
            roots.update(tables['passiveobject'][t[0]] for t in traps)
            maps[room] = dict(path=path, rows=rows, apcs=actors, traps=traps)
        # 两类活动的开关分别核对。声明进入资源闭包，并不代表本房启用。
        script = pvf.read(tables['dungeon'][dungeon])
        events = {tag.decode(): list(map(int, body.split())) for tag, body in
                  re.findall(rb'\[(event monster2?)\](.+?)\[/\1\]', script, re.S)}
        roots.update(tables['monster'][i] for i in mobs)
        roots.update(tables['monster'][row[2]] for row in events.values())
        roots.update(tables['passiveobject'][i] for i in objects)
        summary[dungeon] = dict(name=label('dungeon', dungeon), quest=int(quest), events=events,
                                layouts=data['layouts'], mazes=data['mazes'], rooms=rooms, seals=data['seals'],
                                monsters={i: label('monster', i) for i in sorted(mobs)},
                                apcs={i: label('aicharacter', i) for i in sorted(characters)},
                                objects=sorted(objects))

    roots.update(tables['monster'][i] for i in NATIVE_MONSTERS)
    roots.update(tables['passiveobject'][i] for i in NATIVE_OBJECTS)
    images, scripts, missing = script_dependencies(
        pvf, roots, tables['passiveobject'], tables['monster'], include_mob_throws=True)
    apc = collect_apcs(pvf, apcs, [], [])
    pending = [k for k in scripts if k.endswith('.mob')]
    while pending:
        owner = pending.pop()
        for name in re.findall(rb'`([^`]+\.ai)`', pvf.read(owner), re.I):
            path = relative(owner, name.decode('cp949'))
            if path not in pvf.by_path:
                missing.add((owner, 'PVF', path))
            elif path not in scripts:
                scripts[path] = digest(pvf.read(path))
                pending.append(path)
    scripts.update(apc['scripts'])
    for path in [WORLD, *(tables['dungeon'][i] for i in summary), *(r['path'] for r in maps.values())]:
        scripts[path] = digest(pvf.read(path))
    images = set(images) | set(apc['images'])
    # 99348F → 99AAB0 → A03AD0 使用任务提示原图。44072B 的 Reward.img 已由结算资源挂载。
    images.update(('sprite/interface/mission/missiontitle.img', 'sprite/interface/mission/missioncomment.img'))
    available = registered_tags((client / 'audio.xml').read_bytes())
    tags = set(NATIVE_AUDIO) | set(apc['sound_tags'])
    for path in scripts:
        raw = pvf.read(path)
        if path.endswith('.ani'):
            for frame in parse(raw)['frames']:
                tags.update(p['value']['value']['text'] for p in frame['parameters'] if p['code'] == 16)
        else:
            text = raw.decode('cp949', 'replace')
            tags.update(t for t in re.findall(r'`([A-Za-z0-9_]+)`', text) if t in available)
            # BEA139 在实际调用时查表，原 XML 缺失的名称也必须登记，否则客户端会报未挂载。
            # 只从显式声音字段提取，其他反引号值可能是枚举或路径。
            for field in re.findall(r'\[(?:sound|play sound|hit wav|(?:attack|damage|appear|die|ambient) sound)\]([^\[]+)', text, re.I):
                tags.update(re.findall(r'`([A-Za-z0-9_]+)`', field))
    # 公共 CNAIMonster 状态入口同时服务非雪域实例。只补所用四项的声音，其他副本不并入地图审计。
    common = set()
    for row in (ROOT / 'docs/pvf-script/evidence/monster-behavior.tsv').read_text().splitlines():
        index, _, kind, *_ = row.split('\t')
        if kind == 'CNAIMonster':
            raw = pvf.read(tables['monster'][int(index)])
            common.update(t.decode('ascii') for t in re.findall(
                rb'\[(?:attack|appear|ambient|die) sound\]\s*`([^`]+)`', raw, re.I))
    tags.discard('')
    mounted = mounted_images(DATA, exclude='dungeon-charnak')
    for manifest in ('dungeon-entry', 'item-info'):
        data = json.loads((DATA / f'{manifest}-resources.json').read_bytes())
        mounted.update(r['path'] for package in data['packages'] for r in package['entries'])
    audio = set()
    for path in DATA.glob('*audio*.json'):
        if path.name != 'charnak-audio.json':
            audio.update(json.loads(path.read_bytes()).get('tags', []))
    patterns = sorted(path for path in images if '%' in path)
    need = images - mounted - set(patterns)
    absent = need.difference(original_images(client)) if need else set()
    return dict(dungeons=summary, maps=maps, scripts=scripts, apcs=apc['apcs'],
                exe_sha256=digest((ROOT / 'raw-exe/DNF.exe').read_bytes()),
                original_pvf=digest(origin.data), pvf=digest(pvf.data),
                modified=sorted(k for k in scripts if origin.read(k) != pvf.read(k)),
                missing=sorted(missing), missing_apc=apc['missing'], images=sorted(images),
                patterns=patterns, missing_images=sorted(absent), extra_images=sorted(need - absent),
                extra_audio=sorted((tags | common) - audio), tags=sorted(tags), common=sorted(common))


def verify_combat_scripts(rows, scripts):
    """实际创建的对象及召唤物必须存在于本区已核对的脚本清单。"""
    # 逐次对照实际发射、末动作、投掷表及召唤。单独遍历 [CREATE PASSIVEOBJECT] 会漏掉原生分派。
    plays = [play for row in rows for play in
             [row['natural'], *row.get('reactions', []), *(p for slot in row['slots'] for p in slot['plays'])]]
    spawned = {i for play in plays for i in play['summoned']}
    created = {item[0] for play in plays for item in play['objects']}
    created.update(i for play in plays for i in play['last_actions'] + play['throw_slots'])
    pvf = Archive.open(DATA / 'Script.pvf')
    scripts = set(scripts)
    for name, indices in (('monster', spawned), ('passiveobject', created)):
        table = registry(pvf, name)
        uncovered = [(i, table.get(i)) for i in sorted(indices) if table.get(i) not in scripts]
        if uncovered:
            raise ValueError((name, '房间回放生成的对象缺少脚本依赖', uncovered))


def combat_table(report, combat):
    """关联房间实测、脚本路径和怪物工厂虚表。把自然选招与强制回放的输出分列。"""
    rtti = {int(row[0]): row for row in
            (line.split('\t') for line in (ROOT / 'docs/pvf-script/evidence/monster-behavior.tsv')
             .read_text().splitlines()) if row[0].isdigit()}
    data = json.loads(json.dumps(report))
    lines = ['DGN\tMAP\t行\t编号\t等级\t类型\t原名\t脚本\tRTTI\t构造\t虚表\t+194\t+238\t+60C\t自然进入的攻击或APC状态\t双向回放攻击槽\t双向回放含攻击框\t双向回放物件\t双向回放召唤怪物\t允许受击与调整血量时的攻击槽\t两组选招中未观察到的槽\t未启用的槽\t角色损血的场次']

    def numbers(items):
        """保留编号零，空集合写短横线。"""
        return ','.join(map(str, sorted(set(items)))) or '-'

    rows = [json.loads(line) for line in combat.read_text().splitlines()]
    cases = json.loads(combat.with_name('cases.json').read_bytes())
    if sorted(row['case'] for row in rows) != sorted(cases):
        raise ValueError('战斗记录与建房样本不符')
    verify_combat_scripts(rows, report['scripts'])
    for row in sorted(rows, key=lambda r: r['case']):
        d, _, _, i, _, kind = row['case']
        actor = kind >= 5
        name = data['dungeons'][str(d)]['apcs' if actor else 'monsters'][str(i)]
        template = ([data['apcs'][str(i)]['path']] + ['-'] * 6 if actor else
                    [rtti[i][j] for j in (1, 2, 3, 4, 5, 6, 13)])
        natural = {s for play in [row['natural'], *row['probes']] for s in play['states']}
        trials = row.get('reactions', [])
        reactions = {s for play in trials for s in play['states']}
        slots = row['slots']
        missing = {s['slot'] for s in slots} - natural - reactions
        plays = [p for slot in slots for p in slot['plays']]
        if len(plays) != len(slots) * 2 or any(not p['exited'] for p in plays):
            raise ValueError((row['case'], '攻击未结束或朝向缺失'))
        lines.append('\t'.join(map(str, [
            *row['case'], name, *template, numbers(natural), numbers(s['slot'] for s in slots),
            numbers(s['slot'] for s in slots if all(p['attack_boxes'] for p in s['plays'])),
            numbers(obj[0] for p in plays for obj in p['objects']),
            numbers(i for p in plays for i in p['summoned']),
            numbers(reactions), numbers(missing), numbers(s['slot'] for s in slots if not s['enabled']),
            sum(p['player_hp_loss'] > 0 for p in trials) if trials else '-'])))
    return '\n'.join(lines) + '\n'


def main():
    """复用原版 NPK 的选项重打包工具，缺失声明留档，不从邻近目录补图。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--census', type=Path)
    parser.add_argument('--combat', type=Path, help='从已执行的 combat.jsonl 生成本次回放表，保留最初两组基准')
    parser.add_argument('--pack', action='store_true')
    options = parser.parse_args()
    report = audit(json.loads(options.census.read_bytes()) if options.census else run_example('dungeon_object_audit'))
    OUT.mkdir(exist_ok=True, parents=True)
    (OUT / 'audit.json').write_text(json.dumps(report, ensure_ascii=False, sort_keys=True, indent=2) + '\n')
    if options.combat:
        (OUT / 'charnak.tsv').write_text(combat_table(report, options.combat), encoding='utf8')
    print({k: report[k] for k in ('missing', 'missing_apc', 'missing_images', 'extra_images', 'extra_audio')})
    if options.pack:
        client = load_sources()['client']
        if report['extra_images']:
            collect_maps(client, DATA, set(report['extra_images']), report['scripts'], 'charnak',
                         refresh_manifest=True, package_name='dungeon_charnak_{sha256}')
        if report['extra_audio']:
            build_audio(client, DATA, False, breakables=set(report['extra_audio']),
                        breakable_group='charnak', refresh_manifest=True, content_addressed=True)


if __name__ == '__main__':
    main()
