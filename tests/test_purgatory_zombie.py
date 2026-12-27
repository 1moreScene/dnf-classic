"""炼狱 210、211 原版虚表、模式与命中分派，配合真实 MAP 双席回放。"""
import json
import os
import re
import struct
import subprocess
import tempfile
import unittest
from pathlib import Path

from test_monster_slot_evidence import Archive, Constructors, ROOT, dispatch, registry
from test_sky_dragon import scene


class PurgatoryZombie(unittest.TestCase):
    """原版 EXE 与 PVF 各自提供独立证据。"""

    def test_factory(self):
        """由怪物工厂确认两个最终虚表和被动物件更新入口。"""
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        mobs = registry(pvf, 'monster')
        image = Constructors()
        for mob, name, ctor, vt, values in (
            (210, 'CNZombieZombie', '7b8b30', 'e1874c', [2, 5]),
            (211, 'CNZombieHollowEye', '7b8ba0', 'e18e44', [2, 6, 33, 104]),
        ):
            self.assertEqual(dispatch(image, mob), [name, ctor, vt, '838310', '8394c0', '8379f0'])
            self.assertEqual([image.read(int(vt, 16)+n) for n in
                              (0x268, 0x28c, 0x42c, 0x5ec, 0x654, 0x6ec)],
                             [0x839040, 0x837c40, 0x8379a0, 0x838090, 0x837d30, 0x8386f0])
            raw = pvf.read(mobs[mob]).decode('cp949', 'replace')
            self.assertEqual(list(map(int, re.search(r'\[int data\]([^\[]+)', raw)[1].split())), values)
        self.assertEqual(image.read(0xd880dc+0x194), 0x6d2110)
        self.assertEqual(image.read(0xd880dc+0x268), 0x6d1ff0)
        self.assertEqual(image.read(0xd88474+0x194), 0x6d20a0)

    def test_mode(self):
        """隔离 50B180 的公用逻辑，执行 8379F0 的全部模式分支。"""
        m, obj, _, calls, stub = scene()
        vt = 0xe1874c
        m.write(obj, vt)
        init, change = m.read(vt+0x6dc), m.read(vt+0x618)
        stub(0x50b180)
        stub(init)
        stub(change, 1)
        for mode in range(17):
            for target in (0, 1):
                calls.clear()
                m.write(obj+0x22dc, mode)
                m.write(obj+0x2430, target)
                m.call(0x8379f0, obj)
                expected = [(0x50b180,)]
                if mode == 0:
                    expected.append((init,))
                elif mode == 4 and not target:
                    expected.append((change, 13))
                elif mode in (13, 14, 15) and target:
                    expected.append((change, 4))
                self.assertEqual(calls, expected, (mode, target))

    def test_bleeding(self):
        """8386F0 对连续出血目标只追加一次移速、命令图形和抓咬概率，目标台词独立请求。"""
        m, obj, _, calls, stub = scene()
        vt, victim, target_vt, stats = 0xe1874c, 0x2020000, 0x2030000, 0x2040000
        m.write(obj, vt)
        m.write(obj+0x2430, victim)
        m.write(obj+0x2610, stats+0x1000)
        m.write(obj+0x3028, 0, 0x3f800000)
        m.write(victim, target_vt)
        m.write(target_vt+0x2c, 0x2050000)
        m.write(target_vt+0x434, 0x2060000)
        stub(0x2050000, 1, 1)
        m.cpu.mem_write(0x2060000, b'\xa1' + struct.pack('<I', victim+4) + b'\xc2\x04\x00')
        stub(m.read(vt+0x368), 1, stats)
        stub(m.read(vt+0x36c), 1)
        for pc in (0x46f2f0, 0x46f410, 0x4ae1f0, 0x5151a0):
            stub(pc, 1)
        stub(0x4c3370, 2)
        stub(0x92b830)
        stub(0x501530, 2)
        for bleeding, changed in [(1, True), (1, False), (0, True), (0, False)]:
            calls.clear()
            m.write(victim+4, bleeding)
            m.call(0x8386f0, obj)
            self.assertEqual(m.read(obj+0x3028), bleeding)
            self.assertEqual((0x4c3370, 0, 0) in calls, bool(bleeding and changed))
            self.assertEqual((0x501530, 24, 0) in calls, bool(bleeding))
            for pc in ((0x46f2f0, 0x4ae1f0) if bleeding else (0x46f410, 0x5151a0)):
                self.assertEqual(any(c[0] == pc for c in calls), changed)

    def test_frame_and_layers(self):
        """838310 精确比较当前帧，第 6 帧只发一次，动作完成后经 837960 撤销两份附层。"""
        m, obj, _, calls, stub = scene()
        vt, body, particle = 0xe18e44, 0x2020000, 0x2030000
        m.write(obj, vt)
        m.write(obj+0x3019, 1)
        stub(0x50d200)
        stub(m.read(vt+0x100), 0, body)
        stub(m.read(vt+0x2d4), 1, particle)
        stub(0x837b20, 1)
        extra, remove = m.read(vt+0x3b0), m.read(vt+0x108)
        stub(extra, 1, body)
        stub(remove, 1)
        for frame, expected in [(5, False), (7, False), (6, True), (6, False)]:
            calls.clear()
            m.write(body+0xf8, frame)
            m.call(0x838310, obj)
            self.assertEqual((0x837b20, particle) in calls, expected)
        calls.clear()
        m.write(body+0x168, 0x20)
        m.call(0x838310, obj)
        self.assertEqual(calls[-4:], [(extra, 2), (remove, body), (extra, 3), (remove, body)])
        self.assertEqual(m.read(obj+0x3019) & 255, 0)

    def test_shake(self):
        """837C40 只处理抓咬目标本人的通知，每满一个时长组减少一次上限。"""
        m, obj, _, calls, stub = scene()
        vt, victim, victim_vt = 0xe1874c, 0x2020000, 0x2030000
        m.write(obj, vt)
        m.write(obj+0x3008, victim)
        m.write(obj+0x3010, 3, 0)
        m.write(victim, victim_vt)
        m.write(victim_vt+0x98, 0x2040000)
        m.write(victim_vt+0x4ec, 0x2050000)
        stub(0x2040000, 0, 90)
        stub(0x2050000)
        stub(m.read(vt+0x23c), 0, 17)
        stub(m.read(vt+0x3b0), 1, victim)
        stub(0xad8720, 1, 600)
        for offset, value in [(0x98, 50), (0x9c, 61), (0xa0, 0)]:
            stub(m.read(vt+offset), 0, value)
        stub(m.read(vt+0x8c), 3)
        m.call(0x837c40, obj, victim+4)
        self.assertFalse(calls)
        for sequence, limit in enumerate([3, 3, 2, 2, 2, 1, 1], 1):
            m.call(0x837c40, obj, victim)
            self.assertEqual(m.read(obj+0x3010), limit, sequence)
        self.assertEqual(calls.count((0x2050000,)), 6)

    def test_throw(self):
        """837B20 从对象级参数取伤害，按方向取不同偏移，发射后调用音效接口。"""
        m, obj, _, calls, stub = scene()
        vt, ptl = 0xe18e44, 0x2020000
        m.write(obj, vt)
        m.write(obj+0x3024, 99)
        facing, fire, sound = [m.read(vt+n) for n in (0xcc, 0x2cc, 0x118)]
        stub(fire, 13)
        stub(sound, 4)
        m.cpu.mem_write(facing, b'\xa1' + struct.pack('<I', ptl+4) + b'\xc3')
        for right in (0, 1):
            m.write(ptl+4, right)
            calls.clear()
            m.call(0x837b20, obj, ptl)
            self.assertEqual(calls[0], (fire, 30004, 99, ptl, 0, 40 if right else 30, 0, 50, 4, 0, 0, 0, 0, 0))
            self.assertEqual(calls[1][0:2], (sound, 0xe79944))

    def test_explode(self):
        """执行 6D1FF0 的控制席、STUCK 和 +32C 三道门，验证由原始创建者而非弹体生成 30005。"""
        m, obj, _, calls, stub = scene()
        vt, victim, victim_vt, creator = 0xd880dc, 0x2020000, 0x2030000, 0x2040000
        m.write(obj, vt)
        m.write(obj+0x528, creator)
        m.write(victim, victim_vt)
        m.write(victim_vt+0x32c, 0x2050000)
        m.write(victim_vt+0x2c, 0x2060000)
        stub(0x2060000, 1, 1)
        for slot, value in [(0x98, 91), (0x9c, 22), (0xa0, 13), (0xcc, 1)]:
            stub(m.read(vt+slot), 0, value)
        stub(0x4aa6d0, 3)
        stub(0x4fa3a0, 12)
        # 4FA3A0 的参数由调用者弹栈，保留记录钩子并改回普通 ret。
        m.cpu.mem_write(0x4fa3a0, b'\xc3')
        m.cpu.mem_write(0x4a8e70, b'\xa1' + struct.pack('<I', creator+4) + b'\xc3')
        m.cpu.mem_write(0x2050000, b'\x8b\x54\x24\x04\xa1' + struct.pack('<I', creator+8) + b'\x89\x02\xc2\x08\x00')
        for controls in (0, 1):
            for percent in (0, 100):
                m.write(creator+4, controls, percent)
                for stuck in (0, 1):
                    calls.clear()
                    m.call(0x6d1ff0, obj, victim, 0, stuck)
                    actual = [c for c in calls if c[0] == 0x4fa3a0]
                    expected = [(0x4fa3a0, creator, 30005, 0, 91, 22, 13, 1, 0, 0, 0, 0, 0)]
                    self.assertEqual(actual, expected if controls and percent and not stuck else [])
                    self.assertEqual(calls[-1], (0x4aa6d0, victim, 0, stuck))

    def test_replay(self):
        """在同一份资源上运行出生、抓取、攻击物件及旧地图回归。"""
        program = os.environ.get('DNF_PURGATORY_TEST_PROGRAM') or os.environ.get('DNF_GAME_TEST_PROGRAM')
        cmd = [program] if program else [
            'cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
            'test', '--offline', '--locked', '-p', 'dnf-game', '--lib', '--',
        ]
        tests = ['purgatory_zombie_target', 'purgatory_zombie_bite', 'purgatory_zombie_eye',
                 'purgatory_zombie_lethal',
                 'monster_attack_sync', 'monster_attack_throws', 'zombie_reaction_sync']
        run = subprocess.run([*cmd, *tests, '--nocapture'], cwd=ROOT, stdout=subprocess.PIPE,
                             encoding='utf-8', errors='replace')
        self.assertEqual(run.returncode, 0, run.stdout)
        for name in tests:
            self.assertIn(f'::{name} ... ok', run.stdout)
        # 只采集自然调度及改变目标距离的回放，排除直接指定攻击槽的 plays。
        with tempfile.TemporaryDirectory() as tmp:
            data = Path(tmp)
            (data/'cases.json').write_text(json.dumps([[23, 3401, 0, 211, 32, 0],
                                                       [23, 3401, 1, 210, 32, 0]]))
            subprocess.run([*cmd, 'monster_action_audit', '--ignored'], cwd=ROOT, check=True,
                           env=dict(os.environ, MONSTER_AUDIT=tmp, PALACE_PROBES='1'))
            observed = {}
            for case in map(json.loads, (data/'combat.jsonl').read_text(encoding='utf-8').splitlines()):
                states = set(case['natural']['states'])
                for probe in case['probes']:
                    states.update(probe['states'])
                observed[case['case'][3]] = states
            self.assertEqual(observed, {210: {0, 1}, 211: {0, 1, 2}})


if __name__ == '__main__':
    unittest.main()
