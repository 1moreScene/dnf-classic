"""核对完整 PTL 归档、实际发射器和固定版本原运动指令，不启动窗口。"""
import json
from pathlib import Path
import struct
import subprocess
import unittest

from reference_particle import OriginalParticle

ROOT = Path(__file__).resolve().parents[1]


class Particle(unittest.TestCase):
    """播放诊断和实际运行分开核对，避免以标签识别代替运动验证。"""

    @classmethod
    def setUpClass(cls):
        """构建当前工作树探针，并加载只读参考映像。"""
        cls.data = json.loads(subprocess.check_output(
            ["cargo", "run", "--offline", "--locked", "-p", "dnf-game", "--example", "particle_probe"],
            cwd=ROOT, timeout=600))
        cls.original = OriginalParticle()

    def test_archive(self):
        """按固定 PVF 统计声明、空文件、严格诊断及播放诊断。"""
        data = self.data
        self.assertEqual([data[k] for k in ("files", "tags", "empty", "strict")], [2321, 56, 1, 5])
        self.assertEqual(data["errors"], [])
        # 另外三份 fear1..3.ptl 有空的 [object] [/object]。
        self.assertEqual((data["graphics"], data["passive"]), (1273, 34))
        missing = json.loads((ROOT / "docs/pvf-script/evidence/ptl-missing-ani.json").read_text(encoding="utf-8"))
        self.assertEqual(data["missing"], {k: sorted(set(v)) for k, v in missing.items()})
        refs = {ref for paths in missing.values() for ref in paths}
        self.assertEqual((len(missing), len(refs)), (72, 193))
        from reference_pvf import Archive
        archive = Archive((ROOT / "dnf-client/Script.pvf").read_bytes())
        self.assertFalse((refs | {path + ".als" for path in refs}) & archive.by_path.keys())
        self.assertEqual(OriginalParticle().empty_animation() & 0x20, 0x20)
        self.assertEqual(data["map"], [1, 2, 3])

    def test_quality(self):
        """比较每帧负载浮点位和选档，包含严格五秒边界与手动切换。"""
        rows = self.data["quality"]
        self.assertEqual({row[3] for row in rows}, {0, 1, 2, 3})
        for (now, option, score, grade), expected in zip(rows, OriginalParticle().grades(rows), strict=True):
            self.assertEqual((score, grade), expected, (now, option))

    def test_refresh(self):
        """首帧、到期前一毫秒、到期帧和跨多个周期的长帧都按原定时器检查。"""
        times, scores, counts = zip(*self.data["refresh"])
        expected = OriginalParticle().batches(2, times, scores)
        self.assertEqual(list(counts), [count for count, _ in expected])

    def test_burst(self):
        """单批档位上限、离屏距离、本人来源和低档百分比的组合。"""
        original = OriginalParticle()
        for *args, count in self.data["bursts"]:
            self.assertEqual(count, original.burst(*args), args)

    def test_random(self):
        """跨发射器连续取样，每次读钟加三毫秒，显式种子分支不读钟。"""
        rows = self.data["sampled"]
        for (_, time, seed, batch), expected in zip(rows, OriginalParticle().samples(rows), strict=True):
            tick, state, blocks, choices = expected
            self.assertEqual((time, seed), (tick, state))
            for (position, angles, obj, moved, alpha), block, choice in zip(batch, blocks, choices, strict=True):
                self.assertEqual(position, list(struct.unpack_from("<3i", block)))
                self.assertEqual(angles, list(struct.unpack_from("<3i", block, 0x4c)))
                self.assertEqual(obj, choice)
                x, y, z, percent = self.original.motion(block, 357)
                self.assertEqual(moved, [x, y, z])
                self.assertAlmostEqual(alpha, percent / 100, places=6)

    def test_suppressed_landing(self):
        """93DD7B 的零档不产生运动块，93D435 检查真实高度，不能按固定秒数回收。"""
        original = OriginalParticle()
        for grade in (0, 1):
            self.assertEqual(original.burst(grade, 0x3f800000, 0, 2, 350, False, medium=0, life=0), 0)
        # FrostSpinObjectDestroy 的两根直线轴取随机上限，角度取原中心。
        for height, expected in [(135, (139, -2788, -17886)), (6000, (6004, 3077, -12021))]:
            block = struct.pack('<3i3H12iiH4iBiH2i', 350, 230, height, 1, 0, 1,
                                240, 240, 0, 0, 0, 0, 0, 0, 120, 120, 0, 0,
                                0, 0, 800, 0, 70, 0, 0, 0, 3, 100, 100)
            self.assertEqual(tuple(original.motion(block, t)[2] for t in (20, 3000, 7000)), expected)

    def test_mixed(self):
        """两份场景共用序列，缺帧对象按 PTL 寿命回收，后面的有效槽位不会前移。"""
        original = OriginalParticle()
        original.write(0xd015f8, 0x2008000)
        original.cpu.mem_write(0x2008000, b"\xb8" + struct.pack("<I", 77) + b"\xc3")
        # 先建两个发射器，每粒取三轴、方向、半径，另取振幅、周期、两个直线轴、变化间隔和寿命。
        draws = [original.call(0x92b830, 0, 0) for _ in range(2 + 2 * (3 * 11 + 3))]
        expected = [r % 3 for r in draws[35:38] + draws[71:]]
        self.assertIn(0, expected)
        self.assertIn(2, expected)
        self.assertEqual(self.data["mixed"], [expected, original.read(0x10285e8)])

    def test_motion(self):
        """混合直线、正弦、余弦，核对变速区间前后、旋转、朝向、重力与透明度。"""
        for change, right, age, position, alpha in self.data["motion"]:
            with self.subTest(change=change, right=right, age=age):
                index = ("keep changing", "keep last value", "ping pong").index(change)
                block = struct.pack("<3i3H12iiH4iBiH2i", 20, 200, 400, 1, 2, 3,
                                    340, 60, 100, 180, 100, 40, 0, 0, 310, 550, 600, 370,
                                    500, index, 25, 37, 15, -27, int(not right), 3000, 0, 90, 10)
                x, y, z, percent = self.original.motion(block, age)
                self.assertEqual(position, [x, y, z])
                self.assertAlmostEqual(alpha, percent / 100, places=6)

    def test_batches(self):
        """核对三档数量、发射完成位、批内年龄、修正坐标和顺序取材。"""
        for quality in range(3):
            rows = [r for r in self.data["emission"] if r[0] == quality]
            expected = self.original.batches(quality, [r[1] for r in rows])
            previous = center = 0
            for (_, now, finished, batch), (count, done) in zip(rows, expected, strict=True):
                self.assertEqual((len(batch), finished), (count, done))
                ages = self.original.ages(count, now - previous)
                for i, (at, x, obj) in enumerate(batch):
                    self.assertEqual(at, now - ages[i])
                    self.assertEqual(x, center + (now - center) * (i + 1) // count)
                    self.assertEqual(obj, min(i, 1))
                if count:
                    center = now
                previous = now


if __name__ == "__main__":
    unittest.main()
