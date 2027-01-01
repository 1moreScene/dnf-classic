"""用 Citris-60 的 CNCannonZepplin 虚表复核原攻击入口、发射次数和运动实参。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP
from reference_attack_info_exe import OriginalAttackInfo
from reference_physics_exe import ROOT
from reference_pvf import Archive


class ZepplinCannon(unittest.TestCase):
    """提供真实 PTL 的俯仰，隔离动作切换、附层时钟、场景创建和声音输出。"""

    def setUp(self):
        """保留派生类状态、控制权查询及 836490 原拷贝逻辑，在 +2CC 入口截获运动副本。"""
        self.exe = m = OriginalAttackInfo()
        m.reset()
        table = 0xE27C74
        m.write_i(m.actor, table)
        m.write_i(m.actor + 0x4C8, m.actor)
        m.write_i(0x10DC134, m.actor)
        m.protect(m.actor + 0x1E20, 8)
        self.assertEqual([m.read_i(table + s) for s in (0x238, 0x194, 0x6FC, 0x2CC)],
                         [0x837420, 0x837040, 0x836490, 0x4FA8F0])
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        bullet = pvf.read('monster/zepplin/particle/bullet.ptl')
        self.pitch = int(bullet.split(b'[rotation angle]', 1)[1].split()[1])
        self.ptl = m.allocate(0x67)
        self.front = m.allocate(0x170)
        m.write_i(m.actor + 0x3074, self.front)
        self.shots, self.states, self.sounds, self.angles = [], [], [], []
        # 837280 和 836AD0 为已经单独检查的共用部分，4BED80 及 ADABE0 的帧号由用例提供。
        for address, pop in ((0x837280, 16), (0x836AD0, 0), (0x8361A0, 4), (0x836280, 0),
                             (0x4BED80, 0), (0xADABE0, 0), (0xAD9BC0, 4),
                             (0x4F9180, 4), (0x4FA8F0, 52), (0x4FC5B0, 20),
                             (0x4A5F60, 16), (0xAD7AA0, 4)):
            m.cpu.mem_write(address, b'\xc2' + struct.pack('<H', pop))
            if address in (0x4F9180, 0x4FA8F0, 0x4FC5B0, 0x4A5F60, 0xAD7AA0):
                m.cpu.hook_add(UC_HOOK_CODE, self.capture, begin=address, end=address)

    def capture(self, cpu, address, size, context):
        """按 thiscall 读取发射原点、朝向、原生投射物编号，以及返回站立和声音调用。"""
        m = self.exe
        args = cpu.reg_read(UC_X86_REG_ESP) + 4
        if address == 0x4F9180:
            path = bytes(cpu.mem_read(m.read_i(args), 40)).decode('utf-16le').split('\0')[0]
            self.assertIn(path, ['Particle/Bullet.ptl', 'Particle/Bomb.ptl'])
            m.write_i(self.ptl + 0x50, self.pitch if path == 'Particle/Bullet.ptl' else 0)
            cpu.reg_write(UC_X86_REG_EAX, self.ptl)
        elif address == 0x4FA8F0:
            index, _, data, _, x, y, z, direction = struct.unpack('<8i', cpu.mem_read(args, 32))
            self.shots.append((index, x, y, z, direction, m.read_i(data + 0x50)))
        elif address == 0x4FC5B0:
            self.states.append(struct.unpack('<5i', cpu.mem_read(args, 20)))
        elif address == 0x4A5F60:
            self.sounds.append(bytes(cpu.mem_read(m.read_i(args), 26)).decode('utf-16le'))
        else:
            self.angles.append(struct.unpack('<f', cpu.mem_read(args, 4))[0])

    def test_fire(self):
        """模拟前炮管两帧，每帧重复回调两次，原锁定位须保证两次 +2CC 和一次声音。"""
        m = self.exe
        for slot in (0, 1):
            m.protect(m.actor + 0x20DC, slot)
            m.call(0x837420, [8, 0, 0, 0], m.actor)
            self.assertEqual(m.read_i(m.actor + 0x3068), 20)
            self.states.clear()
            for n in range(21):
                self.shots.clear()
                self.sounds.clear()
                self.angles.clear()
                step = min(n, 20 - n) if slot else 0
                m.call(0x8368E0, [], m.actor)
                self.assertEqual(len(self.angles), 4 * slot)
                for angle in self.angles:
                    self.assertAlmostEqual(angle, -10 * step * 0.01745328888888889, places=6)
                for frame in (0, 0, 1, 1):
                    m.write_i(self.front + 0xF8, frame)
                    m.call(0x837040, [], m.actor)
                self.assertEqual(self.shots, [
                    (30018, x - 9 * step, y, z, 4, self.pitch - 10 * step)
                    for x, y, z in [(65, 10, -44), (72, -10, -37)]
                ])
                self.assertEqual(self.sounds, ['AIRSHIP_SHOOT'])
                self.assertEqual(self.states, [(0, 0, 0, 0, 0)] if n == 20 else [])

    def test_bomb(self):
        """槽二由原 837420 当场投弹并请求站立，无须等待帧号。"""
        m = self.exe
        m.protect(m.actor + 0x20DC, 2)
        m.call(0x837420, [8, 0, 0, 0], m.actor)
        self.assertEqual(self.shots, [(30019, x, 0, 0, 4, 0) for x in (55, 0, -55)])
        self.assertEqual(self.states, [(0, 0, 0, 0, 0)])


if __name__ == '__main__':
    unittest.main()
