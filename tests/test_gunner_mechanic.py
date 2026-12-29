"""男机械师的本地同版学习入口、原版蓄力和工厂边界。"""
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from gunner_mechanic_evidence import OUTPUT, evidence, charge, muzzle


class Mechanic(unittest.TestCase):
    """从原客户端重新读取并执行，不以项目编写的表格作为脚本来源。"""

    def test_original(self):
        """真实原档与项目运行档逐条对照，转职、觉醒和偷学独立选列。"""
        actual=evidence()
        self.assertEqual(actual,json.loads(OUTPUT.read_text()))
        r={s['id']:s for s in actual['skills']}
        self.assertEqual(len(r),64)
        self.assertEqual({i for i,s in r.items() if not s['normal'][3]},{67,68})
        self.assertEqual([r[i]['advanced'][6] for i in (67,68)],[20,10])
        self.assertEqual([r[i]['second'] for i in (67,68)],[[1],[1]])
        self.assertEqual({i for i,s in r.items() if s['steal'] and 3 not in s['fitness']},{2,11,40})
        self.assertEqual(r[42]['normal'],[0,5,5,10,5])
        self.assertEqual(r[42]['requires'],[27,5])
        self.assertEqual(r[183]['name'],'机械')
        self.assertEqual(actual['robots'],[60002,60003,60004,*range(60013,60019),60025,60041])
        self.assertEqual(len(actual['lifetimes']),12)

    def test_delay(self):
        """修改 S0、L4、L5，验证 x86 的端点、截断与上限。"""
        self.assertEqual([charge(387,11,4311,t) for t in [0,100,387,500]],[11,1122,4311,4311])

    def test_muzzle(self):
        """左右炮口以脚底坐标为原点。俯仰下限、上限和世界坐标取整须与原指令相同。"""
        rows=muzzle()
        self.assertEqual([r[3] for r in rows], [0,0,45,58,80]*2)
        self.assertEqual([r[4] for r in rows], [355,355,383,395,417,465,465,436,424,402])
        self.assertEqual([r[5] for r in rows], [288]*10)
        self.assertEqual([r[6] for r in rows], [66,66,99,104,106]*2)

    def test_runner_destination(self):
        """用同一地图拒绝桩执行 7CBED0，检查定向标志和 501050 的实际目标、起点与模式。"""
        import struct
        from gunner_mechanic_awakening import OriginalGameWindows
        m = OriginalGameWindows()
        table, robot = m.manager, m.manager+4096
        m.write(robot,table)
        self.assertEqual(m.read(0xE2C97C+0x648),0x501050)
        self.assertEqual(m.read(0xE2C97C+0xB8),0x7CBED0)
        m.cpu.mem_write(0x5063C0,bytes.fromhex('31c0c20c00'))
        for value in [0,1,0]:
            m.write(robot+0x3064,value)
            self.assertEqual(m.call(0x7CBED0,robot,680,400,0)&255,value)
        for slot,value in [(0x98,411),(0x9C,267)]:
            m.write(table+slot,m.stop+4*slot)
            m.cpu.mem_write(m.stop+4*slot,bytes([184])+struct.pack('<I',value)+bytes([195]))
        m.write(table+0x618,m.stop+0x300)
        m.cpu.mem_write(m.stop+0x300,bytes.fromhex('8b442404894108c20400'))
        for x,y in [(622,257),(229,291)]:
            m.call(0x501050,robot,x,y)
            self.assertEqual([m.read(robot+i) for i in (0x265c,0x2658,0x2664,0x2660,8)],
                             [x,y,411,267,25])

    def test_robotics_replacement(self):
        """重放 46 的来源竞争、撤销截断及重新施加。模拟角色仅提供当前 HP、上限和赋值接口。"""
        import struct
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_ESI, UC_X86_REG_EIP

        m = OriginalGameWindows()
        table, robot, effect, existing = [m.manager + n for n in (0, 0x1000, 0x2000, 0x3000)]
        self.assertEqual([m.read(0xDD671C + n) for n in (4, 8, 0x14, 0x18, 0x1C)],
                         [0x5D44A0, 0x5D42F0, 0x5D41B0, 0x5D4430, 0x5D41D0])
        # 5781B0 对另一来源调用 +18。只替换两次能力字段读取，保留比较、浮点精度和真假分支。
        m.cpu.mem_write(0x438B60, bytes.fromhex('d901c3'))
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        m.write(existing + 0x74, existing + 0x100, existing + 0x118)
        m.cpu.mem_write(existing + 0x110, struct.pack('<f', 15.0))
        for strength, keep in [(5, True), (15, True), (25, False)]:
            m.write(effect + 0x0C, strength)
            self.assertEqual(m.call(0x5D4430, effect, existing, robot) & 255, keep)

        for slot, code in [(0x240, '8b4104c3'), (0x244, '8b4108c3'),
                           (0x410, '8b442404894104c20c00')]:
            address = m.stop + 4 * slot
            m.write(table + slot, address)
            m.cpu.mem_write(address, bytes.fromhex(code))

        def advance(first, last):
            """保留 5D43FB、5D45B7 两段原始 HP 计算，直接从虚表读取本次上限。"""
            for reg, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 256),
                               (UC_X86_REG_ESI, robot)]:
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(first, last, count=100)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), last)
            return m.read(robot + 4)

        for hp, clamped, updated in [(1, 1, 51), (500, 500, 550), (1400, 1000, 1050)]:
            m.write(robot, table, hp, 1000)
            self.assertEqual(advance(0x5D43F7, 0x5D4428), clamped)
            m.write(m.stack - 0x18, 1000)
            m.write(m.stack - 0x10, effect)
            m.write(robot + 8, 1050)
            self.assertEqual(advance(0x5D45B3, 0x5D4618), updated)

    def test_remote_stationary_position(self):
        """944F66…944FC6 先读包内方向、再读三轴有符号字并写入对象，角色位置查询不参与。"""
        import struct
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_ESI,
                                       UC_X86_REG_EDI, UC_X86_REG_EBX, UC_X86_REG_EIP)

        m = OriginalGameWindows()
        table, packet, obj = [m.manager + n for n in (0, 0x1000, 0x2000)]
        # +50、+54 从底层读游标，+C8 和 +8C 捕获方向及坐标。
        for slot, code in [(0x50, '8b51048a028b5424048802ff4104c20400'),
                           (0x54, '8b5104668b028b54240466890283410402c20400'),
                           (0xC8, '8b442404894104c20400'),
                           (0x8C, '8b4424048941088b44240889410c8b44240c894110c20c00')]:
            address = m.stop + 8 * slot
            m.write(table + slot, address)
            m.cpu.mem_write(address, bytes.fromhex(code))
        for side, x, y, z in [(0, -31, 311, 0), (1, 474, 270, 124)]:
            m.write(packet, table, packet + 16)
            m.write(obj, table)
            m.cpu.mem_write(packet + 16, struct.pack('<Bhhh', side, x, y, z))
            for reg, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 256),
                               (UC_X86_REG_ESI, packet), (UC_X86_REG_EDI, obj), (UC_X86_REG_EBX, 0)]:
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x944F66, 0x944FC6, count=200)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x944FC6)
            self.assertEqual(struct.unpack('<4i', m.cpu.mem_read(obj + 4, 16)), (side, x, y, z))

    def test_gseries_elapsed(self):
        """G2 解体时取累计时间，G1 只截负值。接收指令在越过寿命时依然写入完整时间。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_ESI,
                                       UC_X86_REG_EDI, UC_X86_REG_EBX, UC_X86_REG_EIP)
        m = OriginalGameWindows()
        robot, stream = m.manager, m.manager + 0x2000
        # 外部总寿命读取和通用计时器返回给定值，保留 66F3B0 对原累计量的加法。
        for getter in (0x402180, 0xBC3B90):
            m.cpu.mem_write(getter, bytes.fromhex('8b01c3'))

        def run(first, last, registers):
            """按当前读写窗口的栈帧及寄存器进入，必须走到下一段原指令。"""
            for reg, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 128),
                               (UC_X86_REG_ESI, robot), *registers]:
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(first, last, count=100)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), last)

        for total, old, extra, extension, expected in [(15000, 14999, 250, 0, 15249),
                                                       (30000, 1850, 20, 2000, 0),
                                                       (22000, 17000, 10, 314, 16696)]:
            m.write(robot + 0x87C, total)
            m.write(robot + 0x884, old)
            m.write(robot + 0x80, extra)
            run(0x670095, 0x6700AF, [(UC_X86_REG_EBX, m.manager + 0x3000)])
            args = m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual([m.read(args + n) for n in (0, 4, 8)], [5, total, old + extra])
            m.write(0xFC5CB0, stream, 6)
            run(0x700062, 0x700080, [(UC_X86_REG_EBX, m.read(args+8)), (UC_X86_REG_EDI, extension)])
            self.assertEqual(m.read(stream + 6), expected)
            m.write(0xFC5CB8, stream, 6)
            run(0x66E866, 0x66E886, [(UC_X86_REG_EBX, 10)])
            self.assertEqual(m.read(robot + 0x898), expected)
            self.assertEqual(m.read(0xFC5CBC), 10)

        # 672C9C 读取 G3 管理者，保留 670C90 对两个时间源的求和和 672CC2 的有符号大于比较。
        from unicorn.x86_const import UC_X86_REG_EAX
        master = m.manager + 0x3000
        m.write(robot + 0x884, master)
        m.write(master + 0x87C, 15000)
        for old, extra, allow in [(14699, 1, 1), (14700, 1, 0),
                                  (0x7FFFFFFF, 0, 0), (0x7FFFFFFF, 1, 1)]:
            m.write(master + 0x88C, old)
            m.write(master + 0x80, extra)
            run(0x672C9C, 0x672CCA, [])
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX) & 255, allow)


if __name__ == '__main__':
    unittest.main()
