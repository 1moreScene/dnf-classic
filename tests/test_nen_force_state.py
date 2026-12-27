"""执行 Citris-60 CNNenFlower 的 +2A0 和 +2A4，核对强制状态与 05 写包顺序。"""
import itertools
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP

from test_nen_flower_frames import FlowerMachine


class ForceStateMachine(FlowerMachine):
    """沿用固定哈希的 PE 和花朵实例，保留原状态队列、参数拷贝和整数编码。"""

    def __init__(self):
        """恢复花的两个原虚函数，只在分配器、对象查询、写包和发送接口设置边界。"""
        super().__init__(500)
        self.write(self.tab + 0x2A0, self.read(0xDF6634 + 0x2A0), self.read(0xDF6634 + 0x2A4))
        self.src = self.map + 0x300
        channel, writer = self.map + 0x2000, self.map + 0x2100
        self.write(0x108C6E8, writer)
        self.write(0x114F928, channel)
        self.write(channel, channel + 4)
        self.write(writer, writer + 4)
        self.boundaries = {}
        # 4FC5DB / 4FC64C 查对象类型，4FD096 / 4FD0AE 取该实例的双标识。
        for i, (slot, name, argc, result) in enumerate([
            (self.tab + 0x2C, "type", 1, 1),
            (self.tab + 0x40, "network", 0, 0x211),
            (self.tab + 0x44, "uid", 0, 0x12),
            (writer + 4 + 0x08, "header", 2, 1),
            (writer + 4 + 0x24, "word", 1, 1),
            (writer + 4 + 0x20, "byte", 1, 1),
            (channel + 4 + 0x44, "send", 4, 1),
        ]):
            entry = self.stop + 0x800 + 0x10 * i
            self.write(slot, entry)
            self.cpu.mem_write(entry, struct.pack("<BIBH", 0xB8, result, 0xC2, argc * 4))
            if name in {"header", "word", "byte", "send"}:
                self.boundaries[entry] = (name, argc)
        self.cpu.mem_write(0xC5BA03, b"\xc3")
        self.cpu.hook_add(UC_HOOK_CODE, self.record)

    def record(self, cpu, at, size, user):
        """记录原代码提交给每个虚方法的完整实参，不替换 4FCFF0 编码过程。"""
        if at == 0xC5BA03:
            cpu.reg_write(UC_X86_REG_EAX, self.buffer)
            self.buffer += 0x80
            return
        if at in self.boundaries:
            name, argc = self.boundaries[at]
            sp = cpu.reg_read(UC_X86_REG_ESP)
            self.events.append((name, tuple(self.read(sp + 4 + 4 * i) for i in range(argc))))

    def prepare(self, master, arg):
        """4A8E70 返回当前控制位。清除已翻译的旧指令，避免第一组结果污染后续组。"""
        self.cpu.mem_write(0x4A8E70, bytes([0xB0, master, 0xC3]))
        self.cpu.ctl_remove_cache(0x4A8E70, 0x4A8E75)
        self.write(self.flower + 0x480, 0x101, -1, 0, 0, 0, 0, 0)
        self.write(self.src, 0, self.src + 32, self.src + 36, self.src + 36)
        self.write(self.src + 32, arg)
        self.buffer = self.map + 0x2800
        self.events.clear()

    def dispatch(self, slot, *args):
        """通过当前花的虚表调用原 4FC5B0 或 4FD040，返回实际退出地址。"""
        self.call(self.read(self.read(self.flower) + slot), self.flower, *args)
        return self.cpu.reg_read(UC_X86_REG_EIP)


class NenForceState(unittest.TestCase):
    """用 6DEB00 的两种状态和三档批次交叉检查控制权、强制位及发送次数。"""

    def test_force_state(self):
        """只有非控制者且未置强制位时拒绝。其余各组连续提交两次也只发一包。"""
        m = ForceStateMachine()
        self.assertEqual(m.read(m.tab + 0x2A0), 0x4FC5B0)
        self.assertEqual(m.read(m.tab + 0x2A4), 0x4FD040)
        for master, force, (state, arg) in itertools.product(
            (0, 1), (0, 1), ((5, 0), (19, 0), (19, 1), (19, 2))
        ):
            with self.subTest(master=master, force=force, state=state, arg=arg):
                m.prepare(master, arg)
                # 6DECE6、6DED45、6DEE3B 的优先级是 4，第四参是强制位。
                self.assertEqual(m.dispatch(0x2A0, state, m.src, 4, force, 0), m.stop)
                accepted = master or force
                self.assertEqual(m.read(m.flower + 0x484), state if accepted else 0xFFFFFFFF)
                self.assertEqual(m.read(m.flower + 0x498), 4 if accepted else 0)
                self.assertEqual(m.read(m.flower + 0x481) & 0xFF, 0 if accepted else 1)
                self.assertEqual(m.events, [])
                if accepted:
                    begin = m.read(m.flower + 0x48C)
                    self.assertEqual(m.read(m.flower + 0x490) - begin, 4)
                    self.assertEqual(m.read(begin), arg)
                expected = [
                    ("header", (5, 2)),
                    ("word", (0x211,)),
                    ("word", (0x12,)),
                    ("byte", (state,)),
                    ("word", (1,)),
                    ("byte", (arg,)),
                    ("send", (1, 0xFFFFFFFF, m.flower, 3)),
                ] if accepted else []
                for _ in range(2):
                    self.assertEqual(m.dispatch(0x2A4), m.stop)
                    self.assertEqual(m.events, expected)
                    self.assertEqual(m.read(m.flower + 0x481) & 0xFF, 1)


if __name__ == "__main__":
    unittest.main()
