"""在两份 PVF 和固定原版指令中核对哈穆林的领主房与死亡通知。"""
from pathlib import Path
import re
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive
from version_manifest import load_sources


class Hameln(unittest.TestCase):
    """独立于正式端的建房逻辑，核对 MAP 摆放、127、最后一击和 38。"""

    def test_room_types(self):
        """普通的领主候选与假房按相同通路配对，两个假房阶段均使用原摆放 1078。"""
        original = Archive.open(load_sources()['client'] / 'Script.pvf')
        wide = Archive.open(Path(__file__).resolve().parents[1] / 'dnf-client' / 'Script.pvf')
        dgn = 'dungeon/act6/villageoftemptation.dgn'
        self.assertEqual(original.read(dgn), wide.read(dgn))
        script = original.read(dgn).decode('cp949')
        self.assertEqual(re.findall(r'\[dummy appear count\]\s+(\d+)', script), ['2'])
        cells = script.split('[boss map]')[1].split('[/boss map]')[0].split()
        self.assertEqual(list(map(int, cells)), [0, 0, 0, 1, 1, 0])
        for shape, dummy, boss in [('J', 6420, 6422), ('C', 6418, 6416), ('F', 6424, 6423)]:
            for kind, number, prefix, mob in [('dummy', dummy, 'd', 1078), ('boss', boss, 'b', 1077)]:
                name = f'map/villigeoftemptation/{prefix}{number}.map'
                for archive in (original, wide):
                    text = archive.read(name).decode('cp949')
                    self.assertRegex(text, rf'\[type\]\s+`\[{kind}\]`')
                    self.assertRegex(text, rf'\[greed\]\s+`{shape} {shape}`')
                    rows = text.split('[monster]')[1].split('[/monster]')[0]
                    self.assertEqual(re.findall(r'(\d+)\s+(?:-?\d+\s+){7}`\[fixed\]`\s+`\[boss\]`', rows), [str(mob)])

    def test_boss_check(self):
        """原虚表 +570 只有真领主进入 4BB210，假领主同样递减计数并判断最后一击。"""
        for table in (0xE5822C, 0xE5744C, 0xE57B3C):
            m = PassiveActionMachine()
            self.assertEqual(m.read(table + 0x570), 0x5016F0)
            m.write(m.obj, table)
            m.write(m.obj + 0x2268, 3)
            m.stub(m.read(table + 0x400), 0, result=1)
            m.stub(0x4BB210, 0)
            # 在隔离映像里用单个整数保存计数器，保留调用者传入的递减数。
            m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
            m.cpu.mem_write(0x4AE350, bytes.fromhex('8b442404 8b00 2901 c20400'))
            for dummy in (False, True):
                for count in (1, 2):
                    m.log.clear()
                    m.write(0x10921F4, count)
                    m.write(m.obj + 0x2D3C, 0)
                    m.write(m.stack - 0x18, m.custom)
                    m.write(m.custom + 0x10, 2 if dummy else 1)
                    for reg, value in ((UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x400),
                                       (UC_X86_REG_ESI, m.obj), (UC_X86_REG_EBX, m.obj)):
                        m.cpu.reg_write(reg, value)
                    m.run(0x49568D, 0x4957C7)
                    self.assertEqual(m.read(m.obj + 0x2D3C), int(dummy))
                    m.run(0x4C3E78, 0x4C3F1A if count == 1 else 0x4C3F8C)
                    self.assertEqual(m.read(0x10921F4), count - 1)
                    self.assertEqual(sum(pc == 0x4BB210 for pc, _, _ in m.log), int(not dummy))

    def test_next_position(self):
        """执行通知 38 的尾段，只有标志 1 再读两字节。零坐标也是合法目标。"""
        m = PassiveActionMachine()
        m.cpu.mem_write(0x404540, bytes.fromhex('8b442404 8b00 8901 c20400'))
        m.cpu.mem_write(0xBC8210, b'\xc3')

        def read_byte(cpu, pc, size, data):
            """只替换网络读缓冲，按原调用者提供的地址写入一个字节。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(m.read(sp + 8), 1)
            cpu.mem_write(m.read(sp + 4), bytes([tail.pop(0)]))

        m.cpu.hook_add(UC_HOOK_CODE, read_byte, begin=0xBC8210, end=0xBC8210)
        for tail, expected in [([0], (3, 4)), ([2], (3, 4)), ([1, 0, 0], (0, 0)),
                               ([1, 1, 0], (1, 0)), ([1, 0, 1], (0, 1))]:
            m.write(0x108E4F0, 3, 0, 4)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x400)
            m.run(0x42D2C2, 0x42D332)
            self.assertEqual(tail, [])
            self.assertEqual((m.read(0x108E4F0), m.read(0x108E4F8)), expected)


if __name__ == '__main__':
    unittest.main()
