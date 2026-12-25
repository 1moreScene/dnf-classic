"""从 Citris-60 的 7C22C0 分派和实际装备构造调用取出常驻外观，重封动作需要的 IMG。"""
import argparse
import collections
import json
import posixpath
import re

from monster_reaction_evidence import Archive, Constructors, ROOT
from dungeon_resources import collect_maps
from town_area_resources import load_sources, parse, sha

OUTPUT = ROOT / 'crates/game/src/dungeon/battle/monster_equipment.rs'
CLIENT = ROOT / 'dnf-client'
# 仅跟踪已确认装配 EQU 的构造入口。包含构造器直接调用和经 +6EC 调用的初始化函数。
DIRECT = {
    0x847F90, 0x84DAA0, 0x852E40, 0x83DA60, 0x83EFF0, 0x83E6E0, 0x8422D0, 0x845F70,
    0x844A70, 0x83AAA0, 0x83D080, 0x7FC3C0, 0x808130, 0x7DE710, 0x82C740, 0x82C960,
    0x82C7C0, 0x82C890, 0x7E4F00, 0x7DBC70, 0x85E140, 0x84AD00, 0x8585A0, 0x85A7B0, 0x7D3520,
    0x860D60, 0x7D3D90, 0x84CDB0, 0x840A80, 0x7DB400, 0x7DB520, 0x7DB5C0, 0x7DB690,
}
INITIALIZERS = {
    0x84CC50, 0x850970, 0x84B010, 0x84B090, 0x84B110, 0x807B00, 0x807C80, 0x807F10,
    0x850BE0, 0x850DC0, 0x7FEED0, 0x81DE90, 0x81DD60, 0x81DBE0, 0x8140A0, 0x7DEA90,
    0x7DE8E0, 0x7DEC40, 0x84AC40, 0x83D470, 0x7F52F0, 0x7DBBC0, 0x7E8A50, 0x7E8AD0, 0x850FA0,
    0x814240, 0x814160, 0x81DFC0, 0x809BD0, 0x808080, 0x8144D0, 0x814580, 0x814630,
    0x814860, 0x8147B0, 0x814910, 0x8146F0, 0x8143B0, 0x814440, 0x814320, 0x84CE40, 0x84D0B0,
}


def equipment(machine, entry):
    """读 push 和局部路径表的实际宽字符串。守卫共用 FEA578 的八个槽位。"""
    code = machine.code(entry)
    for n, (address, op, operand) in enumerate(code):
        if op not in ('mov', 'push'):
            continue
        value = operand.split(', ')[-1]
        if not re.fullmatch('0x[0-9a-f]+', value):
            continue
        ptr = int(value, 16)
        pointers = ([machine.read(ptr + n) for n in range(0, 32, 4)] if ptr == 0xfea578 else [ptr])
        for p in pointers:
            if not 0xd00000 <= p < 0xf00000:
                continue
            raw = bytes(machine.cpu.mem_read(p, 256))
            name = raw.decode('utf-16-le', 'replace').split('\0')[0].lower()
            if name.startswith('monster/') and name.endswith('.equ'):
                # 8151D0 的最后两个参数覆盖 EQU 的 variation。守卫表由寄存器传入路径。
                variation = None
                if ptr == 0xfea578:
                    args = [int(v) for _, inst, v in code[n:] if inst == 'push' and v.isdigit()]
                    variation = (args[1], args[0])
                elif address in (0x8141fe, 0x8142de):
                    variation = (0, 0)
                elif entry == 0x84ad00 and address != 0x84aed4:
                    variation = (int(code[n-2][2]), None)
                yield address, name, variation


def collect(pvf):
    """执行原版工厂，根据最终虚表和实际继承链找出装备。特殊分支只保留满足条件的路径。"""
    machine = Constructors()
    result = collections.defaultdict(list)
    names = re.findall(rb'(?m)^\s*(\d+)\s+`([^`]+)', pvf.read('monster/monster.lst'))
    for number, path in sorted(names, key=lambda row: int(row[0])):
        index = int(number)
        machine.selected = None
        machine.call(0x7c22c0, 0, index, 18, 0, 0)
        if not machine.selected:
            continue
        _, ctor = machine.selected
        entries = []
        tables = []
        for _, op, arg in machine.code(ctor):
            if op == 'mov' and re.fullmatch(r'dword ptr \[e[sd]i\], 0x(?:e[0-9a-f]|df)[0-9a-f]{4}', arg):
                tables.append(int(arg.split(', ')[1], 16))
            if op == 'call' and arg.startswith('0x'):
                target = int(arg, 16)
                if target in DIRECT:
                    entries.append(target)
                # 7B7AA0 等基类构造只沿实际直接调用向下取一层。
                if 0x7b0000 <= target < 0x7c22c0:
                    entries.extend(int(v, 16) for _, instruction, v in machine.code(target)
                                   if instruction == 'call' and v.startswith('0x') and int(v, 16) in DIRECT)
        if tables:
            init = machine.read(tables[-1] + 0x6ec)
            if init in INITIALIZERS:
                entries.insert(0, init)
        if not entries:
            continue
        mob = pvf.read('monster/' + path.decode('cp949').replace('\\', '/').lower())
        parts = []
        for entry in dict.fromkeys(entries):
            # 807B1E 与 807C9E 检查模板号，派生的完整主体不再穿父类的四个部件。
            if (entry == 0x807B00 and index == 50008) or (entry == 0x807C80 and index != 32):
                continue
            for address, file, variation in equipment(machine, entry):
                if address == 0x83dcf3 and not re.search(rb'\[int data\]\s+[1-9]', mob):
                    continue
                if address == 0x84ae8b and index != 0xc396:
                    continue
                if variation and variation[1] is None:
                    variation = (variation[0], int(index == 0xc396))
                parts.append((file, variation))
        if parts:
            result[tuple(entries), tuple(parts)].append(index)
    return result


def source(groups):
    """运行时只保留原版分派结果，地址供复核，路径相对 equipment.lst。"""
    lines = ['//! 由 tools/monster_equipment.py 根据 Citris-60 构造器生成。', '',
             '/// 7C22C0 派生类安装的外观，不改变 MOB 的属性和攻击资料。', '#[rustfmt::skip]',
             "pub(super) fn paths(index: u16) -> &'static [(&'static str, Option<[u32; 2]>)] {", '    match index {']
    for (entries, parts), ids in groups.items():
        lines.append('        ' + ' | '.join(map(str, ids)) + ' => &[ // ' + ', '.join(f'{v:X}' for v in entries))
        for path, variation in parts:
            arg = 'None' if variation is None else f'Some({list(variation)})'
            lines.append(f'            ("{path}", {arg}),')
        lines.append('        ],')
    return '\n'.join(lines + ['        _ => &[],', '    }', '}', ''])


def dependencies(pvf, groups):
    """从同部位最后穿入的 EQU 逐层取动作。只有 PVF 实际存在的 ANI 才能产生绘制层。"""
    scripts, images = {}, set()

    def read(path):
        """记录 EQU 和 ANI 的原始脚本摘要。"""
        data = pvf.read(path)
        scripts[path] = sha(data)
        return data

    def motions(owner, data, variation=None):
        """主体与部件共用逐段读取，保留重复的动作标签。"""
        for tag, body in re.findall(rb'(?ms)^\[([^]]+)\](.*?)(?=^\[|\Z)', data):
            if tag not in (b'waiting motion', b'move motion', b'sit motion', b'down motion',
                           b'damage motion 1', b'damage motion 2', b'attack motion'):
                continue
            for raw in re.findall(rb'`([^`]+\.ani)`', body, re.I):
                ani = raw.decode('cp949').replace('\\', '/').lower()
                path = posixpath.normpath(posixpath.join(posixpath.dirname(owner), ani))
                if path not in pvf.by_path:
                    continue
                for item in parse(read(path))['image_paths']:
                    if item['text']:
                        key = item['text'].lower().replace('\\', '/')
                        images.add('sprite/' + (key % variation if '%' in key else key))

    names = {int(i): 'monster/' + p.decode('cp949').lower().replace('\\', '/')
             for i, p in re.findall(rb'(?m)^\s*(\d+)\s+`([^`]+)', read('monster/monster.lst'))}
    for (_, parts), ids in groups.items():
        for index in ids:
            owner = names[index]
            motions(owner, read(owner))
        slots = {}
        for name, variation in parts:
            owner = 'equipment/' + name
            data = read(owner)
            slot = re.search(rb'\[equipment type\]\s+`([^`]+)`', data)[1]
            if variation is None and (match := re.search(rb'\[variation\]\s+(\d+)\s+(\d+)', data)):
                variation = tuple(map(int, match.groups()))
            slots[slot] = owner, data, variation
        for owner, data, variation in slots.values():
            motions(owner, data, variation)
    # 85650B、85AC57、85ACA3 在运行中换装，不能覆盖构造时穿戴的同槽部件。
    for name in ('bloodteeth', 'heart_50down', 'heart_glow_eyes'):
        owner = f'equipment/monster/lugaru/{name}.equ'
        for raw in re.findall(rb'`([^`]+\.ani)`', read(owner), re.I):
            path = posixpath.join(posixpath.dirname(owner), raw.decode('ascii').lower())
            if path in pvf.by_path:
                images.update('sprite/' + i['text'].lower() for i in parse(read(path))['image_paths'] if i['text'])
    # 85822D、844524、84486C 的独立动画和 844E56 的粒子对象。
    paths = ['common/commoneffect/animation/enchant.ani',
             'passiveobject/common/animation/earthquake.ani',
             'monster/tau/metacowanimation/laserattackmagiccircle.ani',
             'monster/tau/metacowanimation/tauunbreakableeffect.ani']
    # 80D170、80D320 卸装时消费派生类持有的粒子。普通驱逐者已由暗黑城清单挂载。
    for owner in ('monster/tau/particle/firebreath.ptl',
                  'monster/soldier/particle/axeexpellerbrokenparts.ptl'):
        for raw in re.findall(rb'`([^`]+\.ani)`', read(owner), re.I):
            paths.append(posixpath.join(posixpath.dirname(owner), raw.decode('ascii').lower()))
    for path in paths:
        images.update('sprite/' + i['text'].lower() for i in parse(read(path))['image_paths'] if i['text'])
    for group in ('monsters', 'summons', 'monster-height'):
        report = json.loads((CLIENT / f'dungeon-{group}-resources.json').read_bytes())
        images.difference_update(report['image_candidates'])
    return images, scripts


def vilmark_audio(refresh):
    """只收集派生回调显式使用的原音效，循环组和一次性播放共用 audio.xml。"""
    from audio_resources import build as build_audio
    tags = set(('ROBOT_ALERT_LOOP ROBOT_CLICK_LOOP BLOODGARU_SLAYER AURA_DEFEND GOBLIN_SUICIDAL '
                'FLAMETHROWER_LOOP TAU_RUSH_LOOP AURA_FURY STONE_LASER_FIRE '
                'R_HYPER_TAU_ATK ROBOT_SUMMON_MONSTER BEFORE_THUNDER ROBOT_EX_02 '
                'ROBOT_CLICK_EX').split())
    build_audio(load_sources()['client'], CLIENT, False, breakables=tags,
                breakable_group='vilmark', content_addressed=True, refresh_manifest=refresh)


def build(refresh=False, generate=False):
    """复核派生表后用项目共用 NPK 脚本按 IMG 选择重封，保留已有怪物包。"""
    pvf = Archive.open(CLIENT / 'Script.pvf')
    groups = collect(pvf)
    code = source(groups)
    if generate:
        OUTPUT.write_text(code, encoding='utf8')
    elif OUTPUT.read_text(encoding='utf8') != code:
        raise ValueError('怪物构造器清单与源映像不一致')
    images, scripts = dependencies(pvf, groups)
    collect_maps(load_sources()['client'], CLIENT, images, scripts, 'monster-equipment', refresh,
                 package_name='dungeon_monster_equipment_{sha256}')
    vilmark_audio(refresh)
    print(dict(monsters=sum(map(len, groups.values())), images=len(images)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--generate', action='store_true', help='重新生成 Rust 构造器清单')
    args = parser.parse_args()
    build(refresh=args.generate, generate=args.generate)
