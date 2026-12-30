"""用本地 Citris-60 原程序核对直线弹控制权及飞行命中与爆炸的分界。"""
from itertools import product
from struct import pack
import unittest

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows


def fixture():
    """保留 4A8E70 的实际比较，用最小物件替代外部归属查询和高度接口。"""
    m = OriginalGameWindows()
    obj = m.manager
    m.cpu.mem_write(0x4A9980, b'\xb8' + pack('<I', obj) + b'\xc3')
    m.cpu.mem_write(0x4084A0, b'\xa1' + pack('<I', obj + 0x1000) + b'\xc3')
    return m


class GunnerProjectile(unittest.TestCase):
    """固定版本哈希由原映像加载器核对。各次执行独立设置物件、控制席与调用栈。"""

    def test_specializations(self):
        """从两份原档逐列区分本职、觉醒及共用技能，防止遗漏不带投射物的被动和精通。"""
        from test_gunner_joint import original_rows
        from at_launcher_roster import collect
        paths = (
            {5, 9, 10, 11, 15, 20, 22, 23, 24, 26, 32, 35, 51, 55, 60, 72},
            {17, 21, 34, 36, 39, 40, 41, 44, 45, 52, 62, 71, 73, 74, 75, 88, 89, 92, 173},
            {28, 29, 42, 43, 46, 50, 59, 63, 79, 80, 81, 83, 91, 183, 187},
            {1, 2, 31, 38, 48, 49, 53, 57, 58, 61, 76, 77, 78, 82, 87, 90},
        )
        awakened = {2: ({64, 66}, {54, 65}, {67, 68}, {69, 70}),
                    5: ({94, 100}, {93, 97}, {95, 96}, {98, 99})}
        for job, rows in [(2, original_rows()), (5, {r['id']: r for r in collect()[0]})]:
            for i, branch in enumerate(paths, 1):
                normal = {k for k, r in rows.items() if r['maximum'][i] and not r['maximum'][0]
                          and i in r['fit']}
                second = {k for k, r in rows.items() if r['second'] and r['second'][i * 2]
                          and 1 in r['awakening']}
                self.assertEqual(normal, branch, (job, i))
                self.assertEqual(second, awakened[job][i - 1], (job, i))

    def test_particle_control(self):
        """4AAED8 到 4AAF05 只让控制席查询 PTL 存活并申请注销。"""
        m = fixture()
        obj, cpu = m.manager, m.cpu
        table, motion, particle = obj + 0x2000, obj + 0x3000, obj + 0x4000
        m.write(obj, table)
        m.write(obj + 0xB4, 0x21)
        m.write(obj + 0xC8, motion)
        m.write(motion + 0x78, particle)
        m.write(particle, table)
        m.write(table + 0x16C, 0x4A9980)
        m.write(table + 0x34, table + 0x500)
        m.write(table + 0x170, table + 0x600)
        # +34 记录查询并读入本轮存活位，+170 只计数，不向真实网络提交。
        cpu.mem_write(table + 0x500, b'\xff\x05' + pack('<I', obj + 0x800)
                      + b'\xa1' + pack('<I', obj + 0x804) + b'\xc3')
        cpu.mem_write(table + 0x600, b'\xff\x05' + pack('<I', obj + 0x808) + b'\xc2\x04\0')
        for control, alive in product([0, 1], repeat=2):
            m.write(0x10DC134, obj if control else motion)
            m.write(obj + 0x800, 0, alive, 0)
            cpu.reg_write(UC_X86_REG_ESI, obj)
            cpu.reg_write(UC_X86_REG_ESP, m.stack)
            cpu.emu_start(0x4AAED8, 0x4AAF05, count=500)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x4AAF05)
            self.assertEqual(m.read(obj + 0x800), control)
            self.assertEqual(m.read(obj + 0x808), control and not alive)

    def test_flight_impact(self):
        """执行 13h 调度、原 +268 和 +2A0，核对请求槽、当前状态和空战导弹的地面标志。"""
        m = fixture()
        obj, other, frame = m.manager, m.manager + 0x2000, m.stack
        cpu = m.cpu
        # 只截断父类通用接触回调，不替换派生类和 4FC5B0 的请求处理。
        cpu.mem_write(0x4AA6D0, b'\xc2\x0c\0')
        for table, z, phase, control, stuck in product(
                [0xD6A304, 0xD7F794, 0xD6ED54], [40, 41], [2, 3], [False, True], [0, 1]):
            cpu.mem_write(obj, bytes(0x1100))
            m.write(obj, table)
            m.write(obj + 0xB4, 0x21)
            m.write(obj + 0x7F4, phase)
            m.write(obj + 0x480, 1, -1)
            m.write(obj + 0x1000, z)
            m.write(0x10DC134, obj if control else other)
            m.write(frame + 0xB, stuck)
            for reg, val in [(UC_X86_REG_ESP, frame - 0x200), (UC_X86_REG_EBP, frame),
                             (UC_X86_REG_EBX, 0), (UC_X86_REG_EDI, obj), (UC_X86_REG_ESI, other)]:
                cpu.reg_write(reg, val)
            cpu.emu_start(0x944721, 0x94473C, count=5000)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x94473C)
            self.assertEqual(m.read(obj + 0x7F4), phase)
            flight, explosion = (3, 2) if table == 0xD6ED54 else (2, 3)
            expected = control and phase == flight
            self.assertEqual(m.read(obj + 0x484), explosion if expected else 0xFFFFFFFF)
            if expected and table == 0xD6A304:
                self.assertEqual(m.read(m.read(obj + 0x48C)), int(z <= 40))


if __name__ == '__main__':
    unittest.main()
