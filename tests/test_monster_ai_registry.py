"""以 Citris-60 原工厂、移动参数和模式回调逐项核对登记的怪物 AI。"""
import csv
import io
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))

from monster_native_types import collect, source, load_pe, original_monster_archive, registry
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP

OUT = ROOT / 'artifacts/monster-ai'
EVIDENCE = ROOT / 'docs/pvf-script/evidence/monster-ai-registry.tsv'
PURSUIT = (0x83D950, 0x8431C0, 0x7EEE20, 0x7EF7D0, 0x7EF9B0, 0x7EEC30,
           0x83F4D0, 0x8456F0, 0x83EF50, 0x83DE10, 0x7F5580, 0x7F5640,
           0x846C90, 0x7E3170, 0x86D5C0, 0x86D420, 0x876520, 0x872FE0,
           0x873280, 0x7E0570, 0x824E80, 0x879F40, 0x86E970, 0x872C50, 0x7EACE0)


def walking():
    """直接读三十行时间和方向概率，再执行 7ABF12 的脚本怪物覆盖循环。"""
    m = PassiveActionMachine()
    m.cpu.mem_write(m.obj + 0x2934, bytes(m.cpu.mem_read(0xD2A948, 120)))
    result = []
    for scripted in (False, True):
        if scripted:
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.run(0x7ABF12, 0x7ABF2B)
        result.append([[[m.read(0xD2A768 + 16*n + k*4) for k in range(4)],
                        struct.unpack('<hh', m.cpu.mem_read(m.obj + 0x2934 + n*4, 4))]
                       for n in range(30)])
    return result


def pursuit():
    """执行各 +60C 实际分派，固定普通非领主和动作状态零，隔离基类、换状态和随机源。"""
    out = {f'{entry:X}': [] for entry in PURSUIT}
    for roll in (0, 1, 9, 10, 29, 30, 99):
        m = PassiveActionMachine()
        vt = 0xDFCE74
        m.write(m.obj, vt)
        assert (m.read(vt+0x618), m.read(vt+0x6dc)) == (0x5009D0, 0x500D20)

        def initialize(cpu, pc, size, data):
            """500D20 在普通怪物上初始化至 13。879F40 会在同次分派中再读取它。"""
            m.write(m.obj + 0x22dc, 13)
        m.cpu.hook_add(UC_HOOK_CODE, initialize, begin=0x500D20, end=0x500D20)
        m.stub(0x500D20, 0)
        m.stub(0x5009D0, 1, 1)
        m.stub(0x50B180, 0)
        m.stub(0x402180, 0)
        m.stub(0x92B830, 0, result=roll)
        for entry in PURSUIT:
            for mode in (0, 4, 5, 13, 14, 15, 25):
                for target in (0, 1):
                    m.write(m.obj + 0x22dc, mode)
                    m.write(m.obj + 0x2430, target * m.slots)
                    m.log.clear()
                    m.call(entry, m.obj)
                    assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
                    changes = [args[0] for pc, _, args in m.log if pc == 0x5009D0]
                    new = changes[-1] if changes else m.read(m.obj + 0x22dc)
                    draws = sum(pc == 0x92B830 for pc, _, _ in m.log)
                    out[f'{entry:X}'].append([mode, target, roll, new, draws])
    return out


def think(elapsed, roll, attack):
    """执行 7AC930 和 7ABFB0，隔离计时读数、树返回值与状态提交，记录真正下发的目的地类型。"""
    m = PassiveActionMachine()
    vt = 0xDF48A4
    m.write(m.obj, vt)
    m.write(m.obj+0x3008, m.slots)
    m.write(m.slots+0x308, 1)
    m.write(m.obj+0x2fa8, 100, 70, 3000)
    m.write(m.obj+0x308c, -1)
    for pc, argc, result in [(0x545A60, 0, 0), (0x545A20, 0, 1), (m.read(vt+0x23c), 0, 0),
                             (m.read(vt+0x4f4), 0, 1), (0x547560, 0, 0), (0x546140, 1, {1: 11, 2: 0}),
                             (0x7AC3F0, 1, attack), (0x5454F0, 0, 0), (0x546520, 1, 0),
                             (0x402180, 0, 3000), (0xBC3B90, 0, elapsed), (0xBC3C70, 0, 0),
                             (0xBC3BF0, 2, 0), (0x92B830, 0, roll)]:
        m.stub(pc, argc, argc, result=result)
    m.call(0x7AC930, m.obj)
    assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
    return (m.read(m.obj+0x308c), [args[0] for pc, _, args in m.log if pc == 0x546520],
            sum(pc == 0x92B830 for pc, _, _ in m.log))


def spider_walk(mode, roll):
    """执行 7F14D0 的完整调度，在公共寻路处给定目标方向，在状态请求处收取参数。"""
    m = PassiveActionMachine()
    vt = 0xE2B47C
    m.write(m.obj, vt)
    m.write(m.obj + 0x22dc, mode)
    m.cpu.mem_write(m.obj + 0x2934, bytes(m.cpu.mem_read(0xD2A948, 120)))

    def approach(cpu, pc, size, data):
        """将已知的右、上方向作为 505E20 的输出。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        m.write(m.read(sp+4), 1)
        m.write(m.read(sp+8), 2)
    m.cpu.hook_add(UC_HOOK_CODE, approach, begin=0x505E20, end=0x505E20)
    for pc, argc, result in [(0x4A8E70, 0, 1), (0x402180, 0, 0), (m.read(vt+0xe8), 0, 4),
                             (m.read(vt+0xec), 0, 4), (0x501A10, 1, 0), (0x505E20, 2, 0),
                             (0x92B830, 0, roll), (0xBC3B90, 0, 0), (0x5004F0, 3, 0),
                             (0x5B9D00, 0, 0), (0x500670, 0, 0), (0x7A6880, 1, 0),
                             (0x4CD340, 0, 400), (0x4FC5B0, 5, 0), (0xC5ABE3, 0, 0)]:
        m.stub(pc, argc, argc, result=result)
    m.call(0x7F14D0, m.obj)
    assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
    requested = []
    for pc, _, args in m.log:
        if pc == 0x4FC5B0:
            data = m.read(args[1]+4)
            requested.append([args[0], *[m.read(data+4*i) for i in range(3)]])
    return (m.read(m.obj + 0x2440), [args[:2] for pc, _, args in m.log if pc == 0x5004F0], requested)


def spider_axes(roll):
    """运行 7EFE70 的状态六分支，取 4C9040 的直行与斜行参数。"""
    m = PassiveActionMachine()
    vt = 0xE2B47C
    m.write(m.obj, vt)
    for pc, argc, result in [(0x402180, 0, 6), (m.read(vt+0xe8), 0, 1), (m.read(vt+0xec), 0, 2),
                             (0x50EF20, 4, 0), (m.read(vt+0x4c4), 3, 0), (m.read(vt+0x368), 1, 0),
                             (0x4C94B0, 0, 1000), (m.read(vt+0x4b0), 6, 0), (0x92B830, 0, roll)]:
        m.stub(pc, argc, argc, result=result)
    m.call(0x7EFE70, m.obj, 6, 0, 0, 0)
    assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
    return [args[:3] for pc, _, args in m.log if pc == 0x4C9040]


def oracle():
    """向 Rust 提供本次原程序执行结果，不读取上次生成的表作为预期。"""
    OUT.mkdir(exist_ok=True, parents=True)
    (OUT / 'oracle.json').write_text(json.dumps(dict(walk=walking(), pursuit=pursuit())))


def rows_from_game():
    """使用当前测试程序遍历四档难度，失败行保留完整错误，拒绝拿旧结果补齐。"""
    oracle()
    file = OUT / 'registry.jsonl'
    file.unlink(missing_ok=True)
    program = os.environ.get('DNF_MONSTER_AI_TEST_PROGRAM')
    cmd = [program] if program else ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib', '--']
    subprocess.run([*cmd, '--include-ignored', 'monster_ai_'], cwd=ROOT, check=True,
                   env={**os.environ, 'MONSTER_AI_REGISTRY': str(file), 'MONSTER_AI_ORACLE': str(OUT / 'oracle.json')})
    return [json.loads(line) for line in file.read_text().splitlines()]


def evidence(report, results):
    """合并四难度相同字段，分歧保留原顺序。脚本返回值和装入的动作槽单独记录。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    pvf = original_monster_archive()
    paths = registry(pvf, 'monster')
    names = dict(line.split('>', 1) for line in (ROOT / 'dnf-client/Strings/monster.txt')
                 .read_text('gb18030', errors='replace').splitlines() if '>' in line)
    grouped = {(r['id'], r['difficulty']): r for r in results}
    assert len(grouped) == len(results) == 4*len(paths)
    errors = [(r['id'], r['difficulty'], r['error']) for r in results if 'error' in r]
    assert not errors, errors[:12]
    file = io.StringIO()
    writer = csv.writer(file, delimiter='\t', lineterminator='\n')
    writer.writerow(['编号', '名称', 'MOB', 'RTTI', '虚表', '+60C', '+6AC', '+6B8', '+658',
                     '隔离测试地下城键', '移动动作', '装入原槽', '初始启用', '[intelligence]',
                     '事件返回', '目的地返回', '攻击返回', '移动返回', '检查原槽', '未装入的攻击返回',
                     '四档根脚本数', '附加根脚本', '四档导入次数', '外部条件', '本轮原程序追击分派对照'])

    def numbers(values):
        """按实际原槽或条件编号列出，不重新编号。"""
        return ','.join(map(str, sorted(set(values)))) or '-'

    def ranks(values):
        """一致时只显示一次，其余按普通、冒险、勇士、王者顺序列出。"""
        return values[0] if len(set(values)) == 1 else ' / '.join(values)

    for index, path in sorted(paths.items()):
        rows = [grouped[index, i] for i in range(4)]
        kind = report['monsters'][index]
        vt = int(kind['vtable'], 16)
        entries = [struct.unpack_from('<I', raw, offset(vt+k))[0] for k in (0x60c, 0x6ac, 0x6b8, 0x658)]
        doc = pvf.read(path).decode('cp949', 'replace')
        key = re.search(r'\[name\]\s*<\d+::([^>]+)>', doc)
        name = names.get(key[1], '') if key else ''
        scripted = '.?AVCNAIMonster@@' in kind['bases']
        for row in rows:
            assert row['path'] == path and row['instance']['script'] == scripted
            assert len(row['roots']) == {61118: 6, 61405: 6, 61708: 7}.get(index, 4 * int(scripted))
            assert [i for i, root in enumerate(row['roots']) if root['missing']] == ([4, 5] if index == 61118 else [])
        roots = [root for row in rows for root in row['roots']]
        actions = [ranks([numbers(row['instance'][k]) for row in rows]) for k in ('skills', 'enabled', 'absent')]
        branches = [ranks([numbers(r['roots'][i]['returns']) for r in rows]) if scripted else '-' for i in range(4)]
        writer.writerow([index, name, path, kind['type'][4:-2], kind['vtable'], *(f'{e:X}' for e in entries),
                         rows[0].get('table_key', '-'), int(rows[0]['instance']['walk']), *actions[:2],
                         ','.join(map(str, rows[0]['intelligence'])) if scripted else '-', *branches,
                         numbers(n for r in roots for n in r['checks']), actions[2], len(roots),
                         ranks([','.join(root['path'].split('/')[-1] + ('(缺失)' if root['missing'] else '')
                                         for root in row['roots'][4:]) or '-' for row in rows]),
                         sum(r['imports'] for r in roots), numbers(op for r in roots for op in r['ops']),
                         '是' if entries[0] in PURSUIT else '-'])
    return file.getvalue()


class MonsterAiRegistry(unittest.TestCase):
    """全表装入、原工厂映射和脚本时钟。"""

    def test_goblin(self):
        """复用伊凡的虚调用观察器，重新执行 8483B0 后只调用 DFCE74 的父类回调。"""
        from reference_ivan_exe import Ivan, IvanSpeed
        machine = Ivan()
        m, obj = machine.m, machine.obj
        m.call(0x8483B0, obj)
        self.assertEqual((m.read(obj+0x3058), m.read(obj+0x305c), m.read(obj+0x3060)), (30055, 0, 100))
        self.assertEqual(machine.run(False, hp=50, nearby=1, members=1), [])
        self.assertEqual(machine.run(False, hp=50, nearby=0, members=1),
                         [('mode', 20), ('notify', 15, 0, 0, 500)])
        self.assertEqual(machine.notify(15, 0, parent=True), [('mode', 7)])
        for kind in (1, 2, 3, 6, 7, 8):
            self.assertEqual(machine.notify(15, 0, parent=True, kind=kind), [])
        machine.events.clear()
        machine.attack = 1
        m.call(0x849B90, obj, 8, 0, 0, 0)
        self.assertEqual(machine.events, [('notify', 14, 0, 0, 400)])
        self.assertEqual(machine.notify(14, 0, parent=True), [('create', 30055, 0, 50), ('retire',)])
        self.assertEqual(machine.notify(14, 0, parent=True, local=False), [])
        speed = IvanSpeed(0xDFCE74, 1, [0, 0], 300, 300)
        for mode, rate, enabled in [(13, 291, (1, 0)), (4, 330, (1, 0)),
                                    (7, 450, (0, 1)), (4, 330, (1, 0))]:
            self.assertEqual(speed.change_mode(mode)[2:], (rate, 300, enabled))

    def test_spider(self):
        """验证地面方向抽样、固定时钟、跳跃请求参数和跳跃分轴概率边界。"""
        for mode, roll in [(0, 0), (4, 80), (13, 40)]:
            self.assertEqual(spider_walk(mode, roll), (300, [[4, 4]], []))
        for mode, roll in [(4, 79), (4, 30), (5, 99), (9, 99)]:
            self.assertEqual(spider_walk(mode, roll), (1000, [[1, 2]], [[6, 0, 0, 400]]))
        self.assertEqual(spider_walk(4, 29), (1000, [[1, 4]], [[6, 0, 0, 400]]))
        self.assertEqual(spider_axes(49), [[0, 250, 100], [1, 250, 100]])
        self.assertEqual(spider_axes(50), [[0, 250, 100], [1, 125, 50]])

    def test_intelligence(self):
        """到期前、临界余数、非二结果和已提交攻击均运行完整 7AC930。"""
        for accepted in (0, 1):
            dest = [] if accepted else [11]
            self.assertEqual(think(2999, 71, accepted), (0xffffffff, dest, 1))
            self.assertEqual(think(3000, 69, accepted), (0xffffffff, dest, 2))
            for roll in (70, 71, 72):
                self.assertEqual(think(3000, roll, accepted), (roll % 3 + 2, [2], 3))

    def test_registry(self):
        """核对原工厂、AI 归档、逐登记结果和已知返回空槽，禁止补造资源或压缩槽号。"""
        report = collect()
        self.assertEqual(source(report), (ROOT / 'crates/game/src/passive_object/native_rtti/factory.rs').read_text())
        local = Archive.open(ROOT / 'dnf-client/Script.pvf')
        original = original_monster_archive()
        for path in local.by_path:
            if path.endswith(('.mob', '.ai')) or (path.startswith('monster/') and path.endswith('.act')):
                self.assertEqual(local.read(path), original.read(path), path)
        rows = rows_from_game()
        data = evidence(report, rows)
        for r in rows:
            if r['id'] == 61349:
                self.assertIn('CUSTOM0', r['instance']['sources']['4'])
        self.assertEqual(len(rows), 656 * 4)
        self.assertEqual(sum(r['instance']['script'] for r in rows), 270 * 4)
        self.assertEqual({r['id']: r['instance']['absent'] for r in rows if r['instance']['absent']},
                         {61114: [1], 61115: [12], 61304: [1], 61305: [2], 61731: [0]})
        (OUT / EVIDENCE.name).write_text(data)
        if os.environ.get('WRITE_MONSTER_AI_EVIDENCE') == '1':
            EVIDENCE.write_text(data)
        self.assertEqual(EVIDENCE.read_text(), data)


if __name__ == '__main__':
    unittest.main()
