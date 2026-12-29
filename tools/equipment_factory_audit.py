"""按本机 Citris-60 注册表执行装备工厂的编号分派，核查构造函数与虚表。"""
import argparse
from collections import Counter
import csv
import hashlib
import io
from pathlib import Path
import json
import re
import struct

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_EIP
from equipment_fields_evidence import Archive, EXE_HASH, ROOT, fields, load_pe, registry, SLOTS, walk
from equipment_combat_audit import followup_sources, mode_records, visuals, mode_result
from test_item_sets import reference as set_reference, strings


class Factory:
    """只执行 597059 开始的编号比较和原跳表，分配器及通用模板查询不进入。"""

    def __init__(self):
        """锁定同版本的映像与只读表，初始化原函数的栈帧。"""
        self.raw, _, _, self.off = load_pe(ROOT / 'raw-exe/DNF.exe')
        assert hashlib.sha256(self.raw).hexdigest() == EXE_HASH
        self.cs = Cs(CS_ARCH_X86, CS_MODE_32)
        self.vm = Uc(UC_ARCH_X86, UC_MODE_32)
        self.vm.mem_map(0x597000, 0x8000)
        self.vm.mem_write(0x597000, self.range(0x597000, 0x59f000))
        self.vm.mem_map(0x10000, 0x10000)
        self.vm.reg_write(UC_X86_REG_EBP, 0x18000)
        self.vm.hook_add(UC_HOOK_CODE, self.stop)

    def stop(self, vm, pc, size, _):
        """以第一条外部调用或公共模板查询作为分派边界。"""
        if pc == 0x598590 or self.raw[self.off(pc)] == 0xe8:
            vm.emu_stop()

    def range(self, start, end):
        """按原映像虚拟地址截取左闭右开区间。"""
        return self.raw[self.off(start):self.off(end-1)+1]

    def code(self, start, end):
        """从指令边界开始反汇编。"""
        return self.cs.disasm_lite(self.range(start, end), start)

    def word(self, va):
        """读取原映像小端双字。"""
        return struct.unpack_from('<I', self.raw, self.off(va))[0]

    def dispatch(self, number):
        """每次重建寄存器和编号，记录到达的分配调用，通用查询单独计数。"""
        self.vm.reg_write(UC_X86_REG_EAX, number)
        self.vm.reg_write(UC_X86_REG_ECX, 0)
        self.vm.reg_write(UC_X86_REG_ESP, 0x17000)
        self.vm.mem_write(0x18008, struct.pack('<I', number))
        self.vm.emu_start(0x597059, 0, count=100)
        pc = self.vm.reg_read(UC_X86_REG_EIP)
        assert pc == 0x598590 or self.range(pc, pc+1) == b'\xe8', (number, hex(pc))
        return pc

    def rtti(self, table):
        """从 MSVC 完整对象定位器取类型名，排除非虚表立即数。"""
        if 0xd00000 <= table < 0xf00000:
            try:
                name = self.off(self.word(self.word(table-4)+12)+8)
                if self.raw[name:name+4] == b'.?AV':
                    return self.raw[name+4:self.raw.index(b'@@', name)].decode('ascii')
            except ValueError:
                pass
        return None

    def constructor(self, site):
        """沿成功分配分支越过 45AFD0，读取构造函数写入的实际虚表。"""
        calls = []
        for pc, _, op, args in self.code(site, site+0x200):
            if op == 'call':
                if args in ("0x407070", "0x406c50"):
                    continue
                calls.append(int(args, 16))
                if len(calls) == 3:
                    break
        assert calls[:2] == [0x401e80, 0x45afd0], (hex(site), calls)
        ctor = calls[-1]
        for pc, _, op, args in self.code(ctor, ctor+0x100):
            if op == 'ret':
                break
            if op == 'mov' and re.fullmatch(r'dword ptr \[e\w\w\], 0x\w+', args):
                table = int(args.split(', ')[1], 16)
                if name := self.rtti(table):
                    return ctor, table, name
        raise ValueError((hex(site), hex(ctor)))

    def event_calls(self, site, ctor):
        """沿 CNEventEquipment 成功构造路径跟随共享尾部，记录显式注册调用。"""
        pc = site
        ready = False
        records = []
        pushes = []
        for _ in range(160):
            address, length, op, args = next(self.code(pc, pc + 16))
            pc += length
            if op == 'ret':
                assert ready
                return records
            if op == 'jmp':
                pc = int(args, 16)
            if ready and op == 'push':
                pushes.append(str(int(args, 0)) if re.fullmatch(r'-?(?:0x[0-9a-f]+|[0-9]+)', args) else args)
            if op == 'call':
                callee = int(args, 16)
                if callee == ctor:
                    ready = True
                elif ready and callee in (0x58ed90, 0x58ef50, 0x58f0f0, 0x58df90):
                    records.append(f'{address:06X}→{callee:06X}(' + ','.join(reversed(pushes)) + ')')
                pushes.clear()
        raise ValueError(hex(site))

    def specific_value(self, pc, ctor):
        """从 45AFD0 返回到构造后的共享尾部，核对四件远防和八件动作装备实际写入的属性。"""
        offset = {0x59e690: 0xeec, 0x59e830: 0xaec}.get(ctor)
        if offset is None:
            return ''
        constructor_args = []
        ready = False
        destination = False
        for _ in range(120):
            address, size, op, args = next(self.code(pc, pc + 16))
            pc += size
            if op == 'jmp':
                pc = int(args, 16)
            elif op == 'call' and args == hex(ctor):
                ready = True
            elif op == 'call' and args == '0x45afd0':
                constructor_args.clear()
            elif not ready and op == 'push':
                constructor_args.append(args)
            elif ready and op == 'lea' and args == f'ecx, [esi + {offset:#x}]':
                destination = True
            elif destination and op == 'mov' and args.startswith('dword ptr [ebp + 8], 0x'):
                value = int(args.split(', ')[-1], 16)
                if offset == 0xaec:
                    selector = int(constructor_args[1], 0)
                    assert selector in (7, 12, 21)
                    ratio = struct.unpack('<f', struct.pack('<I', value))[0]
                    return f'动作 {selector}，{address:06X} → +AEC，{ratio:.0%}'
                return f'{address:06X} → +EEC，{value}'
            elif op == 'ret':
                break
        raise ValueError(hex(pc))

    def virtuals(self, table):
        """比较 CNRDEquipment 的重写和派生表首个附加入口，排除析构与表后常量。"""
        values = []
        for offset in range(4, 0x1f0, 4):
            address = self.word(table + offset)
            if not 0x400000 <= address < 0xd00000:
                break
            if offset != 8 and (offset >= 0x1ec or address != self.word(0xd29dfc + offset)):
                values.append(f'+{offset:X}={address:06X}')
        return ' '.join(values)


OUT = ROOT / 'docs/pvf-script/evidence'
SOLDOROS = 'equipment/character/swordman/weapon/hsword/n_sswd_soldros.equ'
FAST_EQUIP = 'skill/swordman/fastequip.skl'
RANGES = {
    'game_mode': (0x441a70, 0x441ab6),
    'ranged_defense': (0x59fb20, 0x59fb80),
    'destroy_heart': (0x5a7c10, 0x5a7cdd),
    'request_hp': (0x4be060, 0x4be200),
    'character_hp': (0x4ef530, 0x4ef6e2),
    'monster_hp': (0x507180, 0x5072a0),
    'gravity_acceleration': (0x58d770, 0x58d875),
    'dragon_ball': (0x5a6ed0, 0x5a7980),
    'undead_aura': (0x5a68e0, 0x5a6b63),
    'mage_equipment': (0x5a1130, 0x5a2140),
    'fortune_coin': (0x5a2b30, 0x5a2ef0),
    'combo': (0x5a6410, 0x5a6860),
    'status_equipment_walk': (0x52abb1, 0x52abea),
    'snake_armlet': (0x59fe60, 0x59feaf),
    'registration': (0x58df90, 0x58f280),
    'timed_status': (0x5910a0, 0x5921c0),
    'bone': (0x59f8d0, 0x59faa7),
    'lala': (0x5a0850, 0x5a09c0),
    'growth': (0x5a38a0, 0x5a3eb0),
    'status_and_short_swords': (0x5a4880, 0x5a5500),
    'jammer_and_heart': (0x5a7b40, 0x5a7d00),
    'factory': (0x597059, 0x59e000),
    'constructor_and_update': (0x5a3240, 0x5a34c0),
    'wear_and_remove': (0x5a5210, 0x5a5283),
    'deadline': (0x459df0, 0x459e3f),
    'wear_weapon': (0x4deb40, 0x4debb0),
    'physical_attack': (0x5b0ae7, 0x5b0b2a),
    'skill_modifier': (0x562450, 0x562690),
    'equipment_time': (0x77d3c0, 0x77d490),
}
# 已核对 13 项原样 EQU 的 [if]/[then] 和派生入口；同一结果不能因有两个声明便直接发两次。
OVERLAP = dict.fromkeys((
    10142, 14897, 24060, 27055, 27500, 27514, 27547, 29119, 29695, 30227, 30253, 35038, 39361,
))
# 保留初次分类，接入结果由各文件的实际登记校验。
FOLLOW_UP = {
    '远程物理防御和攻击来源': (10054, 10086, 14457, 14468),
    '动作或技能攻击修正和退出时撤销': (10068, 10872, 26070, 26080, 29955, 29976, 31657, 33331),
    '被击生成对象、元素或技能': (10065, 10070, 10092, 10100, 14069, 22069, 26030, 26031, 26033, 33636),
    '主动攻击或技能通知及其后续对象': (10094, 10457, 10472, 11274, 27074, 27715, 31630, 33035, 33061, 33630, 33635, 33643, 33931, 39378, 39396),
    '本击目标类别、动作和伤害系数': (11253, 11634, 14059, 20115, 22078, 26057, 27063, 29346, 39352, 39394),
    '穿戴变化、人数或生命阈值': (10871, 10876, 11259, 14074, 24121, 27555, 35658),
    '前冲、倒地、跳跃和召唤物': (18909, 20116, 20138, 22110, 24119),
    '59FE60 将中毒时长减半，位于 +1F8。52ABDE 实际调用 +17C 的 45A6F0，未找到 +1F8 的状态调用者': (22076,),
}
FOLLOW_UP_BY_ID = {i: title for title, ids in FOLLOW_UP.items() for i in ids}
assert len(FOLLOW_UP_BY_ID) == 60 and len(OVERLAP) == 13


def registered_paths(character, game):
    """从穿戴工厂的匹配臂和直接消费者取证，不用装备说明代替接入。"""
    native = (character / 'equipment_effects/attack/native.rs').read_text()
    cases = native.split('fn factory(')[1].split('_ => return None')[0]
    result = {}
    for ids, kind in re.findall(r'(?m)^\s*(\d{5}(?:\s*\|\s*\d{5})*) => (\w+)', cases):
        for number in ids.split('|'):
            result[int(number)] = 'attack/native.rs → ' + kind
    for path, numbers in {
        'character/runtime_regeneration.rs': (28251,),
        'character/active_status.rs': (22053,),
        'character/equipment.rs': (24081,),
        'character/equipment_effects/damage.rs': (27651, 33335),
        'character/equipment_effects/attack.rs': (27115,),
    }.items():
        code = (game / path).read_text()
        for number in numbers:
            assert re.search(rf'\b{number}\b', code), number
            result[number] = path
    result = {i: path for i, path in result.items() if i not in FOLLOW_UP_BY_ID and i not in OVERLAP}
    assert len(result) == 46, result
    return result


def callback_evidence(factory, table, name):
    """逐槽保留非公共入口的首段直接调用，首个返回、无条件跳转或 512 字节即停，不推断分支可达性。"""
    callbacks = factory.virtuals(table)
    if name == 'CNEquipmentSnakeArmlet':
        assert factory.word(table + 0x1f8) == 0x59fe60
        assert factory.word(table + 0x17c) == 0x45a6f0
        assert factory.word(0xd2a1f8) == 0x3f000000
        callbacks += ' +1F8=59FE60'
    result = []
    for token in callbacks.split():
        slot, address = token.split('=')
        if address in {'58E3F0','58E330','58E580','58E270','58E920','58E1C0','58E9A0'}:
            continue
        start = int(address, 16)
        calls = []
        for pc, size, op, args in factory.code(start, start + 512):
            if op in ('ret', 'jmp', 'int3'):
                break
            if op == 'call' and args.startswith('0x'):
                calls.append(f'{int(args, 16):06X}')
        result.append(token + ('→' + ','.join(dict.fromkeys(calls)) if calls else ''))
    return ' '.join(result)


def digest(data):
    """登记用于复核的原始字节。"""
    return hashlib.sha256(data).hexdigest()


def implementation():
    """从现有 Rust 工厂、重力计件、HP 变化及罗特斯调用位置取接入依据。"""
    game = ROOT / 'crates/game/src'
    character = game / 'character'
    attack = (character / 'equipment_effects/attack.rs').read_text()
    cases = attack.split('fn factory(')[1].split('_ => None')[0]
    paths = {int(i): 'Class::' + kind for i, kind in
             re.findall(r'(?m)^\s*(\d+) => Some\(Self::(\w+)\)', cases)}
    gravity = (character / 'equipment/gravity.rs').read_text().split('fn gravity(')[1].split('}')[0]
    paths.update({int(i): 'equipment/gravity.rs' for i in re.findall(r'\b\d{5}\b', gravity)})
    assert 'result.hp_changes.extend_from_slice' in (character / 'equipment.rs').read_text()
    assert 'Effect::Disenchant(_)' in (ROOT / 'crates/client/src/dungeon/equipment.rs').read_text()
    assert 'worn_ids[17] == 22053' in (game / 'dungeon/battle/lotus.rs').read_text()
    return paths, registered_paths(character, game)


def status(number, title, name, tags, paths, newly_registered, followup):
    """旧版仍列原编号、脚本和虚表以便复核，但不进入新版实施范围。"""
    if '(旧)' in title:
        assert number not in newly_registered
        return '旧版排除', '保留原有行为'
    if number in followup:
        if number in OVERLAP:
            assert '[if]' in tags
        state = '脚本复核' if number in (24060, 30253) else '第二批接入'
        return state, followup[number]
    if number in newly_registered:
        return '本次接入', newly_registered[number]
    if number in paths:
        return '已有接入', paths[number]
    if name == 'CNEquipmentOnChangeHp' and '[change status on change hp]' in tags:
        return '已有接入', 'equipment.rs 的 hp_changes'
    if name == 'CNEventEquipment' and '[then][disenchant]' in tags:
        return '已有接入', 'EQU 的 [disenchant] 经 Effect::Disenchant 分派'
    raise AssertionError(f'新增专属装备尚未复核 {number} {title}')


def audit(source):
    """穷举注册编号并核对本机原包与项目副本的相关资源，按编号输出。"""
    factory = Factory()
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    original = Archive.open(source) if source else None
    labels = strings('Strings/equipment.txt')
    label_bytes = (ROOT / 'dnf-client/Strings/equipment.txt').read_bytes()
    if source and (source.parent / 'Strings/equipment.txt').exists():
        assert (source.parent / 'Strings/equipment.txt').read_bytes() == label_bytes
    # 只取经过套装测试配对的实际成员。杰诺的诅咒头盔等仅引用主件的装备不算在内。
    sets = {gear[0]: group for group in set_reference()['groups']
            for _, _, variants in group['members'] for gear in variants}
    paths, newly_registered = implementation()
    entries = registry(pvf, 'equipment/equipment.lst')
    rows = []

    def read(path):
        """指定原包时逐字节比较清单、全量 EQU 及疾影手。"""
        data = pvf.read(path)
        if original is not None:
            assert original.read(path) == data, path
        return data

    def label(ref):
        """只解析本地装备词条，保留原说明的作用域。"""
        value = labels[ref[4:-1]] if ref.startswith('<3::') else ref
        return ' '.join(value.replace('%%', '%').split())

    followup = followup_sources(ROOT / 'crates/game/src', OVERLAP, FOLLOW_UP_BY_ID)
    mode_text, explanations, by_id, counts = mode_records(entries, read, fields, walk, label)
    for entry in sorted(entries, key=lambda e: e['id']):
        number = entry['id']
        pc = factory.dispatch(number)
        if pc == 0x598590:
            continue
        ctor, table, name = factory.constructor(pc)
        raw = read(entry['path'])
        tree = fields(raw)
        tags = Counter(k for k, _ in walk(tree))
        values = {k: label(v[0]) for k, v, _ in tree if v and k in (
            '[equipment type]', '[name]', '[basic explain]', '[explain]')}
        assert values['[equipment type]'] in SLOTS
        declared = next((v for k, v, _ in tree if k in ('[set item]', '[set item master]')), [])
        group = sets.get(number, {})
        members = group.get('members', [])
        names = '、'.join(f'{variants[0][0]} {text}' for _, text, variants in members)
        full = next((row[2] for row in group.get('effects', []) if row[0] == 0), '')
        events = factory.event_calls(pc, ctor) if name == 'CNEventEquipment' else []
        state, detail = status(number, values['[name]'], name, tags, paths, newly_registered, followup)
        effects = ' '.join(f'{key}×{n}' for key, n in sorted(tags.items()) if key.endswith((
            '[if]', '[item aura]', '[attack info]', '[change status on change hp]',
            '[skill data up]', '[active status control info]')))
        rows.append({
            '编号': number, '名称': values['[name]'], '核查结果': state, '接入依据': detail,
            '部位': values['[equipment type]'], '装备说明': values.get('[basic explain]') or values.get('[explain]', ''),
            '原清单或主件': ' '.join(declared),
            '套装名': group.get('title', ''), '清单件数': len(members) or '',
            '项目套装成员': names, '套装说明': label(full),
            '相关脚本声明': effects, '原版类型': name, '分配调用': f'{pc:06X}',
            '构造函数': f'{ctor:06X}', '虚表': f'{table:06X}', '虚函数': factory.virtuals(table),
            '派生属性写入': factory.specific_value(pc, ctor) if number in FOLLOW_UP_BY_ID else '',
            '回调首段': callback_evidence(factory, table, name) if number in FOLLOW_UP_BY_ID or number in OVERLAP else '',
            '脚本条件与效果': ' '.join(k + ' ' + ' '.join(v) for k, v in walk(tree) if v and ('[if]' in k or '[then]' in k)),
            '事件注册调用': ' '.join(events), 'EQU': entry['path'], 'SHA256': digest(raw),
            '表现来源': visuals(number, tree, walk) if state != '旧版排除' else '',
            '对战规则': mode_result(number, by_id) if state != '旧版排除' else '',
        })
    assert len(set(r['编号'] for r in rows)) == len(rows)
    assert set(paths) | set(newly_registered) | set(FOLLOW_UP_BY_ID) | set(OVERLAP) <= {r['编号'] for r in rows}
    assert factory.word(0xd3d384 + 0x1e4) == 0x5a3270
    assert factory.word(0x5a5219) == 500 and factory.word(0xd1cae4) == 0x3dcccccd
    assert factory.word(0x5b1668 + 4*4) == 0x5b0ae7
    assert next(r['EQU'] for r in rows if r['编号'] == 27095) == SOLDOROS
    output = io.StringIO()
    writer = csv.DictWriter(output, fieldnames=list(rows[0]), delimiter='\t', lineterminator='\n')
    writer.writeheader()
    writer.writerows(rows)
    report = {
        'version': pvf.version,
        'exe_sha256': EXE_HASH,
        'file_sha256': {path: digest(read(path)) for path in ('equipment/equipment.lst', SOLDOROS, FAST_EQUIP)},
        'ranges': {k: [f'{a:06X}', f'{b:06X}', digest(factory.range(a, b))] for k, (a, b) in RANGES.items()},
        'registered': len(entries), 'common_598590': len(entries) - len(rows),
        'specific': len(rows), 'sites': len({r['分配调用'] for r in rows}),
        'classes': len({r['原版类型'] for r in rows}),
        'event_registrations': sum(bool(r['事件注册调用']) for r in rows),
        'status': Counter(r['核查结果'] for r in rows),
        'equipment_txt_sha256': digest(label_bytes),
        'description_sha256': digest(explanations.encode()),
        'mode_rules': counts, 'mode_sha256': digest(mode_text.encode()),
        'tsv_sha256': digest(output.getvalue().encode()),
    }
    print(report['registered'], report['specific'], report['classes'], report['status'])
    return {'equipment-duel-descriptions.tsv': explanations,
            'equipment-mode.tsv': mode_text, 'equipment-factory.tsv': output.getvalue(),
            'equipment-factory.json': json.dumps(report, ensure_ascii=False, indent=2) + '\n'}


def main():
    """默认更新逐件清单，检查模式不写文件。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, help='本机 Citris-60/Script.pvf 路径')
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    for name, text in audit(args.source).items():
        path = OUT / name
        if args.check:
            if path.read_text(encoding='utf8') != text:
                raise SystemExit(f'证据与当前工程不一致 {path}')
        else:
            path.write_bytes(text.encode())


if __name__ == '__main__':
    main()
