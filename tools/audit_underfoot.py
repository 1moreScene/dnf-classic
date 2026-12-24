"""沿世界地图 11 暗黑城四个副本的实际 MAP、MOB、OBJ 引用生成可复核清单。"""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive
from reference_ani import parse
from audit_death_actions import registry, relative

DUNGEONS = (33, 34, 36, 37)
EXTENSIONS = r'mob|obj|act|ptl|ani|atk|ai|equ|aic|key'
# 原音频常量与调用点见 underfoot-mechanisms-exe.json；来源 XML 不存在的标签不替换。
# 6BA750 的 +118，DCA5A0 对应投掷头骨碎裂。
NATIVE_SOUNDS = set('SKULL_BREAK R_EXPELLER_ALIVE CONDITION_HASTE CONDITION_SLOW SUPERARMOR STAFF_HIT R_DEFEN_GUARD_LAUGH FIRE_GUARD_LAUGH SSTAR_HIT BRICK_BREAK LIGHT_GUARD_SHINE R_ICE_GUARD HAMMER_KING_01 HAMMER_KING_02 HAMMER_KING_03 HAMMER_KING_CRASH R_HAMMER_KING SIZZLE_HIT TAU_GROUND_HIT ENERGY_CHARGE QUICK_TURN SIZZLE_CREATE UPPER_HIT ICE_BLESS_HIT B_HORSE_WALK B_HORSE_RUN R_B_HEADLESS B_HEADLESS_LANCE B_SQUARESWDA BR_BGLOVEC R_B_HEADLESS_AMB R_B_HEADLESS_DMG R_B_HEADLESS_DIE B_FLATANY_01 DINGO_ATK DINGO_SWORD DINGO_ATK_SHIELD DINGO_GUARD R_HUMFRI_ATK HUMFRI_IRONHAMMER'.split())


# CNDrake 7E4F1B…7E4F84、7E42EB，图形资源由 monster_act_objects 独立追踪。
NATIVE_SOUNDS.update(('DEATH_DRAGON', 'R_DEATH_DRAGON_ATK', 'R_DEATH_DRAGON_DMG',
                      'DEATH_DRAGON_DIE', 'DEATH_BREATH_LOOP'))


def run_example(name, *args):
    """调用当前 Rust 正式解析器，保留任务迷宫、指定房与封印房的真实范围。"""
    return json.loads(subprocess.check_output([
        'cargo', 'run', '--locked', '--offline', '-q', '-p', 'dnf-game',
        '--example', name, '--', *map(str, args)], cwd=ROOT))


def strings(kind):
    """名称仅来自原客户端 Strings；缺失时保留脚本中的原引用键。"""
    path = ROOT / 'dnf-client/Strings' / f'{kind}.txt'
    return dict(line.split('>', 1) for line in path.read_text(
        encoding='gb18030', errors='replace').splitlines() if '>' in line)


def audit(census, catalog):
    """追踪声明引用和固定编号创建，静态闭包不作为实际机制运行成功的证明。"""
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    tables = {k: registry(pvf, k) for k in ('monster', 'passiveobject', 'dungeon', 'aicharacter')}
    labels = {k: strings(k) for k in tables}
    sources, placements = set(), defaultdict(list)
    summaries = {}

    def label(kind, index):
        """保留无 name 标签的 OBJ 和无本地化文本的脚本原名。"""
        path = tables[kind][index]
        text = pvf.read(path).decode('cp949', 'replace')
        key = re.search(r'\[(?:name|minimum info)\]\s*<\d+::([^>]+)>', text)
        return labels[kind].get(key[1], key[1]) if key else path

    for dungeon in DUNGEONS:
        d = census['dungeons'][str(dungeon)]
        rooms = sorted(set(d['rooms'] + d['specified'] + d['seals']))
        mobs, objects = set(), set(d['gates'])
        for room in rooms:
            m = census['maps'][str(room)]
            objects.update(row[0] for row in m['regular'])
            objects.update(row['index'] for row in m['special'])
            sources.add(m['path'])
            # 正式建房结果含四种人数及任务条件行；保留原行号和出生类型。
            spawn = catalog['spawns'].get(str(room))
            if spawn:
                for size, rows in enumerate(spawn[1], 1):
                    for row, index, level, kind in rows:
                        group = 'aicharacter' if kind in (5, 8) else 'monster'
                        mobs.add((group, index))
                        placements[group, index].append([dungeon, room, size, row, level, kind])
            else:
                # 任务/封印房可能不在 WDM 普通建房样本内，原始声明仍必须列入审计。
                text = pvf.read(m['path']).decode('cp949', 'replace')
                from audit_death_actions import placements as raw_placements
                mobs.update((k, i) for k, i in raw_placements(text) if k == 'monster')
        sources.update(tables[k][i] for k, i in mobs)
        sources.update(tables['passiveobject'][i] for i in objects)
        summaries[dungeon] = dict(name=label('dungeon', dungeon), maps=rooms,
                                  monsters=[[k, i, label(k, i)] for k, i in sorted(mobs)],
                                  objects=sorted(objects), layout_errors=d['errors'])
    todo, visited, missing, edges, images = list(sorted(sources)), {}, set(), set(), set()
    native = json.loads((ROOT / 'docs/pvf-script/evidence/underfoot-native-sources.json').read_bytes())
    todo.extend(row['file'] for row in native)
    while todo:
        path = todo.pop()
        if path in visited:
            continue
        if path not in pvf.by_path:
            missing.add(path)
            continue
        raw = pvf.read(path)
        visited[path] = hashlib.sha256(raw).hexdigest()
        if path.endswith('.ani'):
            images.update('sprite/' + row['text'].lower().replace('\\', '/').removeprefix('sprite/')
                          for row in parse(raw, image_table_only=True)['image_paths'] if row['text'])
            continue
        text = raw.decode('cp949', 'replace')
        for name in re.findall(r'`([^`]+\.(?:' + EXTENSIONS + r'))`', text, re.I):
            child = relative(path, name)
            absolute = name.lower().replace('\\', '/')
            if path.endswith('.aic') and absolute.endswith(('.ai', '.key')):
                child = relative(path, ('ai/' if absolute.endswith('.ai') else 'key/') + absolute)
            elif absolute.endswith('.equ'):
                child = 'equipment/' + absolute
            if child not in pvf.by_path and absolute in pvf.by_path:
                child = absolute
            edges.add((path, child))
            todo.append(child)
        for command, group in (('CREATE PASSIVEOBJECT', 'passiveobject'), ('SUMMON MONSTER', 'monster')):
            for block in re.findall(r'\[' + command + r'\](.*?)\[/' + command + r'\]', text, re.S | re.I):
                number = re.search(r'\[INDEX\]\s*(?:\[RANDOM SELECT\]([\s\d]+)|(\d+))', block, re.I)
                if not number:
                    raise ValueError(f'{path}: 未解析的 {command} 编号')
                for index in map(int, (number[1] or number[2]).split()):
                    child = tables[group][index]
                    edges.add((path, child))
                    todo.append(child)
        for index in re.findall(r'`\[passive object index\]`\s*(\d+)', text, re.I):
            child = tables['passiveobject'][int(index)]
            edges.add((path, child))
            todo.append(child)
    mounted = set()
    from verify_client_resources import DUNGEON_IMAGES
    manifests = {f'{group}-resources.json' for group in DUNGEON_IMAGES}
    for source in ('crates/client/src/dungeon.rs', 'crates/client/src/dungeon/combat.rs'):
        manifests.update(re.findall(r'assets\.mount\("([^"]+\.json)"\)', (ROOT / source).read_text()))
    for file in sorted(manifests):
        path = ROOT / 'dnf-client' / file
        if file == 'dungeon-underfoot-resources.json' and not path.exists():
            continue
        manifest = json.loads(path.read_bytes())
        mounted.update(row['path'].lower().replace('\\', '/')
                       for package in manifest.get('packages', []) for row in package['entries'])
    return dict(exe_sha256=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                pvf_sha256=hashlib.sha256(pvf.data).hexdigest(), dungeons=summaries,
                scripts=visited, edges=sorted(edges), missing=sorted(missing),
                images=sorted(images), unmounted_images=sorted(p for p in images - mounted if '%' not in p),
                formatted_images=sorted(p for p in images if '%' in p),
                counts=dict(Counter(Path(p).suffix for p in visited)),
                scope='声明及已登记原生隐式根的引用闭包；不证明机制和命中已运行')


def native_inventory(report):
    """执行两个原工厂并读 RTTI 与虚表；只证明分派及回调地址，不声称回调机制已重写。"""
    from dungeon_object_audit import original
    from monster_reaction_evidence import Constructors
    from test_monster_slot_evidence import dispatch
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    machine = Constructors()
    monsters = {}
    for index in sorted({i for d in report['dungeons'].values() for k, i, _ in d['monsters'] if k == 'monster'}):
        fields = dispatch(machine, index)
        table = int(fields[2], 16)
        monsters[index] = dict(zip(('class', 'constructor', 'vtable', 'update', 'state', 'ai'), fields))
        monsters[index]['attack_success'] = f'{machine.read(table + 0x268):x}'
        monsters[index]['contact'] = f'{machine.read(table + 0x278):x}'
    constructors, describe, word = original()
    objects = {}
    for index, path in registry(pvf, 'passiveobject').items():
        if path not in report['scripts']:
            continue
        name, map_object, table = describe(constructors[index])
        objects[index] = dict(path=path, constructor=constructors[index], class_name=name,
                              map_object=map_object, vtable=f'{table:x}',
                              update=f'{word(table + 0x194):x}', state=f'{word(table + 0x238):x}',
                              attack_success=f'{word(table + 0x268):x}')
    return dict(exe_sha256=report['exe_sha256'], pvf_sha256=report['pvf_sha256'],
                dungeons=list(DUNGEONS), monsters=monsters, objects=objects,
                scope='原版工厂执行、RTTI 和回调指针；不等同于原版战斗回放或当前项目实现覆盖率')


def main():
    """允许复用同一轮正式解析结果，输出正文含原文件摘要及明确的证据范围。"""
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument('--census', type=Path)
    args.add_argument('--catalog', type=Path)
    args.add_argument('--output', type=Path, default=ROOT / 'artifacts/underfoot/audit.json')
    args.add_argument('--pack', action='store_true', help='从本地 Citris-60 重打包未挂载 IMG')
    args.add_argument('--native-output', type=Path, help='导出原生工厂、RTTI 与回调指针')
    options = args.parse_args()
    census = json.loads(options.census.read_bytes()) if options.census else run_example('dungeon_object_audit')
    catalog = json.loads(options.catalog.read_bytes()) if options.catalog else run_example(
        'dungeon_catalog', 'dnf-client/Script.pvf', '--battle', '--all-quests')
    result = audit(census, catalog)
    if options.pack:
        from audio_resources import build as build_audio
        from version_manifest import load_sources
        build_audio(load_sources()['client'], ROOT / 'dnf-client', False, breakables=NATIVE_SOUNDS, breakable_group='underfoot', content_addressed=True, refresh_manifest=True)
        from dungeon_resources import collect_maps
        from version_manifest import load_sources
        images = set(result['unmounted_images'])
        old = ROOT / 'dnf-client/dungeon-underfoot-resources.json'
        if old.exists():
            images.update(json.loads(old.read_bytes())['image_candidates'])
        if images:
            collect_maps(load_sources()['client'], ROOT / 'dnf-client', images, result['scripts'],
                         'underfoot', True, package_name='dungeon_underfoot_{sha256}')
            result = audit(census, catalog)
    options.output.parent.mkdir(parents=True, exist_ok=True)
    options.output.write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n', encoding='utf8')
    if options.native_output:
        options.native_output.parent.mkdir(parents=True, exist_ok=True)
        options.native_output.write_text(json.dumps(native_inventory(result), ensure_ascii=False, indent=2) + '\n', encoding='utf8')
    print({d: (r['name'], len(r['maps']), len(r['monsters']), len(r['objects']))
           for d, r in result['dungeons'].items()})
    print(result['counts'], '原档缺失', result['missing'], '未挂载 IMG', result['unmounted_images'])


if __name__ == '__main__':
    main()
