"""隔离执行 Citris-60 的 MAP 入场标记解读与触发检查，再验证实际客户端战斗和绘制。"""
import subprocess
import unittest
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import ROOT
from test_monster_control import OriginalMaster


class MonsterEntrance(unittest.TestCase):
    """沿用同版本的测试对象，原始记录、实例与候选使用不同地址。"""

    def test_placement(self):
        """执行 495313 到工厂调用点，检查是否清零 Z、写 +5E 及传入第四个参数。"""
        u = OriginalMaster()
        for index, height, special, expected_z, expected_arg in [
            (61101, 10000, 0, 0, 0), (56104, 10001, 0, 0, 0),
            (61101, 9999, 0, 9999, 1), (61101, 10000, 1, 0, 1),
            (55999, 10000, 0, 10000, 1), (56000, 10000, 0, 0, 0),
            (60000, 10000, 0, 0, 0), (60001, 10000, 0, 10000, 1),
            (60999, 10000, 0, 10000, 1), (61000, 10000, 0, 0, 0),
            (65500, 10000, 0, 0, 0), (65501, 10000, 0, 10000, 1),
        ]:
            u.write(u.arr + 12, index, 48)
            u.write(u.obj + 0x14, height)
            u.write(u.obj + 0x5e, 0)
            u.write(u.stack + 11, special, 0)
            for reg, value in [(UC_X86_REG_EBP, u.stack), (UC_X86_REG_ESP, u.stack - 128),
                               (UC_X86_REG_ECX, u.obj), (UC_X86_REG_EDI, u.arr)]:
                u.cpu.reg_write(reg, value)
            u.cpu.emu_start(0x495313, 0x495395, count=80)
            self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), 0x495395)
            self.assertEqual(u.read(u.obj + 0x14), expected_z)
            self.assertEqual(u.read(u.obj + 0x5e), 1 - expected_arg)
            self.assertEqual(u.read(u.cpu.reg_read(UC_X86_REG_ESP) + 12), expected_arg)

    def test_trigger(self):
        """保留 7AD672 对 4FC970 的实参、遍历、队伍排除和两轴比较，替换虚表取值和敌我返回。"""
        u = OriginalMaster()
        target = u.obj + 0x4000
        u.write(u.arr, target)
        u.write(u.world + 0x90, u.arr, u.arr + 4)
        u.write(u.obj + 0x2d44, 300, 150)
        # 测试对象的 +4/+8 是 XY，+10 是伪装，+14 是队伍。
        for slot, code in [(0x98, '8b4104 c3'), (0x9c, '8b4108 c3'),
                           (0x1d0, '8b4114 c3'), (0x51c, '8b4110 c3')]:
            address = u.table + 0x2000 + slot
            u.write(u.table + slot, address)
            u.cpu.mem_write(address, bytes.fromhex(code))
        u.cpu.mem_write(0x4fb700, bytes.fromhex('b001 c20400'))
        for dx, dy, camouflage, team, expected in [
            (300, 150, 0, 0, True), (-300, -150, 0, 0, True),
            (301, 0, 0, 0, False), (0, -151, 0, 0, False), (0, 0, 1, 0, False),
            (0, 0, 0, 200, False), (0, 0, 0, 204, False), (0, 0, 0, 205, True),
        ]:
            u.write(target, u.table, 500 + dx, 100 + dy, 0x111, camouflage, team)
            u.write(u.obj + 0x301c, 0)
            u.cpu.reg_write(UC_X86_REG_ESI, u.obj)
            u.cpu.reg_write(UC_X86_REG_EDI, 1)
            u.cpu.reg_write(UC_X86_REG_ESP, u.stack)
            u.cpu.emu_start(0x7ad672, 0x7ad698 if expected else 0x7ad6bf, count=300)
            self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), 0x7ad698 if expected else 0x7ad6bf)
            self.assertEqual(u.read(u.obj + 0x301c), int(expected))

    def test_end(self):
        """执行 7AD6BF 到 7AD882，替换动画接口，核对临时对象退出与主体结束分别发生的时刻。"""
        u = OriginalMaster()
        clock, action, temporary = u.arr, u.arr + 0x200, u.arr + 0x400
        # 返回测试时钟和待机 ACT，回收对象的 +64 只记录传入参数。
        for slot, code in [(0x100, 'b8' + clock.to_bytes(4, 'little').hex() + 'c3'),
                           (0x3b4, 'b8' + action.to_bytes(4, 'little').hex() + 'c3'),
                           (0x64, '8b442404 894104 c20400'), (0xfc, 'c20400'), (0x22c, 'c20400')]:
            address = u.table + 0x2000 + slot
            u.write(u.table + slot, address)
            u.cpu.mem_write(address, bytes.fromhex(code))
        u.cpu.mem_write(0xae3200, bytes.fromhex('8b01 c3'))
        u.cpu.mem_write(0xad9bc0, bytes.fromhex('c3'))
        u.cpu.mem_write(0x404540, bytes.fromhex('8b442404 8b00 8901 c20400'))
        u.write(action, clock)
        for frame, finished in [(0, False), (1, False), (0, True), (10, True)]:
            u.write(temporary, u.table, 1)
            u.write(u.obj + 0x30d4, 1, temporary)
            u.write(u.obj + 0x3018, 0, 1)
            u.write(u.obj + 0x1e20, 18)
            u.write(u.obj + 0x2d40, action)
            u.write(clock + 0xf8, frame)
            u.write(clock + 0x168, 0x20 if finished else 0)
            for reg, value in [(UC_X86_REG_ESI, u.obj), (UC_X86_REG_EDI, 1),
                               (UC_X86_REG_EBP, u.stack), (UC_X86_REG_ESP, u.stack - 128)]:
                u.cpu.reg_write(reg, value)
            u.cpu.emu_start(0x7ad6bf, 0x7ad882, count=180)
            self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), 0x7ad882)
            self.assertEqual(u.read(temporary + 4), int(not (frame or finished)))
            self.assertEqual(u.read(u.obj + 0x3018), int(finished))
            self.assertEqual(u.read(u.obj + 0x301c), 0xffffffff if finished else 1)
            self.assertEqual(u.read(u.obj + 0x1e20), 0 if finished else 18)

    def test_runtime(self):
        """用实际 PVF、战斗模板、双端传输与离屏画布检查入场。"""
        cmd = ['cargo']
        for package in ('dnf-game', 'dnf-pvf', 'dnf-client'):
            cmd.extend(['--config', f'profile.dev.package.{package}.opt-level=0'])
        subprocess.run(cmd + ['test', '--offline', '--locked', '-p', 'dnf-game', '-p',
                              'dnf-client', '--lib', '--no-fail-fast', '--',
                              'monster_entrance', 'gbl_entrance_pixels'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
