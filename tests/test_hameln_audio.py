"""用 Citris-60 的原始标签、初见入口和换图清理指令核对皮特语音。"""
import unittest
import xml.etree.ElementTree as ET

from unicorn.x86_const import UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_passive_action import PassiveActionMachine
from version_manifest import load_sources


class HamelnAudio(unittest.TestCase):
    """只在私有映像运行音频请求和清理逻辑，不访问播放设备。"""

    def test_boss_appear_repeat(self):
        """将 877561 指向的初见声放入 +2698。记录无坐标播放及首轮播放完成后的延迟请求。"""
        m = PassiveActionMachine()
        self.assertEqual(m.read(0x877562), 0xe7e4b8)
        pointer = m.read(0x877562)
        name = m.cpu.mem_read(pointer, 22).decode('utf-16le').rstrip('\0')
        self.assertEqual(name, 'PETER_MEET')
        attrs = ET.parse(load_sources()['client'] / 'audio.xml').find(f"EFFECT[@ID='{name}']").attrib
        delay, spread = (int(attrs[key]) * 1000 for key in ('LOOP_DELAY', 'LOOP_DELAY_RANGE'))
        self.assertEqual((delay, spread), (25000, 6000))
        self.assertNotIn('LOOP_TIMES', attrs)
        m.write(m.obj + 0x2430, m.last)
        m.write(m.obj + 0x2268, 3)
        m.write(m.obj + 0x269c, pointer)
        m.write(m.obj + 0x26b0, 32)
        m.stub(0xc5bbed, 0, result=1)
        m.stub(0xbea100, 8, 8)
        m.cpu.reg_write(UC_X86_REG_EBX, 0)
        m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
        m.run(0x50b54c, 0x50b5c5)
        self.assertEqual(m.log[-1][2], [pointer, 0, 0, 0, 0, 0xffff, 0xffffffff, 0])
        # 抽样值为零时，原 EFFECT 虚表首项按区间左端重新入队，保留原对象号与组号。
        tag, slot = m.obj + 0x8000, m.obj + 0x8200
        m.write(tag + 0x10, delay, spread, 0, 0)
        m.stub(0xc5d24c, 0, result=0)
        m.stub(0xbea1d0, 8, 8)
        self.assertEqual(m.read(0xef19e0), 0xbeb600)
        m.call(m.read(0xef19e0), tag, slot, 0xffff, -1)
        self.assertEqual(m.log[-1][2], [tag, 0, 0, delay - spread, tag, 0xffff, 0xffffffff, 0])

    def test_map_removal(self):
        """54A07C 进入 BE93E0 后同时清除 FFFF/-1 的活动槽和延迟链表，保留音乐槽。"""
        m = PassiveActionMachine()
        audio, head, node = m.obj + 0x8000, m.obj + 0xb000, m.obj + 0xb100
        m.write(0x12c4934, audio)
        m.write(audio + 0x1a9c, 1)
        m.write(audio, 1)
        m.write(audio + 0x20, 1)
        m.write(audio + 0x3c, 0xffff, -1)
        m.write(audio + 0x1820, 1)
        m.write(audio + 0x1a94, head, 1)
        m.write(head, node, node)
        m.write(node, head, head)
        m.write(node + 0x1c, 0xffff, -1)
        m.stub(0xca2eca, 1, 1)
        m.stub(0xbeaf70, 0)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.run(0x54a070, 0x54a081)
        self.assertEqual(m.read(audio + 0x20), 0)
        self.assertEqual(m.read(audio + 0x1820), 1)
        self.assertEqual((m.read(head), m.read(head + 4), m.read(audio + 0x1a98)), (head, head, 0))


if __name__ == '__main__':
    unittest.main()
