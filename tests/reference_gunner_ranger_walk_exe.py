"""固定版 CNGunner 的走射坐标与 +104 挂层参数，使用真实枪型、姿势与不同手部的原指令。"""
import struct
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows


class WalkShot(OriginalGameWindows):
    """保留 71DD38、71E1A8、6FD950、6FD9E0、6FE330。动画帧、武器、面向、角色坐标由用例提供。"""

    def __init__(self):
        """外部接口只返回本次状态和帧指针，原表与角度计算不替换。"""
        super().__init__()
        vtable = self.manager + 0x5000
        self.write(self.manager, vtable)
        self.write(self.manager + 0x1E20, 27)
        self.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        self.cpu.mem_write(0xADABE0, b'\xc3')
        self.cpu.mem_write(0x4A0170, bytes.fromhex('8b4104c3'))
        for i, (slot, code) in enumerate([
            (0x644, '8b4104c3'), (0xcc, '8b4108c3'),
            (0x98, '31c0c3'), (0x9c, '31c0c3'), (0xa0, '31c0c3'),
            (0x3b0, '8b442404c1e00a0500000202c20400')
        ]):
            where = self.stop + 0x200 + 32*i
            self.cpu.mem_write(where, bytes.fromhex(code))
            self.write(vtable+slot, where)

    def point(self):
        """读取 71DD89 和 71E209 处已写入的三个有符号世界坐标。"""
        return [struct.unpack('<i', self.cpu.mem_read(self.stack - n, 4))[0] for n in (40, 28, 32)]

    def sample(self, female, kind, right, hand, pose, frame):
        """从上次开火的手开始，先走枪口分支的翻手，再用同一手生成 PTL 的坐标。"""
        animation = 0x2020000 + (25 + pose) * 1024
        self.write(self.manager + 4, kind, right)
        self.write(self.manager + 0xd8, animation)
        self.write(animation + 4, 6 if female else 8)
        self.write(animation + 0xf8, frame)
        self.write(self.manager + 0x2414, female)
        self.write(self.manager + 0x3814, 1 - hand)
        self.cpu.reg_write(UC_X86_REG_ESI, self.manager)
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack - 0x100)
        self.cpu.emu_start(0x71DD38, 0x71DD89, count=600)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x71DD89
        flash = self.point()
        self.cpu.emu_start(0x71E1A8, 0x71E209, count=600)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x71E209
        return flash, self.point()

    def samples(self):
        """每一行有性别、枪型、面向、手、姿势、当前帧和两组三轴坐标。"""
        for female in range(2):
            for kind in range(5):
                for right in range(2):
                    for hand in range(2):
                        for pose in range(9):
                            for frame in range((6 if female else 8) if pose % 3 else 1):
                                args = female, kind, right, hand, pose, frame
                                flash, bullet = self.sample(*args)
                                yield [*args, *flash, *bullet]


def attach_flags():
    """分别运行两处 +104 的压栈和 4BBD80 转接，仅将容器分配跳至 4A8CDE 的第七参数检查。"""
    m = OriginalGameWindows()
    table = m.manager + 0x5000
    m.write(m.manager, table)
    m.write(table + 0x104, 0x4BBD80)
    for base in (25, 74):
        for index in range(9):
            for start in ([0x700DF0, 0x700E34] if base == 74 else [0x700DF0]):
                m.cpu.reg_write(UC_X86_REG_EBX, base + index)
                m.cpu.reg_write(UC_X86_REG_EDI, base)
                m.cpu.reg_write(UC_X86_REG_ESI, m.manager)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.cpu.emu_start(start, 0x4A8C33, count=100)
                bp = m.cpu.reg_read(UC_X86_REG_EBP)
                args = [m.read(bp + 8 + 4*i) for i in range(10)]
                m.cpu.emu_start(0x4A8CDE, 0x4A8D3E, count=3)
                yield args[0], args[6], args[9], m.cpu.reg_read(UC_X86_REG_EIP)
