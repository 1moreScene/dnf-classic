"""隔离执行固定版本的聊天提交判定、正文保存、气泡计时和失效分支。"""
import struct
import unittest
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_FPCW,
    UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_EDI, UC_X86_REG_EBX,
    UC_X86_REG_ESI, UC_X86_REG_EIP,
)
from reference_regeneration_exe import OriginalRegenerationClock


class OriginalChat(OriginalRegenerationClock):
    """沿用固定 EXE 映像和计时器，仅在原判定的三个出口停下，不发送网络包。"""

    def __init__(self):
        """给普通消息和气泡建立互不重叠的对象，使用原保护整数。"""
        super().__init__()
        self.base = self.actor + 0x2000
        self.bubble = self.actor + 0x4000
        self.bp = 0x200e000
        for address in (0xa62faa, 0xa6381b, 0xa63006):
            self.cpu.mem_write(address, b'\xf4')
        for timer in (self.base+0x6e8, self.base+0x718, self.bubble+4):
            for offset in (8, 0x10, 0x18, 0x20, 0x28):
                self.protect(timer+offset, int(offset == 0x10))
            self.call(0xbc3bf0, [0, 0], receiver=timer)

    def setup_frame(self, now):
        """填入时钟样本和原函数栈帧基址。"""
        self.write_i(self.clock_data, now)
        for reg, value in [(UC_X86_REG_EBP, self.bp), (UC_X86_REG_ESP, self.bp-0x500),
                           (UC_X86_REG_EDI, self.base), (UC_X86_REG_EBX, 0)]:
            self.cpu.reg_write(reg, value)

    def submit(self, now, text):
        """运行两个原分支。通过时跳过历史和网络，执行发送成功后的原保存逻辑。"""
        self.setup_frame(now)
        self.cpu.mem_write(self.bp-0x24c, text.encode('utf-16le') + bytes(2))
        self.cpu.emu_start(0xa62f7d, self.stop, count=10000)
        result = {0xa62faa: 'interval', 0xa6381b: 'repeat', 0xa63006: 'send'}[
            self.cpu.reg_read(UC_X86_REG_EIP)-1]
        if result == 'send':
            self.cpu.emu_start(0xa6371b, 0xa6377c, count=10000)
        return result

    def show(self, now):
        """默认时长参数为 -1，执行设置显示标志和重启计时器的原尾部。"""
        self.setup_frame(now)
        self.write_i(self.bp+0x10, -1)
        self.cpu.reg_write(UC_X86_REG_ESI, self.bubble)
        self.cpu.emu_start(0x539d41, 0x539d68, count=10000)

    def visible(self, now):
        """执行 539980 后读取可见位，不代替场景绘制。"""
        self.write_i(self.clock_data, now)
        self.call(0x539980, [], receiver=self.bubble)
        return bool(self.cpu.mem_read(self.bubble+0x3c, 1)[0])


class ChatClock(unittest.TestCase):
    """比较边界前一毫秒、边界及连续提交。"""

    def test_interval(self):
        """过早尝试会推迟下一次可发送时间，内容不同仍共用短间隔。"""
        machine = OriginalChat()
        samples = [(0, '甲'), (99, '乙'), (100, '乙'), (200, '乙'), (300, '甲')]
        self.assertEqual([machine.submit(*s) for s in samples],
                         ['send', 'interval', 'interval', 'send', 'send'])

    def test_repeat(self):
        """重复只与最后成功正文精确比较，拒绝不会延长重复正文的时间。"""
        machine = OriginalChat()
        samples = [(0, 'Ab'), (100, 'Ab'), (900, 'Ab'), (1000, 'Ab'), (1100, 'ab')]
        self.assertEqual([machine.submit(*s) for s in samples],
                         ['send', 'repeat', 'repeat', 'send', 'send'])
        other = OriginalChat()
        self.assertEqual(other.submit(0, '123'), 'send')
        self.assertEqual(other.submit(999, '123'), 'repeat')

    def test_actor_route(self):
        """隔离身份查询与最终渲染，执行原场景分支和 +50 虚调用，核对实际收到正文的对象。"""
        m = OriginalChat()
        manager, user, private = m.actor+0x5000, m.actor+0x5800, m.actor+0x6000
        virtual, active = m.actor+0x6800, m.actor+0x6900
        record = m.actor+0x6a00
        m.write_i(0x108bdd8, manager)
        m.write_i(0x108c708, private)
        m.write_i(private+4, -1)
        for owner in (virtual, active):
            m.write_i(owner, m.actor_table)
        for slot in (0x50, 0x54):
            m.write_i(m.actor_table+slot, m.code+0x7400)
        m.cpu.mem_write(m.code+0x7400, bytes.fromhex('89c8 c3'))
        m.cpu.mem_write(0x56e250, b'\xb8' + struct.pack('<I', user) + bytes.fromhex('c20400'))
        m.cpu.mem_write(0x539a70, bytes.fromhex('890d') + struct.pack('<I', record) + bytes.fromhex('c21000'))
        m.cpu.mem_write(0x5382d0, bytes.fromhex('c20c00'))
        for mode, owner in [(1, virtual), (2, virtual), (3, active), (10, active)]:
            m.protect(manager+0x18, mode)
            for kind in (2, 3):
                for present in (True, False):
                    m.write_i(user+0x284, virtual if present or owner != virtual else 0)
                    m.write_i(user+0x288, active if present or owner != active else 0)
                    m.write_i(record, 0)
                    m.call(0xa62850, [m.bp, kind, 123, 0], receiver=m.base)
                    self.assertEqual(m.read_i(record), owner if present else 0)

    def test_tiles(self):
        """运行原列数计算和拼图循环，最末绘图调用只采集坐标和帧号。"""
        m = OriginalChat()
        m.write_i(0x12c5d20, 1)
        for width, columns, tail in [(6, 1, 0), (23, 2, 0), (24, 3, 1), (120, 11, 2)]:
            m.setup_frame(0)
            m.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
            m.cpu.reg_write(UC_X86_REG_ESI, m.bubble)
            m.cpu.reg_write(UC_X86_REG_EDI, 12)
            m.cpu.reg_write(UC_X86_REG_EBX, width)
            m.write_i(m.bubble+0x44, 1)
            m.cpu.emu_start(0x539b53, 0x539bc2, count=1000)
            self.assertEqual(m.read_i(m.bubble+0x40), columns)
            self.assertEqual(m.read_i(m.bubble+0x50), tail)
        for index in range(10):
            m.write_i(m.bubble+0x64+4*index, 63+index)
        draws = []

        def collect(cpu, address, size, data):
            """采集原 BCBBe0 调用参数。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            draws.append(tuple(m.read_i(stack+i) for i in (4, 8, 12)))

        m.cpu.mem_write(0xbcbbe0, bytes.fromhex('c22400'))
        m.cpu.hook_add(UC_HOOK_CODE, collect, begin=0xbcbbe0, end=0xbcbbe0)
        m.call(0x539430, [0, 0, 255], receiver=m.bubble)
        self.assertEqual(len(draws), 39)
        self.assertEqual(draws[0], (0, 0, 63))
        self.assertEqual(draws[14], (5, 5, 67))
        self.assertEqual(draws[29], (29, 18, 72))
        self.assertEqual(draws[-1], (137, 18, 71))

    def test_balloon(self):
        """同一个气泡在新消息到达后刷新默认时长。"""
        machine = OriginalChat()
        self.assertFalse(machine.visible(0))
        machine.show(10)
        self.assertTrue(machine.visible(3009))
        self.assertFalse(machine.visible(3010))
        machine.show(4000)
        machine.show(6000)
        self.assertTrue(machine.visible(8999))
        self.assertFalse(machine.visible(9000))


if __name__ == '__main__':
    unittest.main()
