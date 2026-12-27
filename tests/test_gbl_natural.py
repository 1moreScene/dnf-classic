"""堕落之殿按攻击树条件复验四档难度下的周期选招，事件、命中与外部命令另测。"""
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import unittest

from reference_passive_action import PassiveActionMachine
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EDI
from test_gbl_branch import CASES as BRANCH, EVENTS
from test_gbl_hatchery import CASES as HATCHERY
from test_gbl_laboratory import CASES as LABORATORY
from audit_death_actions import registry, relative
from reference_pvf import Archive
from version_manifest import load_sources

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'artifacts/gbl-natural'
# 原 MOB 槽数、周期思考可返回并且模板存在的槽，未把受击、命中后转招和献祭计入。
TREES = {
    61101: (4, {0}), 61105: (1, {0}), 61496: (1, {0}), 56102: (6, {0, 2, 3, 5}),
    56406: (4, {0, 1, 2, 3}), 61103: (13, set(range(6)) | set(range(8, 13))),
    61114: (1, {0}), 61115: (12, set(range(6)) | set(range(8, 12))),
    61104: (4, {0, 1, 2}), 61102: (1, {0}), 61106: (3, {0}), 56103: (3, {0, 1, 2}),
    56101: (3, {0, 1, 2}), 61108: (8, {0, 1, 2, 3, 4, 7}),
    61100: (4, {0, 1}), 61110: (2, {0, 1}), 61111: (2, {0, 1}), 61805: (2, {0, 1}),
    56105: (6, {0, 1, 2, 3}), 56104: (3, {0}), 61109: (6, {0, 1, 4, 5}),
}
# 参数依次为随机种子、相对横距、纵距、出生后初始血量百分比。战斗过程中保留所有冷却和受击。
NEAR = (17, 30, 0, 100)
MIDDLE = (79, 145, 0, 100)
FAR = (219, 265, 0, 100)
CLOSE_LOW = (73, 30, 0, 20)
FAR_LOW = (321, 260, 0, 20)
ISADORA = [NEAR, MIDDLE, FAR, (7, 55, 0, 100), (11, 40, 0, 100), (8, 135, 0, 100),
           (9, -240, 0, 100), (31, 240, 0, 100), (1, -270, 0, 100)]
PROBES = {
    56102: [NEAR, CLOSE_LOW, FAR_LOW, (103, 130, 0, 35)],
    56406: [NEAR, MIDDLE, FAR_LOW, (7, 135, 0, 30)],
    61103: ISADORA, 61115: ISADORA,
    61106: [NEAR, (79, 80, 0, 100)], 61104: [NEAR, CLOSE_LOW, FAR_LOW], 56103: [NEAR, FAR], 56101: [NEAR, MIDDLE],
    61108: [NEAR, MIDDLE, (7, 225, 0, 100), FAR, (9, 150, 75, 100),
            *((i, 220, 0, 100) for i in (1, 3, 9, 31, 53)), (11, 120, 100, 100)],
    61100: [NEAR, MIDDLE], 61110: [NEAR, MIDDLE], 61111: [NEAR, CLOSE_LOW],
    61805: [NEAR, (12, 10, 0, 100)], 56105: [NEAR, MIDDLE, (2, 100, 0, 100)],
    61109: [NEAR, FAR, *((seed, 105, 0, 20) for seed in (1, 2, 7, 17, 43))],
}


def scenarios():
    """一个模板选取首个实际摆放，保留异队行和两类活动通知作为负例或独立样本。"""
    seen = set()
    for case in BRANCH + LABORATORY + HATCHERY + EVENTS:
        _, room, _, mob, _, role = case
        if role == 5 or (mob in seen and room != 13059 and case not in EVENTS):
            continue
        seen.add(mob)
        # 合体型章鱼怪前三档按模式 4 自行移动，用第二个初始位置覆盖巡游中的交会。
        idle = [] if case in EVENTS else [NEAR]
        if mob == 61805:
            idle.append((2, -170, -15, 100))
        yield dict(case=case, probes=PROBES.get(mob, [NEAR]), idle=idle)


class GblNatural(unittest.TestCase):
    def test_original_scripts(self):
        """逐项读原始动作树，列出非周期入口和原档声明却没有周期路径的攻击。"""
        original = Archive.open(load_sources()['client'] / 'Script.pvf')
        runtime = Archive.open(ROOT / 'dnf-client' / 'Script.pvf')
        mobs = registry(original, 'monster')
        self.assertEqual(len(TREES), 21)
        self.assertEqual(sum(count for count, _ in TREES.values()), 89)
        self.assertEqual(sum(len(slots) for _, slots in TREES.values()), 67)
        for mob, (count, expected) in TREES.items():
            with self.subTest(mob=mob):
                owner = mobs[mob]
                data = original.read(owner)
                self.assertEqual(runtime.read(owner), data)
                paths = re.findall(r'`([^`]+\.ai)`', data.decode('cp949'), re.I)
                self.assertIn(len(paths), (4, 16))
                scripts = []
                for path in paths:
                    name = relative(owner, path)
                    source = original.read(name)
                    self.assertEqual(runtime.read(name), source, name)
                    scripts.append(source)
                # 事件须单独核对，61114 和 61115 的越界结果保留在原档，不能扩充槽表。
                events = {int(slot) for source in scripts[::4]
                          for slot in re.findall(rb'\[return\]\s+(\d+)', source)}
                self.assertEqual(events, {
                    61114: {1}, 61115: {7, 12}, 61104: {1}, 61108: {5},
                    56105: {4, 5}, 56104: {1, 2}, 61109: {2, 3},
                }.get(mob, set()))
                # 每组的第三项是 546140(2)，目的地和移动方式的返回值不算进攻击。
                returns = set()
                for source in scripts[2::4]:
                    returns.update(map(int, re.findall(rb'\[return\]\s+(\d+)', source)))
                    if mob in (61101, 56104):
                        self.assertRegex(source, rb'\[my state\]\s+1')
                # 7A6DF0 阻止状态 1 进入周期入口。61115 的 12 超出了本模板攻击表。
                if mob in (61101, 56104):
                    self.assertEqual(returns - expected, {1, 2})
                    returns -= {1, 2}
                if mob == 61115:
                    self.assertEqual(returns - set(range(count)), {12})
                    returns.discard(12)
                self.assertEqual(returns, expected)
                self.assertLess(max(returns), count)

    def test_external_commands(self):
        """全档核对未见入口的模板是否另有外部攻击命令，进攻与移动的返回值分开。"""
        original = Archive.open(load_sources()['client'] / 'Script.pvf')
        missing = {61101, 56102, 61103, 61115, 61108, 61100}
        commands = {}
        for path in original.by_path:
            if not path.endswith(('.act', '.obj', '.mob', '.key')):
                continue
            source = original.read(path).lower()
            if b'[attack_command]' not in source:
                continue
            source = b' '.join(source.split())
            targets = set()
            for group in re.findall(rb'\[is index\] (.*?) \[/is index\]', source):
                targets.update(map(int, group.split()))
            if not targets:
                self.assertIn('/grim_crazy_ghost/', path)
            if targets & missing:
                self.assertIn(b'[is index] 61100 61101 61104 [/is index]', source)
                self.assertIn(b'[send message] [attack_command] 3 1 2000', source)
                self.assertTrue(path.endswith('/vangelis/action/summon.act'))
            commands[path] = source.count(b'[attack_command]')
        self.assertEqual(sum(commands.values()), 28)
        self.assertEqual(commands['monster/newmonsters/gbl/vangelis/action/summon.act'], 1)
        self.assertEqual(commands['passiveobject/actionobject/monster/action/darkattack2.act'], 1)

    def test_original_think(self):
        """直接执行 7AC930 的思考门和状态请求前置，隔离时钟、选人、AI 返回和控制权查询。"""
        m = PassiveActionMachine()
        monster, ai = m.obj, m.obj + 0xa000
        m.write(monster, 0xdf48a4)
        m.write(monster + 0x3008, ai)
        m.write(monster + 0x3018, 1)
        m.write(monster + 0x2fa8, 100)
        m.write(monster + 0x2610, m.slots, m.slots + 96)
        m.write(ai, monster)
        m.stub(0x545a60, 0)
        m.stub(0x545a20, 0, result=1)
        m.stub(0x547560, 0)
        m.stub(0x546140, 1, 1, result=0)
        m.stub(0x92b830, 0)
        m.stub(0xbc3b90, 0, result=2000)
        m.stub(0x4a8e70, 0, result=1)
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        for state in (1, 0):
            m.write(monster + 0x1e20, state)
            m.log.clear()
            m.cpu.reg_write(UC_X86_REG_ECX, monster)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.run(0x7ac930, 0x7ac4a0 if state == 0 else 0x7acaa8)
            self.assertEqual([args for pc, _, args in m.log if pc == 0x546140], [[2]] if state == 0 else [])
            self.assertEqual([m.read(ai + offset) for offset in (0x308, 0x2d0)], [0, 0])
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EDI), 0)

    def test_original_count(self):
        """保留原队伍、类型、生命、矩形与逐行累加，仅给世界、坐标、字段和实参读取提供夹具。"""
        m = PassiveActionMachine()
        mob, ai, node, world, arr, values = [m.obj + n for n in (0, 0xa000, 0xb000, 0xc000, 0xd000, 0xe000)]
        vt = 0xdf48a4
        m.write(mob, vt)
        m.write(mob + 0x2cf8, 1)
        m.write(ai, mob)
        m.write(node + 4, ai)
        m.write(node + 0x18, 20)
        m.write(world + 0x90, arr, arr + 4)
        m.write(arr, mob)
        m.cpu.mem_write(values, struct.pack('<7f', 150, 150, 100, 100, 1, 2, -1))
        # 53DFC0 按 16 位键查参数表，此处读取同键的连续夹具。5427F0 记录变量 7 的浮点位型。
        reader = bytes.fromhex('8b442404 0fb700 8d0485') + struct.pack('<I', values) + bytes.fromhex('c20400')
        m.cpu.mem_write(0x53dfc0, reader)
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        for offset, argc, result in [(0x60, 0, world), (0x1d0, 0, 0), (0x2c, 1, 1),
                                     (0x98, 0, 400), (0x9c, 0, 200), (0xcc, 0, 1)]:
            m.stub(m.read(vt + offset), argc, result=result)
        m.stub(0x5427f0, 3, 3)
        for dead in (0, 1):
            m.log.clear()
            m.write(mob + 0x1e18, dead)
            self.assertEqual(m.call(0x53b2c0, node) & 255, 1)
            self.assertEqual(m.log[-1], (0x5427f0, node, [7, 0 if dead else 0x3f800000, 0]))
        m.write(mob + 0x1e18, 0)
        for t in (14, 15, 16):
            m.write(node + 0x18, t)
            self.assertEqual(m.call(0x53b2c0, node) & 255, 0)

    def test_periodic(self):
        """只读正常更新进入的攻击与实际广播，不执行指定槽回放。"""
        OUT.mkdir(parents=True, exist_ok=True)
        cases = list(scenarios())
        (OUT / 'cases.json').write_text(json.dumps(cases))
        binary = os.environ.get('DNF_GAME_TEST_BINARY')
        command = [binary] if binary else [
            'cargo', 'test', '--locked', '--offline', '--config', 'profile.dev.package.dnf-game.opt-level=0',
            '-p', 'dnf-game', '--lib', '--',
        ]
        result_file = OUT / 'natural.jsonl'
        result_file.unlink(missing_ok=True)
        idle_file = OUT / 'idle.jsonl'
        idle_file.unlink(missing_ok=True)
        run = subprocess.run([*command, '--include-ignored', 'gbl_natural::'], cwd=ROOT, text=True,
                             stdout=subprocess.PIPE, env=dict(os.environ, GBL_NATURAL=str(OUT), CARGO_PROFILE_TEST_DEBUG='0'))
        print(run.stdout)
        self.assertEqual(run.returncode, 0)
        for name in ('attacks', 'conditions', 'empty_target', 'friendly_room', 'starfish', 'projectile'):
            self.assertIn('::gbl_natural_' + name + ' ... ok', run.stdout)
        records = [json.loads(line) for line in result_file.read_text().splitlines()]
        untouched = [json.loads(line) for line in idle_file.read_text().splitlines()]
        self.assertEqual({c['case'][3] for c in cases}, set(TREES) | {61728, 61459})
        self.assertEqual(len(records), 4 * sum(len(c['probes']) for c in cases))
        self.assertEqual(len(untouched), 4 * sum(len(c['idle']) for c in cases))
        for scenario in cases:
            case, probes, idle = scenario['case'], scenario['probes'], scenario['idle']
            mob = case[3]
            count, expected = (TREES | {61728: (1, {0}), 61459: (0, set())})[mob]
            # 实战还会观察到 61106 命中转招以及 61109 在命中角色时触发的低血量事件。
            chained = {61106: {1, 2}, 61109: {3}}.get(mob, set())
            for rank in range(4):
                with self.subTest(case=case, rank=rank):
                    stationary = [r['play'] for r in untouched if r['case'] == case and r['rank'] == rank]
                    self.assertEqual([p['probe'] for p in stationary], list(map(list, idle)))
                    if idle:
                        self.assertTrue(any(p['periodic'] for p in stationary))
                        for p in stationary:
                            self.assertEqual(p['hp'][0], p['hp'][1])
                            self.assertLessEqual(set(map(int, p['periodic'])), expected)
                            self.assertEqual(set(map(int, p['attacks'])), set(p['wire']))
                    runs = [r['play'] for r in records if r['case'] == case and r['rank'] == rank]
                    self.assertEqual([p['probe'] for p in runs], list(map(list, probes)))
                    observed, selected = set(), set()
                    for p in runs:
                        self.assertEqual(p['slots'], list(range(count)))
                        states = set(map(int, p['attacks']))
                        self.assertEqual(states, set(p['wire']))
                        observed.update(states)
                        selected.update(map(int, p['periodic']))
                        self.assertTrue(all(ms >= 2000 for ms in p['periodic'].values()))
                    self.assertEqual(selected, expected)
                    self.assertEqual(observed, expected | chained)
                    if mob == 61114:
                        self.assertTrue(all(p['loss'] == 0 for p in runs))


if __name__ == '__main__':
    unittest.main()
