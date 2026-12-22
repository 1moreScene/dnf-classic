"""用同版本原读写、角色虚表入口和物品说明分支验证普通装备穿戴限制。"""
import struct

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI,
                               UC_X86_REG_ESP)
from reference_skill_exe import OriginalSkills


class OriginalWear(OriginalSkills):
    """提供已解码的角色和装备资料，保留完整 4C73F0、技能查表和保护整数操作。"""

    def __init__(self):
        """装备采用原虚表；角色只提供本例使用的属性和职业接口。"""
        super().__init__()
        self.frame = 0x200E000
        self.write_i(self.actor_table + 0x45C, 0x4C73F0)
        self.write_i(self.actor_table + 0x6A0, 0x4F26A0)
        self.write_i(self.actor_table + 0x764, self.code + 0x5000)
        self.cpu.mem_write(self.code + 0x5000, b'\xb8' + struct.pack('<I', self.attributes) + b'\xc3')
        self.write_i(0x108C6BC, 0x20B0000)
        self.write_i(0x20B002C, 1)
        for address in (0xC5BA03, 0x4048D0, 0x899580, 0x5658E0, 0x9CC16B):
            self.cpu.hook_add(UC_HOOK_CODE, self.external, begin=address, end=address)
        for address in (0x488B8A, 0x488BA3, 0xB2EB90, 0x951100):
            self.cpu.hook_add(UC_HOOK_CODE, self.message, begin=address, end=address)

    def message(self, cpu, address, size, data):
        """在拒绝、弹窗入口记录原调用参数，语言表按编号返回占位指针。"""
        if address in (0x488B8A, 0x488BA3):
            cpu.emu_stop()
            return
        stack = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0x951100:
            self.notice = (self.read_i(stack + 4), self.read_i(stack + 8))
            cpu.emu_stop()
        else:
            cpu.reg_write(UC_X86_REG_EAX, self.read_i(stack + 4))
            cpu.reg_write(UC_X86_REG_EIP, self.read_i(stack))
            cpu.reg_write(UC_X86_REG_ESP, stack + 4)

    def external(self, cpu, address, size, data):
        """边界为成功的类型转换、标签匹配、词法值和未实例化的 SKL 注册表查找。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0x9CC16B:
            cpu.emu_stop()
            return
        if address == 0xC5BA03:
            value = self.read_i(stack + 4)
            assert value in (self.actor, self.item)
        elif address == 0x4048D0:
            assert self.read_i(stack + 8) == 0xE96C24
            value = 1
        elif address == 0x899580:
            value = self.required
        else:
            job, index = self.read_i(stack + 4), self.read_i(stack + 8)
            self.lookups.append((job, index))
            value = self.skill if self.foreign_info else 0
        cpu.reg_write(UC_X86_REG_EAX, value & 0xFFFFFFFF)
        cpu.reg_write(UC_X86_REG_EIP, self.read_i(stack))
        cpu.reg_write(UC_X86_REG_ESP, stack + 4)

    def run_block(self, start, end, source, destination):
        """隔离执行入口内一段原指令，要求到达确定的出口。"""
        for reg, value in [(UC_X86_REG_EBP, self.frame), (UC_X86_REG_ESP, self.frame - 0x800),
                           (UC_X86_REG_ESI, source), (UC_X86_REG_EDI, destination),
                           (UC_X86_REG_EBX, self.item)]:
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(start, end, count=10000)
        reached = self.cpu.reg_read(UC_X86_REG_EIP)
        assert reached == end or (end == 0x9CC126 and reached == 0x9CC16B), hex(reached)
        return reached

    def evaluate(self, required, skills, job=0, jobs=(0,), level=20, minimum=20, slot=9, local=True):
        """从声明缺省值或显式编号开始，安装实例和技能，返回原穿戴结果与说明颜色。"""
        self.reset()
        self.foreign_info = False
        self.lookups = []
        self.required = required
        self.item = self.allocate(0x900)
        declaration = self.allocate(0x900)
        self.write_i(self.item, 0xD29DFC)
        self.write_i(self.item + 4, 2)
        self.write_i(self.item + 0x124, slot)
        self.protect(self.item + 0x138, 0)
        self.run_block(0x8CAC89, 0x8CACA0, declaration, 0)
        if required is not None:
            self.run_block(0x8DBA8D, 0x8DE501, 0, declaration)
        self.write_i(declaration + 0x54, minimum)
        self.cpu.mem_write(declaration + 0x40, bytes(i in jobs for i in range(6)))
        self.run_block(0x469E70, 0x469E8C, self.item, declaration)
        self.run_block(0x46A20D, 0x46A24F, self.item, declaration)
        self.write_i(0x10DC134, self.actor if local else 0)
        self.write_i(0x108BDD8, 0x20C6100)
        for offset in (0x18, 0x2A0, 0x2A8, 0x2B0, 0x308):
            self.protect(0x20C6100 + offset, 0)
        self.write_i(self.actor + 0x2410, job)
        self.write_i(0x20C6000, job)
        self.protect(self.attributes, level)
        for index, (learned, effective) in skills.items():
            pointer = self.allocate(0x400)
            self.write_i(self.actor + 0x268C + index * 4, pointer)
            self.protect(pointer + 0x314, learned)
            self.protect(pointer + 0x31C, effective)
        permitted = self.call(0x4C73F0, [self.item], receiver=self.actor) & 0xff
        if not local:
            return permitted, None
        self.run_block(0x9CBDA8, 0x9CBDE3, 0, 0)
        self.foreign_info = not self.cpu.mem_read(self.frame - 0x29, 1)[0]
        self.write_i(self.frame - 0x34, self.item)
        self.write_i(self.frame - 0x10, 0)
        reached = self.run_block(0x9CC033, 0x9CC126, 0, 0)
        color = self.read_i(self.frame - 0x18) & 0xFFFFFFFF if reached == 0x9CC126 else None
        return permitted, color

    def request(self, option, sealed, rank, *, maximum=0, durability=0):
        """执行增幅字段赋值和实例复制，再从原部位比较运行到拒绝、提示、解封或后续请求。"""
        self.evaluate(33, {33: (rank, rank)})
        self.notice = None
        source = self.allocate(0x38)
        for offset in range(0, 0x38, 8):
            self.protect(source + offset, 0)
            self.protect(self.item + 0x6E8 + offset, 0)
        self.write_i(self.frame + 0x18, option)
        self.write_i(self.frame + 0x1C, 128)
        self.run_block(0x45B1C4, 0x45B241, source, 0)
        self.protect(self.item + 0x130, maximum)
        self.protect(source + 0x18, durability)
        self.call(0x410270, [source], receiver=self.item + 0x6E8)
        self.cpu.mem_write(self.item + 0x30, bytes([sealed]))
        self.write_i(self.frame + 0xC, 9)
        for reg, value in [(UC_X86_REG_EBP, self.frame), (UC_X86_REG_ESP, self.frame - 0x800),
                           (UC_X86_REG_EDI, self.actor), (UC_X86_REG_EBX, self.item)]:
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(0x488B3F, 0x488BED, count=10000)
        return self.notice or {0x488B8A: 'reject', 0x488BA3: 'seal',
                               0x488BED: 'continue'}[self.cpu.reg_read(UC_X86_REG_EIP)]
