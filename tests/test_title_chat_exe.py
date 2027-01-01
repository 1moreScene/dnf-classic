"""隔离执行本地 60 的称号表情匹配、穿戴判定与绘制顺序，外部只提供表和图形设备。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_physics_exe import OriginalPhysics
from equipment_fields_evidence import ROOT, Archive, fields


class OriginalEmoticon(OriginalPhysics):
    """原指令使用独立内存，不启动客户端、收发网络消息或访问设备。"""

    def __init__(self):
        """把原始词组写入原向量布局，只替换外部字符串池的取址过程。"""
        super().__init__()
        archive = Archive.open(ROOT / 'dnf-client' / 'Script.pvf')
        tags, info = fields(archive.read('etc/emoticontypetags.etc'))
        self.groups, self.calls = [], []
        strings = self.vector
        first = cursor = self.table + 0x1000
        current = []
        for token in tags[1]:
            buf = token.encode('utf-16le') + bytes(2)
            self.write_i(cursor, strings)
            self.cpu.mem_write(strings, buf)
            strings += len(buf)
            cursor += 4
            if token == '$END':
                at = self.table + len(self.groups) * 16
                self.write_i(at + 4, first)
                self.write_i(at + 8, cursor)
                self.groups.append(current)
                current = []
                first = cursor
            else:
                current.append(token)
        self.write_i(0x10a2e50, self.table)
        self.write_i(0x10a2e54, self.table + 16 * len(self.groups))
        self.cpu.mem_write(0xb30c10, bytes.fromhex('8b01 c3'))
        rows = self.table + 0x2000
        self.write_i(0x10a2e60, rows)
        self.write_i(0x10a2e64, rows + len(self.groups) * 60)
        for i, tag in enumerate(info[1][2::3]):
            self.write_i(rows + 60 * i + 0x34, len(tag))
            self.write_i(rows + 60 * i + 0x38, 7)
        self.who, self.equ, self.equip_table = 0x2070000, 0x2080000, 0x2090000
        self.write_i(self.who + 0x288, self.owner)
        self.write_i(self.owner, self.owner_table)
        self.write_i(self.owner_table + 0x44c, self.code + 0x3000)
        self.cpu.mem_write(self.code + 0x3000, bytes.fromhex('8b442404 8b0485') +
                           struct.pack('<I', self.who + 0x400) + bytes.fromhex('c20400'))
        self.write_i(self.equ, self.equip_table)
        self.write_i(self.equip_table + 0x18, self.code + 0x3100)
        self.cpu.mem_write(self.code + 0x3100, bytes.fromhex('8bc1 c3'))
        self.write_i(self.equip_table + 0x134, self.code + 0x3120)
        self.cpu.mem_write(self.code + 0x3120, bytes.fromhex('33c0 c3'))
        self.write_i(self.obj, self.owner)
        self.write_i(self.obj + 4, self.vector + 0x8000)
        self.write_i(self.obj + 8, self.vector + 0x9000)
        self.write_i(self.owner_table + 0xf0, self.code + 0x3140)
        self.cpu.mem_write(self.code + 0x3140, bytes.fromhex('b85a000000 c3'))
        for a, pop in ((0x538150, 4), (0x4498c0, 0), (0xadabe0, 0),
                       (0xad9bc0, 4), (0xad9230, 16)):
            self.cpu.mem_write(a, b'\xc2' + struct.pack('<H', pop))
            self.cpu.hook_add(UC_HOOK_CODE, self.record, begin=a, end=a)

    def record(self, cpu, address, size, data):
        """记录表情、声音、ANI 推进和提交到绘制器的参数。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        self.calls.append((address, cpu.reg_read(UC_X86_REG_ECX),
                           [self.read_i(sp + off) for off in (4, 8, 12, 16)]))

    def invoke(self, address, args):
        """在预设栈上执行目标函数，要求返回指定出口。"""
        self.calls.clear()
        stack = 0x20f0000
        for i, value in enumerate([self.stop] + args):
            self.write_i(stack + 4*i, value)
        self.cpu.reg_write(UC_X86_REG_ESP, stack)
        self.cpu.reg_write(UC_X86_REG_ECX, self.obj)
        self.cpu.emu_start(address, self.stop, count=150000)
        return self.cpu.reg_read(UC_X86_REG_EAX)

    def match(self, text):
        """原样执行 537EB0 的两层查找与 C5B58A 的宽字符串包含判定。"""
        self.cpu.mem_write(self.vector + 0x7000, text.encode('utf-16le') + bytes(2))
        return self.invoke(0x537eb0, [self.vector + 0x7000])


class TitleChat(unittest.TestCase):
    """原版和 Rust 分别验证触发词、装备限制和动画开始边界。"""

    def test_tags(self):
        """首个匹配优先，确认包含方向及空组保留下标。"""
        m = OriginalEmoticon()
        self.assertEqual(len(m.groups), 43)
        for index in range(30, 40):
            for text in m.groups[index]:
                self.assertEqual(m.match(text), index, text)
        for text, result in [('서', 1), ('/서현', 31), ('서현!!', 43), ('Sunny', 43),
                             ('라디오', 30), ('Sosi', 43)]:
            self.assertEqual(m.match(text), result, text)

    def test_worn(self):
        """第十槽同时具备能力 1 和当前索引才调用 538150 及 4498C0。"""
        m = OriginalEmoticon()
        for worn, ability, index, full, expected in [
                (True, 1, 31, 0, [0x538150, 0x4498c0]),
                (False, 1, 31, 0, []), (True, 0, 31, 0, []),
                (True, 1, 30, 0, []), (True, 1, 31, 1, [])]:
            m.write_i(m.who + 0x400 + 10 * 4, m.equ if worn else 0)
            m.write_i(m.equ + 0xc0, ability)
            m.write_i(m.equ + 0xc8, index)
            m.write_i(m.equ + 0xcc, full)
            m.invoke(0x5381b0, [0, 31, m.who])
            self.assertEqual([a for a, _, _ in m.calls], expected)

    def test_display(self):
        """先画底图，第 1 帧才起内容；两者都用脚点减身高，不扣聊天文字高度。"""
        m = OriginalEmoticon()
        m.write_i(m.obj + 0xc, 1)
        m.write_i(m.obj + 0x14, 31)
        m.write_i(m.obj + 0x18, 1)
        for frame, count, rewind in [(0, 1, 0), (1, 2, 1), (2, 2, 0)]:
            m.write_i(m.vector + 0x8000 + 0xf8, frame)
            m.invoke(0x537c10, [390, 350])
            self.assertEqual([v[1:3] for a, _, v in m.calls if a == 0xad9230],
                             [[390, 260]] * count)
            self.assertEqual(sum(a == 0xad9bc0 for a, _, _ in m.calls), rewind)


if __name__ == '__main__':
    unittest.main()
