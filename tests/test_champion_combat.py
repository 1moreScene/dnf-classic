"""Citris60 精英属性的建怪、受击、攻击与复活。通过隔离 x86 入口校验 Rust 测试依据。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)
from test_monster_health import OriginalHealth


def instance(*codes):
    """使用 510526 的属性向量和已初始化的怪物对象，虚表继承测试用数值与类型接口。"""
    s = OriginalHealth()
    s.write(s.obj + 0x2268, 1)
    s.write(s.obj + 0x26f4, s.rows, s.rows + 4*len(codes), s.rows + 4*len(codes))
    s.write(s.rows, *codes)
    return s


def boundary(s, entry, code, width, log):
    """仅在调用边界记录参数，不改调用者的选择、等级运算或控制权分支。"""
    def capture(cpu, address, size, user):
        """按栈中原始顺序取出本次调用参数。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        log.append([s.read(sp + i*4 + 4) for i in range(width)])
    s.cpu.mem_write(entry, bytes.fromhex(code))
    s.cpu.hook_add(UC_HOOK_CODE, capture, begin=entry, end=entry)


class ChampionCombat(unittest.TestCase):
    """运行实际消费者，避免以头顶名称或翻译反推效果。"""

    def test_abilities(self):
        """用 925B60 建立可区分的列，再执行 925800 至返回，检查原浮点截断。"""
        for kind, element, expected in [(1, 4, [6, 7, 1]), (2, 4, [8, 10, 1]),
                                         (1, 0, [4, 5, 45]), (2, 0, [4, 5, 75])]:
            s = instance(0x2ff02, 0x2ff03, 0x2000d, 0x3000e, 0x3000f)
            for j in range(0, 0x570, 8):
                s.field(s.attr+j, 1)
            s.modify([(i, 0, (i+1)*100) for i in range(13)], False)
            s.execute(0x925800, s.stop, element, kind, s.obj+0x26f0, s.attr)
            cols = [0x28, 0x38, 0x68, 0x48, 0x58, 0x2a8, 0x2b8, 0x2c8, 0x2d8,
                    0x150, 0x228, 0x238, 0x258]
            self.assertEqual([s.call(0x402180, s.attr+j) for j in cols],
                             expected + [6, 7, 8, 22, 10, 27, 64, 4, 4, 26])

    def test_resistance_columns(self):
        """真实分派表和 17 个原始抗性单元，含超过 100 的负修正。"""
        for initial in (1, 107):
            s = instance(0x3001b)
            for j in range(17):
                s.field(s.attr+0xe8+j*8, initial)
            for reg, v in [(UC_X86_REG_EBP, s.stack+0x1000), (UC_X86_REG_ESI, s.obj),
                           (UC_X86_REG_EBX, s.obj+0x26f0)]:
                s.cpu.reg_write(reg, v)
            s.execute(0x5109bb, 0x510b09)
            found = {s.call(0x92abc0, 0, j): s.call(0x402180, s.attr+0xe8+j*8)
                     for j in range(17)}
            self.assertEqual({k for k, v in found.items() if v != initial},
                             {*range(10), 11, 15})
            self.assertEqual(found[15], initial+int((100-initial)/4))

    def test_defense(self):
        """按实际 ATK 类型和红黑树元素节点运行 +32C，保留原 92B4D0。"""
        for code, atype, elem in [(0x1ff00, 1, 4), (0xff01, 0, 4),
                                   (0x30004, 2, 0), (0x30005, 2, 1),
                                   (0x30006, 2, 3), (0x30007, 2, 2)]:
            s = instance(code)
            atk, head, node = s.mob, s.arr, s.arr+64
            s.cpu.mem_write(0x4bcf50, bytes.fromhex('31c0c20800'))
            s.write(s.table+0x1a8, s.tmp+0x400)
            s.cpu.mem_write(s.tmp+0x400, b'\xb8'+struct.pack('<I', atk)+b'\xc3')
            s.write(atk+0x18, atype)
            s.write(atk+0x40, head)
            s.write(head, node, node, node)
            s.write(node, head, head, head, elem)
            s.write(s.arr+0x100, 100)
            self.assertEqual(s.call(0x5067a0, s.obj, s.arr+0x100, s.obj), 2)
            self.assertEqual(s.read(s.arr+0x100), 0)

    def test_attack_callbacks(self):
        """只替代控制端查询、概率出口、表参数与最终请求，保留原选择顺序和等级。"""
        for i, status in enumerate([3, 11, 15, 0, 6, 2, 5]):
            for controller in (0, 1):
                s = instance(0x2fd14+i)
                s.field(s.attr, 60)
                s.write(s.table+0x544, s.tmp+0x400)
                s.write(s.table+0x428, s.tmp+0x500)
                s.cpu.mem_write(0x4a8e70, bytes([0xb0, controller, 0xc3]))
                log = []
                boundary(s, s.tmp+0x400, 'b001c20c00', 3, log)
                boundary(s, 0x9388c0, 'c21400', 3, log)
                boundary(s, s.tmp+0x500, 'c21c00', 4, log)
                s.cpu.reg_write(UC_X86_REG_ECX, s.obj)
                s.execute(0x507fa0, 0x508192, s.obj, 1, 0, 0)
                self.assertEqual(log, [[status, 0x41a00000, 0], [status, 7, s.obj],
                                       [status, 7, s.obj, 1]] if controller else [])

    def test_launch_and_status(self):
        """入参用非零浮空距离，检查 522B60 实际接收值以及普通 +42C 的拒收分支。"""
        for enabled in (False, True):
            s = instance(*([0x10012, 0x40008] if enabled else []))
            frame = s.stack+0x1000
            s.write(frame-0x10, 390)
            s.cpu.reg_write(UC_X86_REG_EBP, frame)
            s.cpu.reg_write(UC_X86_REG_ESI, s.obj)
            log = []
            boundary(s, 0x522b60, 'c20400', 1, log)
            s.execute(0x4cac51, 0x4cac84)
            self.assertEqual(log, [[0 if enabled else 390]])
            for direct in (0, 1):
                s.write(frame+0x14, direct)
                s.cpu.reg_write(UC_X86_REG_ESI, s.obj)
                s.execute(0x4c406d, 0x4c420a if enabled and not direct else 0x4c40b2)

    def test_wakeup(self):
        """向虚表两条倒地动画路径提供相同三帧，原 AD8030 应只把末帧延迟置零。"""
        for action in (0, 1):
            s = instance(0x20010)
            ani, frames = s.mob, s.arr
            s.write(ani+0x60, frames, frames+3*140)
            s.write(s.table+0x39c, s.tmp+0x300)
            s.write(s.table+0x3c4, s.tmp+0x400)
            for code, value in [(s.tmp+0x300, ani), (s.tmp+0x400, ani if action else 0)]:
                s.cpu.mem_write(code, b'\xb8'+struct.pack('<I', value)+b'\xc3')
            s.cpu.mem_write(0xae3200, bytes.fromhex('89c8c3'))
            s.write(0x1164310, 0)
            fields = [frames+i*140+0x2c for i in range(3)]
            for field in fields:
                s.write(field, field+237)
            s.cpu.reg_write(UC_X86_REG_EBX, s.obj+0x26f0)
            s.cpu.reg_write(UC_X86_REG_ESI, s.obj)
            s.execute(0x5108de, 0x5109bb)
            self.assertEqual([s.read(p)-p for p in fields], [237, 237, 0])

    def test_passive_element(self):
        """在有序集合插入和删除处取样，保留四种属性判断与独立 ATK 的倍率指令。"""
        for i, element in enumerate([0, 1, 3, 2]):
            s = instance(0x3fe09+i)
            s.write(s.table+0x198, s.tmp+0x300)
            s.write(s.table+0x1a8, s.tmp+0x400)
            for code, value in [(s.tmp+0x300, s.obj), (s.tmp+0x400, s.mob)]:
                s.cpu.mem_write(code, b'\xb8'+struct.pack('<I', value)+b'\xc3')
            log = []

            def capture(cpu, address, size, user):
                """集合成员地址仅在本次调用帧有效，立即取值。"""
                offset = 4 if address == 0x476590 else 8
                log.append(s.read(s.read(cpu.reg_read(UC_X86_REG_ESP)+offset)))

            for entry, stub in [(0x476590, 'c20400'), (0x474c70, 'c20800')]:
                s.cpu.mem_write(entry, bytes.fromhex(stub))
                s.cpu.hook_add(UC_HOOK_CODE, capture, begin=entry, end=entry)
            s.field(s.mob, 100.0)
            s.call(0x4abf90, s.obj)
            self.assertEqual(log, [4, element])
            self.assertEqual(s.call(0x402180, s.mob), 0x42d1ffff)

    def test_blast(self):
        """复活 48001 和普通狂龙之吼的攻击位、受击框通知、声音须分开验证。"""
        for mode in (2, 3):
            s = instance()
            s.write(s.obj+0x890, mode)
            s.write(s.obj+0x49c, 1)
            s.write(s.table+0x2ec, 0x43e480)
            s.write(s.table+0x118, s.tmp+0x500)
            s.cpu.reg_write(UC_X86_REG_ESI, s.obj)
            s.cpu.reg_write(UC_X86_REG_EDI, s.obj)
            log = []
            boundary(s, 0xb48ba0, 'c20c00', 3, log)
            boundary(s, 0xb48b70, 'c21000', 4, log)
            boundary(s, s.tmp+0x500, 'c21000', 1, log)
            s.execute(0x6b5957, 0x6b59ca)
            self.assertEqual(s.read(s.obj+0x49c), int(mode == 2))
            commands = [[0, 1, 0], [0, 0, 0, 2000]] if mode == 3 else []
            self.assertEqual(log, commands+[[0xdc9e30]])

    def test_resurrection(self):
        """检查控制端、观察席和场景禁止分支的 HP、15 参数、删项和定时通知。"""
        for controller, scene in [(1, 0), (0, 0), (1, 1)]:
            s = instance(0x20013, 0x40011)
            s.field(s.world+4, scene)
            s.write(s.table+0x60, 0x4083f0)
            s.write(s.table+0x244, s.tmp+0x400)
            s.write(s.table+0x2cc, s.tmp+0x500)
            s.cpu.mem_write(s.tmp+0x400, bytes.fromhex('b8d2040000c3'))
            s.cpu.mem_write(0x4a8e70, bytes([0xb0, controller, 0xc3]))
            log = []
            boundary(s, s.tmp+0x500, 'c23400', 13, log)
            boundary(s, 0xb48bc0, 'c20c00', 3, log)
            boundary(s, 0xb48b70, 'c21000', 4, log)
            s.cpu.reg_write(UC_X86_REG_EDI, 0)
            s.cpu.reg_write(UC_X86_REG_EBX, s.obj)
            s.execute(0x5071f8, 0x507295)
            self.assertEqual(s.cpu.reg_read(UC_X86_REG_EDI), 0 if scene else 1234)
            self.assertEqual(s.read(s.rows), 0x20013 if scene else 0x40011)
            wave = [[48001, 3, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0]] if controller else []
            self.assertEqual(log, [] if scene else wave+[[8, 0, 0], [9, 0, 0, 2000]])


if __name__ == '__main__':
    unittest.main()
