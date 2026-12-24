"""保留 Citris60 诺伊佩拉的原指令、工厂分派、空处理动作与 33h 路由证据。"""
import hashlib
import json
import sys
from zipfile import ZipFile

from noirpera_audit import ROOT, Archive, registry, relative
import re
sys.path.insert(0, str(ROOT / 'tests'))
from monster_reaction_evidence import Constructors
from reference_passive_action import PassiveActionMachine
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP

RANGES = {
    'proc_load': (0x512BF7, 0x512C9D),
    'proc_get': (0x408700, 0x408717),
    'proc_bind': (0xAE3270, 0xAE328A),
    'action_update': (0x4A8B33, 0x4A8B71),
    'action_empty_update': (0xAE7840, 0xAE78F7),
    'action_definition': (0x51BC60, 0x51BCE5),
    'action_no_motion': (0xAE823F, 0xAE83BC),
    'proc_gate': (0xAE5175, 0xAE51F0),
    'damage_callbacks': (0x4FBA39, 0x4FBA68),
    'success_callbacks': (0x4F953F, 0x4F956B),
    'behavior_send': (0xAFD5A0, 0xAFD72D),
    'behavior_proc_route': (0x4A6D40, 0x4A6D70),
    'behavior_receive': (0x946A28, 0x946A71),
    'destroy_monster': (0xAECEB0, 0xAECF24),
    'destroy_report_map': (0x50B870, 0x50BA25),
    'destroy_report_commit': (0x50BD60, 0x50BD77),
    'destroy_report_summon': (0x50BDE6, 0x50BE37),
    'event_monster2_read': (0x8ACF69, 0x8AD0A5),
    'event_monster_read': (0x8AD0A8, 0x8AD1EC),
    'event_position_read': (0x8EF677, 0x8EF71B),
    'map_position_selection': (0x494E15, 0x494F4C),
    'map_event_position': (0x49545B, 0x4955A6),
    'map_monster_register': (0x495613, 0x495643),
    'set_hp_dispatch': (0xAED0FB, 0xAED1E7),
    'set_hp_monster_base': (0x507295, 0x5072A2),
    'set_hp_zero_death': (0x4C3A83, 0x4C3B0E),
    'summon_world_gate': (0x4FAB70, 0x4FAB9B),
}


def original_empty_proc():
    """执行原数据构造与动作装配，再调用原更新器；不替换主动画判断和早退分支。"""
    m = PassiveActionMachine()
    doc = m.obj + 0x14000
    m.call(0x51BC60, doc)
    m.write(m.action + 0x20, 0)
    result = m.call(0xAE81F0, m.action, doc, 0) & 0xFF
    loaded = m.read(m.action + 0x20)
    m.log.clear()
    m.stub(0xAE4FA0, 1, 1)
    m.call(0xAE7840, m.action)
    return {'loaded': result, 'animation': loaded,
            'frame_callbacks': [args for pc, _, args in m.log if pc == 0xAE4FA0]}


def original_proc_route():
    """执行怪物 +184 的原分派，独立动作和当前动作使用不同地址。只记录行为消费者。"""
    m = PassiveActionMachine()
    m.write(m.obj, 0xDF48A4)
    m.write(m.obj + 0x128, m.custom)
    m.stub(0xAEB670, 2, 2)
    m.call(0x4BB470, m.obj, 0, m.slots, 13, 0)
    calls = [(receiver == m.custom, args[0]) for pc, receiver, args in m.log if pc == 0xAEB670]
    return calls


def original_proc_gate(present):
    """执行 AE5175 的来源独立动作门，保留选择列表、行为号和源 ACT，不执行网络。"""
    m = PassiveActionMachine()
    row, record, group, animation = (m.obj + n for n in (0x11000, 0x12000, 0x13000, 0x15000))
    m.write(m.obj + 0x128, m.custom if present else 0)
    m.write(m.action + 0x20, animation)
    m.write(animation + 0xF8, 0)
    m.write(record, 0x32)
    m.write(group, m.obj)
    m.write(m.stack - 0x2C, group, group + 4)
    m.write(m.stack - 0x14, 2)
    m.stub(0x544B50, 1, 1, result=0)
    m.stub(0xAFDB50, 4, 4)
    for reg, value in [(UC_X86_REG_EAX, 0x32), (UC_X86_REG_EBP, m.stack),
                       (UC_X86_REG_EBX, row), (UC_X86_REG_EDI, record),
                       (UC_X86_REG_ESI, m.action), (UC_X86_REG_ESP, m.stack - 0x400)]:
        m.cpu.reg_write(reg, value)
    m.run(0xAE5175, 0xAE52B2)
    return [(receiver == m.action, args[0]) for pc, receiver, args in m.log if pc == 0xAFDB50]


def original_map_destroy_report():
    """执行原地图死亡包的命令号与两个身份字段，资源统计及网络提交在边界隔离。"""
    m = PassiveActionMachine()
    m.write(m.obj, 0xDF48A4)
    m.write(m.obj + 0x22D8, 0xFFFF)
    m.stub(0x4FC3B0, 0)
    m.stub(0x9387A0, 0)
    m.stub(0xB3CA20, 1, 1)
    m.write(0x11646B0, m.obj + 0x18000)
    fields = []

    def capture(cpu, pc, size, data):
        """在临时栈参数被下一次写入覆盖之前复制实际正文。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        fields.append(list(cpu.mem_read(m.read(sp + 4), m.read(sp + 8))))

    m.cpu.hook_add(UC_HOOK_CODE, capture, begin=0xB3CB00, end=0xB3CB00)
    m.stub(0xB3CB00, 2)
    m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
    m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
    m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x400)
    m.run(0x50B9CF, 0x50BA25)
    return {'commands': [args[0] for pc, _, args in m.log if pc == 0xB3CA20], 'fields': fields}


def event_references(source):
    """统计同版参考服全部 C# 源中的事件怪物标记与 61459，不从文本缺项推断活动开关。"""
    result = {'filename': source.name, 'sha256': hashlib.sha256(source.read_bytes()).hexdigest(),
              'files': 0, 'event_monster': {}, 'event_monster2': {}, 'declared_61459': {}}
    with ZipFile(source) as archive:
        for name in sorted(archive.namelist()):
            if not name.lower().endswith('.cs'):
                continue
            result['files'] += 1
            text = archive.read(name).decode('utf-8-sig')
            for key, pattern in (('event_monster', r'event[ _]?monster(?![ _]?2)'),
                                 ('event_monster2', r'event[ _]?monster[ _]?2'),
                                 ('declared_61459', r'(?<![0-9])61459(?![0-9])|200万大奖')):
                lines = [n for n, line in enumerate(text.splitlines(), 1) if re.search(pattern, line, re.I)]
                if lines:
                    result[key][name] = lines
    return result


def collect():
    """原始区间逐项取摘要；派生类和物件分派从真实工厂入口隔离执行。"""
    m = Constructors()
    report = {'exe': {'path': 'raw-exe/DNF.exe', 'sha256': hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest()},
              'ranges': {}, 'monsters': {}, 'objects': {}}
    for key, (start, end) in RANGES.items():
        raw = bytes(m.cpu.mem_read(start, end - start))
        code = list(m.decoder.disasm_lite(raw, start))
        assert sum(row[1] for row in code) == len(raw), key
        report['ranges'][key] = {'start': f'{start:X}', 'end': f'{end:X}',
            'sha256': hashlib.sha256(raw).hexdigest(),
            'instructions': [[f'{pc:X}', op, args] for pc, _, op, args in code]}
    scripts = json.loads((ROOT / 'docs/pvf-script/evidence/noirpera-scripts.json').read_text())
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    report['proc_actions'] = []
    for index, path in registry(pvf, 'monster').items():
        if path not in pvf.by_path: continue
        match = re.search(rb'\[proc action\]\s*`([^`]+)`', pvf.read(path))
        if not match: continue
        action = relative(path, match[1].decode('cp949'))
        raw = pvf.read(action)
        report['proc_actions'].append({'monster': index, 'path': action,
            'sha256': hashlib.sha256(raw).hexdigest(), 'motion': b'[MOTION]' in raw.upper()})
    for index in scripts['monsters']:
        m.selected = None
        m.call(0x7C22C0, 0, int(index), 58, 0, 0)
        report['monsters'][index] = [f'{a:X}' for a in m.selected]
    for index in scripts['objects']:
        report['objects'][index] = f'{PassiveActionMachine().factory(int(index)):X}'
    report['execution'] = {'empty_proc': original_empty_proc(), 'route_13': original_proc_route(),
        'destroy_report_header': original_map_destroy_report(),
        'proc_present': original_proc_gate(True), 'proc_absent': original_proc_gate(False)}
    # 参考服不在 Git 中复制整份来源。保留原压缩包入口、正文摘要和相关行以便复核。
    source = ROOT.parent.parent.parent / 'Downloads/源码/Citris60-Server-src-20261206.zip'
    report['event_references'] = event_references(source)
    with ZipFile(source) as archive:
        ranges = {
            'Rules/Dungeon/VillageSiegeAndEvents.cs': [(823, 936)],
            'Handlers/Dungeon/DungeonRoomsHandler.cs': [(9, 87)],
            'Data/Dungeon/CharacterStore.EventsAndSiege.cs': [(442, 467)],
            'Data/CharacterStore.Core.cs': [(517, 522)],
            'Handlers/Dungeon/CombatHandler.cs': [(80, 150)],
        }
        report['reference_server'] = {}
        for name, sections in ranges.items():
            path = 'Citris60-Server/src/Citris60.Server/' + name
            raw = archive.read(path)
            lines = raw.decode('utf-8-sig').splitlines()
            report['reference_server'][path] = {'sha256': hashlib.sha256(raw).hexdigest(),
                'ranges': [{'start_line': a, 'end_line': b, 'lines': lines[a - 1:b]} for a, b in sections]}
    return report


if __name__ == '__main__':
    output = ROOT / 'docs/pvf-script/evidence/noirpera-exe.json'
    data = collect()
    output.write_text(json.dumps(data, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(json.dumps(data['execution'], ensure_ascii=False))
