"""由原客户端脚本选出天界所有实际摆放模板，通过正式房间、角色与战斗运行时回放。"""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'artifacts' / 'antberr'
sys.path.insert(0, str(ROOT / 'tools'))
from audit_antberr import Archive, CLIENT, inventory, registry
from reference_passive_action import PassiveActionMachine
from test_monster_slot_evidence import Constructors, dispatch
from unicorn.x86_const import UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_ESP

CARGO = ['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
         '--config', 'profile.dev.package.dnf-pvf.opt-level=0',
         '--config', 'profile.dev.package.dnf-client.opt-level=0', 'test', '--offline', '--locked']


def cases(census):
    """不依赖默认任务状态生成的 MAP 子集，保留同模板普通行与领主行两种身份。"""
    pvf = Archive.open(CLIENT / 'Script.pvf')
    tables = {k: registry(pvf, k) for k in ('dungeon', 'monster', 'aicharacter', 'passiveobject')}
    _, _, summary, maps = inventory(pvf, census, tables)
    examples = {}
    for dungeon, record in summary.items():
        script = pvf.read(tables['dungeon'][dungeon])
        level = int(re.search(rb'\[basis level\]\s*(\d+)', script)[1])
        for room in record['rooms']:
            body = pvf.read(maps[room]['path']).decode('cp949')
            for block in re.findall(r'\[monster\](.*?)\[/monster\]', body, re.S):
                tokens = iter(block.split())
                for i, row in enumerate(zip(*([tokens] * 10), strict=True)):
                    kind = {'`[normal]`': 0, '`[boss]`': 3}[row[9]]
                    index = int(row[0])
                    actual = int(row[2]) + (level if int(row[1]) else 0)
                    examples.setdefault((index, kind), [dungeon, room, i, index, actual, kind])
            for i, index in enumerate(maps[room]['apcs']):
                raw = pvf.read(tables['aicharacter'][index])
                actual = int(re.search(rb'\[minimum info\](.*?)(?=\[)', raw, re.S)[1].split()[5])
                examples.setdefault((index, 5), [dungeon, room, i, index, actual, 5])
    # 两类事件各自按 DGN 声明构造通知 29，验证接收与战斗，不等于频道已开启活动。
    for dungeon, record in summary.items():
        script = pvf.read(tables['dungeon'][dungeon])
        level = int(re.search(rb'\[basis level\]\s*(\d+)', script)[1])
        first = next(r for r in examples.values() if r[0] == dungeon and r[5] == 0)
        for index in record['events']:
            examples[dungeon, index] = [dungeon, first[1], first[2], index, level, 0]
    return list(examples.values())


class Antberr(unittest.TestCase):
    """分别验证选招、强制回放、全图摆放、机关与控制权。"""

    def test_original_cycle(self):
        """执行 AE787C 至 AE78A4。零时长末帧未停留时，回零不再重置光雷的计时触发器。"""
        m = PassiveActionMachine()
        trigger = m.obj + 0x11000
        m.write(m.action + 0x90, trigger, trigger + 0x1c)
        animation = m.read(m.action + 0x20)
        for frame, executed, zero in [(0, 0, 1), (0, 1, 1), (0, 1, 1), (1, 1, 0), (0, 0, 1)]:
            m.write(trigger + 0x10, 7, 0, 0x101)
            m.write(animation + 0xf8, frame)
            m.cpu.reg_write(UC_X86_REG_ESI, m.action)
            m.cpu.reg_write(UC_X86_REG_EBX, 0)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.run(0xae787c, 0xae78a4)
            self.assertEqual(m.read(trigger + 0x10), 7)
            self.assertEqual(m.read(trigger + 0x18), 1 | (executed << 8))
            self.assertEqual(m.read(m.action + 0xac) & 255, zero)

    def test_original_factory(self):
        """执行同版工厂和缺粒子时的原销毁分支。只检查对应的虚表槽和跳转。"""
        self.assertEqual(hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                         '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')
        for index in (8032, 8033, 8064, 8847, 8333, 8824, 8044, 8401, 8336, 8337, 8846):
            self.assertEqual(PassiveActionMachine().factory(index), 0x610bea)
        machine = PassiveActionMachine()
        for slot, impl in [(0x248, 0x4fed50), (0x24c, 0x4fb7f0), (0x268, 0x4aa6d0),
                           (0x368, 0x4a9ed0), (0x170, 0x4aba40), (0x168, 0x4ada00)]:
            self.assertEqual(machine.read(0xd4cb04 + slot), impl)
        machine.cpu.reg_write(UC_X86_REG_ESI, machine.obj)
        machine.write(machine.obj + 0x7a0, 0)
        machine.run(0x4adbc9, 0x4adc4f)

    def test_replay(self):
        """保留逐槽两朝向的实测值。自然运行另外记录，无目标状态不能用指定技能的结果代替。"""
        OUT.mkdir(parents=True, exist_ok=True)
        census = json.loads(subprocess.check_output(CARGO[:7] + ['run', '--offline', '--locked',
                            '-q', '-p', 'dnf-game', '--example', 'dungeon_object_audit'], cwd=ROOT))
        rows = cases(census)
        self.assertEqual(len({r[3] for r in rows if r[5] != 5}), 20)
        self.assertEqual(len(rows), 33)
        original = Constructors()
        for index in sorted({r[3] for r in rows if r[5] != 5}):
            self.assertEqual(dispatch(original, index),
                             ['CNAIMonster', '7acf30', 'df48a4', '7ad8a0', '7ad0c0', '7ab4a0'])
        self.assertEqual(sum(r[5] == 5 for r in rows), 8)
        (OUT / 'cases.json').write_text(json.dumps(rows))
        subprocess.run(CARGO + ['-p', 'dnf-game', '--lib', 'monster_action_audit', '--', '--ignored'],
                       cwd=ROOT, env=dict(os.environ, MONSTER_AUDIT=str(OUT), UNDERFOOT_PROBES='1',
                                          MONSTER_ROOM_REPLAY='1'), check=True)
        results = [json.loads(line) for line in (OUT / 'combat.jsonl').read_text().splitlines()]
        self.assertEqual([r['case'] for r in results], rows)
        for entry in results:
            self.assertNotIn('error', entry)
            for slot in entry['slots']:
                self.assertEqual(len(slot['plays']), 2)
                self.assertTrue(slot['enabled'], (entry['case'], slot['slot']))
                self.assertTrue(all(p['exited'] for p in slot['plays']), (entry['case'], slot))
                if entry['case'][3] in (61333, 56503, 61803):
                    expected = {(61803, 0): [8201, 8206], (61333, 0): [8044, 8846], (56503, 0): [8401] * 3,
                                (56503, 2): [8401] * 5, (56503, 3): [8336, 8337]}
                    for play in slot['plays']:
                        self.assertEqual(sorted(o[0] for o in play['objects']),
                                         expected.get((entry['case'][3], slot['slot']), []), play)
        self.assertEqual(sum(len(r['slots']) for r in results), 90)

    def test_rooms(self):
        """走房间构建、判交及客户端离屏渲染入口。"""
        subprocess.run(CARGO + ['-p', 'dnf-game', '-p', 'dnf-client', '-p', 'dnf-server', '--lib', '--bins',
                                'antberr', '--', '--test-threads=1'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
