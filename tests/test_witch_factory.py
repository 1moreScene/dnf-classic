"""离线回放技艺融合的 23063、23065、23066 原指令。"""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from witch_factory import Archive, Factory, ROOT, build


class WitchFactoryTests(unittest.TestCase):
    """按实际技能输入、控制权、时钟、收发顺序检查两座装置。"""

    @classmethod
    def setUpClass(cls):
        """从当前原件重跑并取回每段指令的摘要。"""
        cls.trace = build()
        cls.pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')

    def test_sources(self):
        """固定同版客户端、脚本版本、关键分支和压缩包脚本路径。"""
        self.assertEqual(self.trace['exe'],
                         '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')
        self.assertEqual(self.trace['pvf'],
                         'a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697')
        self.assertEqual(self.trace['version'], 50325)
        self.assertEqual(self.trace['ranges']['frost'][2],
                         'fa837b3f01d912d266fae9e54fb5b993435e6453af8113fa60980fb47e7f06d9')
        self.assertEqual(self.trace['ranges']['lantern'][2],
                         '387d0fba859d2054fb12c50115932a1b10f6fbd2b4b53f21d981c62ed193d682')
        self.assertEqual(len(self.trace['files']), 7)

    def test_keys_byte(self):
        """攻击与再次发动命令同帧计一次，早期换算后截低字节，保留整一秒端点。"""
        self.assertEqual(self.trace['keys'], [[], ['attack', '109'], ['attack'], ['attack', '109']])
        self.assertEqual(self.trace['samples'], [[80, 2, 500, 244], [300, 2, 133, 133],
                         [999, 2, 40, 40], [1000, 2, 40, 40], [1030, 2, 40, 40],
                         [1031, 1, 20, 20], [1080, 1, 20, 20], [1081, 0, 0, 0]])
        self.assertEqual(Factory(self.pvf).ratio(0), [0, 0, 0, 0])

    def test_send(self):
        """发射后按主角控制席发送，回送前保持原周期，接管不补已被消耗的时刻。"""
        for name, kind, params, times, period in [
                ('lantern', 23063, [1400, 700, 1400], [0, 1001, 3003], 1001),
                ('frost', 23065, [400, 200, 400], [500, 786, 1358], 286)]:
            trace = self.trace[name]
            self.assertEqual(trace['parameters'], params)
            self.assertEqual(trace['before'], params[0])
            self.assertEqual(trace['after'], [period, times[0], 1])
            self.assertEqual([s[0] for s in trace['shots']], times)
            self.assertEqual(trace['packets'], [
                dict(header=[26, 2], words=[0x1234, 0x5678], byte=0, payload=payload, size=1,
                     time=t, source=kind) for t, payload in zip(times, ['39', '00', '00'])])
        self.assertEqual(self.trace['lantern']['shots'][:2], [[0, 162, 236, 20, 0], [1001, 182, 236, 20, 1]])
        self.assertEqual(self.trace['frost']['shots'][0], [500, 172, 231, 155])

    def test_receive_edges(self):
        """收件由 BYTE 无符号扩展，超过 100 取终点，保持上次计划值和次数。"""
        for kind, expected in [(23063, [1400, 1393, 1001, 707, 700, 700, 700]),
                               (23065, [400, 398, 286, 202, 200, 200, 200])]:
            m = Factory(self.pvf)
            m.init(kind)
            m.actor_now = 1000
            m.advance([5] + [1005] * 10)
            base = 5 if kind == 23063 else 1005
            self.assertEqual([m.receive(b) for b in [0, 1, 57, 99, 100, 101, 255]],
                             [[period, base, 1] for period in expected])
            if kind == 23065:
                self.assertEqual([s[2] for s in m.speed[30::3]], [300, 301, 357, 399, 400, 400, 400])

    def test_frost(self):
        """状态 3 前十轮独立于连按，首发与循环声同帧，通知改变后三层速度。"""
        trace = self.trace['frost']
        self.assertEqual(trace['actions'], [[1, 1], [2, 2], [3, -1]])
        self.assertEqual(trace['sounds'], [[0, 'FCRAFT_FROST_START', -1], [500, 'FCRAFT_FROST_LOOP', 10000]])
        self.assertEqual(trace['speeds'], [[i * 50, j, 100 + 20 * i]
                         for i in range(1, 11) for j in range(1, 4)] + [[500, j, 357] for j in range(1, 4)])
        m = Factory(self.pvf)
        m.init(23065)
        m.actor_now = 1200
        m.advance([100, *([1100] * 9)])
        self.assertEqual(m.shots, [])
        self.assertEqual(m.read(m.obj + 0x8A8), 9)
        m.advance([1100, 1499, 1500])
        self.assertEqual([s[0] for s in m.shots], [1100, 1500])

    def test_lantern(self):
        """确认脉冲只写前三幅当前帧纵向倍率，朝向只改变传给绘制器的横向符号。"""
        trace = self.trace['lantern']
        self.assertEqual(trace['sounds'], [[0, 'HFURNACE_SUCC_LOOP', 10000]])
        self.assertEqual(trace['actions'], [[1, 1], [2, 2], [3, 3], [4, 4]])
        self.assertEqual(trace['speeds'], [])
        for row, value in zip(self.trace['pulse'], [1, 1.0225, 1.03, 1.0225, 1]):
            for v in row[:3]:
                self.assertAlmostEqual(v, value)
            self.assertIsNone(row[3])
        self.assertEqual(self.trace['draw'], [[sign, self.trace['pulse'][1][0]] for sign in [1, -1]])

    def test_frost_object(self):
        """三种外观依次检查命中、STUCK 和落地优先，后续回调只到基类。"""
        for case in self.trace['projectile']:
            i = case['variant']
            self.assertEqual(case['actions'], [[i * 2, None], [i * 2 + 1, 1]])
            self.assertEqual(case['remaining'], 0)
            self.assertEqual(case['base'], [int(case['first'] == 'stuck'), 0])
            self.assertEqual(case['freed'], [[0, 1]] if i == 2 else [])
            land = case['first'] == 'land'
            self.assertEqual(case['drops'], [[int(land), 0, 172, 231, 28 if land else 20, 0]] if i == 2 else [])

    def test_exit(self):
        """检查双向错时组的四层、翻转、尺度和停止音组，跨过首组 200 的边界。"""
        for case in self.trace['exit']:
            sign = case['direction'] * 2 - 1
            if case['kind'] == 23063:
                groups = [(80, 50, 20, 1.1), (0, -30, 80, 1.2)]
                path, z = 'LanternFactory', 70
            else:
                groups = [(170, 20, 100, 1.2), (70, -20, 20, 1.3)]
                path, z = 'FrostSpin', 95
            self.assertEqual(case['sounds'][-1], [0, None, 10000])
            self.assertEqual(case['path'], f'Particle/{path}Destroy.ptl')
            self.assertEqual(case['deleted'], [groups[0][0] + 200])
            self.assertEqual(case['first'][0], [0, 0, 172, 231, z, 0])
            for group, (delay, dx, dz, scale) in enumerate(groups):
                self.assertAlmostEqual(case['scales'][group], scale, places=6)
                for slot in range(1 + group * 4, 5 + group * 4):
                    self.assertEqual(case['first'][slot],
                                     [delay, slot, 172 + sign * dx, 236, 20 + dz, 1 - case['direction']])


if __name__ == '__main__':
    unittest.main()
