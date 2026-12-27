"""检查冰心少年领主房、心脏、玩具与原版入口。"""
from pathlib import Path
import subprocess
import unittest


class ColdBoy(unittest.TestCase):
    """按完整房间时钟回放，不依赖窗口和外部服务。"""

    def test_room(self):
        """使用正式的 PVF、碰撞表、角色控制器与本地双席报文。"""
        root = Path(__file__).resolve().parents[1]
        subprocess.run(['cargo', 'test', '-p', 'dnf-game', '--lib', 'cold_boy::', '--',
                        '--test-threads=1', '--nocapture'], cwd=root, check=True)

    def test_client(self):
        """离屏检查任务标题、说明和系统提示的渲染与界面焦点。"""
        root = Path(__file__).resolve().parents[1]
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-client',
                        '--lib', 'cold_boy_', '--', '--test-threads=1', '--nocapture'],
                       cwd=root, check=True)

    def test_original_dispatch(self):
        """在原程序的被动对象工厂执行分派，区分投弹、橡皮、散件和暴风雪。"""
        from reference_passive_action import PassiveActionMachine

        for index, entry in (
            (817, 0x610FE4), (30419, 0x617EB2), (30420, 0x617EEC),
            (30423, 0x61241E), (30510, 0x616DE3)
        ):
            self.assertEqual(PassiveActionMachine().factory(index), entry)

    def test_original_heart(self):
        """执行 86A275 的 x87 阶段计算和 4A2510 透明度往返，覆盖跨段与零生命。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP,
                                       UC_X86_REG_ESI, UC_X86_REG_ESP)

        m = PassiveActionMachine()
        for hp, stage in ((100, 0), (81, 0), (80, 1), (60, 2), (40, 3), (20, 4), (0, 4)):
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x500)
            m.cpu.reg_write(UC_X86_REG_EAX, hp)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.write(m.stack - 8, 100)
            m.run(0x86A275, 0x86A2A4)
            self.assertEqual(m.read(m.obj + 0x300C), stage)
        for low, high, half in ((10, 30, 1000), (30, 60, 500), (50, 80, 300), (60, 100, 100)):
            alpha = [m.call(0x4A2510, 0, low, high, tick, half)
                     for tick in range(0, 2 * half + 1, half // 2)]
            self.assertEqual(alpha, [low, (low + high)//2, high, (low + high)//2, low])

    def test_native_wave_guard(self):
        """在原 869E6E 的时钟和人数分支上隔离对象枚举，执行实际比较与无符号跳转。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP,
                                       UC_X86_REG_ESI, UC_X86_REG_ESP)
        for elapsed, actors, admitted in ((3000, 1, False), (3001, 2, True), (3001, 3, False)):
            m = PassiveActionMachine()
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x500)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.write(m.obj + 0x3094, 3000, 0)
            m.write(m.obj + 0x30E0, 6, 1, 3)
            m.stub(0xBC3B90, 0, result=elapsed)
            m.stub(0x4A8E70, 0, result=1)
            m.stub(0x868B90, 1)
            m.skip(0x869EE0, m.stop)
            m.skip(0x869F3E, m.stop)
            m.skip(0x869F64, m.stop)
            if elapsed == 3000:
                m.run(0x869E6E, 0x869F64)
            else:
                m.run(0x869E6E, 0x869EC5)
                m.write(m.stack - 0x20, m.last, m.last + 4 * actors)
                m.run(0x869EC5, 0x869EE0 if admitted else 0x869F3E)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), actors)

    def test_native_wind(self):
        """原 635890 交给 5BBDB0 的速度和方向符号，以及四个物件的真实构造目标。"""
        import struct
        from reference_passive_action import PassiveActionMachine
        m = PassiveActionMachine()
        for speed, direction, expected in (
            ((0, 3), (4, 2), (0, -3)), ((0, 3), (4, 3), (0, 3)),
            ((5, 0), (1, 4), (5, 0)), ((5, 0), (0, 4), (-5, 0)),
        ):
            m.cpu.mem_write(m.action, struct.pack('<ff', *speed))
            m.write(m.slots, *direction)
            m.call(0x5BBDB0, m.obj, m.action, m.slots)
            self.assertEqual(struct.unpack('<ff', m.cpu.mem_read(m.obj + 0x74, 8)), expected)
        for index, entry in ((30421, 0x617EEC), (30422, 0x617EEC),
                             (48028, 0x6190D5), (48053, 0x6191C1)):
            self.assertEqual(PassiveActionMachine().factory(index), entry)

    def test_native_mission(self):
        """执行原界面分组、焦点、任务参数和 A03BE0 淡出插值取整。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import UC_X86_REG_EAX

        m = PassiveActionMachine()
        self.assertEqual(m.popup_group(109), 2)
        self.assertTrue(m.focus_on_open(109))
        for i in (0, 1):
            self.assertEqual(m.call(0xA03B40, m.obj, 0, i), 1)
            self.assertEqual(m.read(m.obj + 0x10C), i)
            self.assertEqual(m.read(m.obj + 0xD8), 0)
        for elapsed, alpha in ((0, 255), (500, 127), (1000, 0)):
            m.call(0xBC7400, 0, 0x437F0000, 0, elapsed, 1000)
            m.run(0xA03BE0, 0xA03BE5)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), alpha)

    def test_hidden_b_attack(self):
        """核对隐藏玩具 B 的 ATK 安装入口和原 86B2BD 在零等级跨度下的插值端点。"""
        from reference_passive_action import PassiveActionMachine

        m = PassiveActionMachine()
        self.assertEqual(m.call(0x43E3B0, m.obj), m.obj + 0x234)
        for slot, fn in ((0x194, 0x86AC20), (0x1A4, 0x4BEBD0),
                         (0x2CC, 0x4FA8F0), (0x488, 0x6FA3B0)):
            self.assertEqual(m.read(0xE48174 + slot), fn)
        for lv, out in ((43, 11), (55, 15), (56, 15)):
            m.call(0xBC7400, 0, 0x41300000, 0x41700000, (lv - 55) & 0xFFFFFFFF, 0)
            self.assertEqual(m.call(0xC5C294, 0), out)

    def test_native_body_hit(self):
        """隔离 MOB 读取与朝向查询，执行 86E542 起的 23 字节写入及 6B6760 的实际反弹向量。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                                       UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)

        m = PassiveActionMachine()
        m.write(0xFC5CAC, 23, m.action, 0)
        m.cpu.mem_write(m.action, bytes([0xEE]) * 24)
        m.cpu.reg_write(UC_X86_REG_EBX, 0)
        for start, end, value in ((0x86E542, 0x86E577, 100), (0x86E583, 0x86E5B9, 100),
                                  (0x86E5C5, 0x86E707, 400)):
            m.cpu.reg_write(UC_X86_REG_EAX, value)
            m.run(start, end)
        self.assertEqual(m.read(0xFC5CB4), 23)
        self.assertEqual(bytes(m.cpu.mem_read(m.action, 24)),
                         bytes.fromhex('64000000 6400 9001 FFFF') + bytes(13) + b'\xee')
        for direction in (0, 1):
            m = PassiveActionMachine()
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x500)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.cpu.reg_write(UC_X86_REG_EDI, m.obj + 0x880)
            m.cpu.reg_write(UC_X86_REG_EBX, 0)
            m.write(m.obj, m.slots)
            m.write(m.obj + 0x880, 100, 400)
            m.write(m.slots + 0xCC, m.stop + 0x200)
            m.stub(m.stop + 0x200, 0, result=direction)
            m.write(m.stack - 0x2C, m.action, m.action, m.action + 20)
            m.run(0x6B6760, 0x6B67C3)
            self.assertEqual([m.read(m.action + 4 * i) for i in range(5)],
                             [1 - direction, 0, 1, 400, 100])
