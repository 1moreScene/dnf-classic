"""在隔离的固定版本映像中执行职业默认查询、强化、增幅。"""
import re
import struct
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ESP,
                               UC_X86_REG_ESI, UC_X86_REG_FPCW, UC_X86_REG_EIP)
from reference_skill_exe import OriginalSkills


def section(text, name):
    """独立读取同一份 PVF 的标签参数，不调用 Rust 的脚本解释器。"""
    return text.split('['+name+']', 1)[1].split('[', 1)[0].split()


class OriginalEquipment(OriginalSkills):
    """保留原等级索引、分支、职业选择、系数运算、两处截断及输出字段。"""
    def __init__(self, archive):
        """外部装载、虚表和保护浮点存储为夹具边界。"""
        super().__init__()
        self.archive = archive
        self.paths = {int(i): 'equipment/' + path.lower() for i, path in
                      re.findall(r'(\d+)\s+`([^`]+)`', archive.read('equipment/equipment.lst').decode('utf-8-sig'))}
        self.up = archive.read('etc/upgrade.etc').decode()
        self.amp = archive.read('etc/amplifyupgrade.etc').decode()
        self.opt = archive.read('etc/amplifyitem.etc').decode()
        self.item = self.allocate(0x100)
        self.instance = self.allocate(0x80)
        self.kind = self.allocate(0x40)
        self.output = self.allocate(0x400)
        self.manager = self.allocate(8)
        self.extra = self.allocate(0x700)
        self.options = self.allocate(0x200)
        self.write_i(self.manager, self.extra)
        self.write_i(self.manager + 4, self.options)
        self.cpu.mem_write(0x485570, b'\xb8'+struct.pack('<I', self.manager)+b'\xc3')
        for slot, address in [(0x18, self.item), (0x10c, self.instance), (0xf8, self.kind)]:
            target = self.code + 0x3000 + slot * 8
            self.write_i(self.actor_table + slot, target)
            self.cpu.mem_write(target, b'\xb8'+struct.pack('<I', address)+b'\xc3')
        # 保护浮点赋值、复制和乘赋值改为普通 f32 存储；整数仍用原双副本。
        for addr in (0x404540, 0x404590):
            self.cpu.mem_write(addr, bytes.fromhex('8b442404 8b00 8901 c20400'))
        self.cpu.mem_write(0x5c1bd0, bytes.fromhex('8b442404 d900 d809 d919 c20400'))
        self.cpu.mem_write(0x8bf750, bytes.fromhex('5657 8bf9 8b74240c b922000000 f3a5 5f5e c20400'))
        self.cpu.mem_write(0x46f580, b'\xc3')
        self.write_i(0x113f310, 3)
        self.float_at(0x113f300, 2)
        self.float_at(0x113f308, 0.5)
        self.base = 0x108d938
        for i, v in enumerate(section(self.up, 'level')):
            self.float_at(self.base + 0x10 + i*8, v)
        self.rows = self.allocate(0x88*255)
        self.write_i(self.base+4, self.rows)
        self.write_i(self.base+8, self.rows+0x88*255)
        self.write_i(self.extra+4, self.rows)
        for i, v in enumerate(section(self.up, 'stat weights by rarity')):
            self.float_at(self.base+0xf0+i*8, v)
        for i, v in enumerate(section(self.amp, 'correction grade by rarity')[1::2]):
            self.protect(self.extra+0x46c+i*8, int(v))
        for i, v in enumerate(section(self.opt, 'rarity weight')[1::2]):
            self.float_at(self.options+0x1c+i*8, v)
        self.protect(self.options+0x4c, int(section(self.opt, 'equip level const')[0]))
        self.float_at(self.options+0x54, section(self.opt, 'amplification weight by level')[0])
        for i, v in enumerate(section(self.opt, 'bonus weight by equipment type')):
            self.float_at(self.options+0xa4+i*8, v)

    def float_at(self, addr, value):
        """保持脚本到单精度的转换边界。"""
        self.cpu.mem_write(addr, struct.pack('<f', float(value)))

    def evaluate(self, item, job=0):
        """从原 469016 执行至 4693EA，再独立执行 45FDF0。"""
        text = self.archive.read(self.paths[item['id']]).decode('cp949', 'replace')
        slot, level, opt = item['slot'], item['attribute'] & 31, item['enhance_type']
        self.protect(self.item+0x1c, int(section(text, 'grade')[0]))
        self.write_i(self.item+0x6c, int(section(text, 'rarity')[0]))
        self.write_i(self.kind, slot)
        self.protect(self.instance+8, level)
        self.protect(self.instance+0x28, opt)
        self.protect(self.instance+0x30, item['enhance_value'])
        for i, value in enumerate(section(self.amp, 'amplification const')[4*level:4*level+4]):
            self.protect(self.rows+level*0x88+0x68+i*8, int(value))
        addition = self.call(0x45fdf0, [], receiver=self.actor) if opt else 0
        if not level:
            return [0, 0], [0., 0.], addition
        row = section(self.up, 'table')[(level-1)*10:level*10]
        for offset, v in zip([0, 8, 32, 16, 40], row):
            self.float_at(self.rows+(level-1)*0x88+offset, v)
        if slot == 9:
            self.cpu.mem_write(self.item+0x4c, bytes(int(i == job) for i in range(6)))
            sub = int(section(text, 'sub type')[0])
            self.protect(self.kind+4, sub)
            path = re.findall(r'\d+\s+`([^`]+)`', self.archive.read('character/character.lst').decode('utf-8-sig'))[job]
            chr_text = self.archive.read('character/'+path.lower()).decode('cp949', 'replace')
            rates = section(chr_text, 'upgrade weapon attack power rate')
            for i, tag in enumerate(['equipment physical attack', 'equipment magical attack']):
                self.protect(self.output+0x90+i*16, int(section(text, tag)[0]) if '['+tag+']' in text else 0)
                self.float_at(0x1092420+(job*6+sub)*16+i*8, rates[sub*2+i])
        for offset in (0xb0, 0xb8, 0xc8, 0xd0):
            self.protect(self.output+offset, 0)
        for offset in (0xc0, 0xd8):
            self.float_at(self.output+offset, 0)
        frame = 0x200e000
        self.write_i(frame-0x24, self.actor)
        self.write_i(frame+8, slot)
        for reg, val in [(UC_X86_REG_EBP, frame), (UC_X86_REG_ESP, frame-0x200),
                         (UC_X86_REG_ESI, self.output), (UC_X86_REG_EBX, level), (UC_X86_REG_FPCW, 0x27f)]:
            self.cpu.reg_write(reg, val)
        self.cpu.emu_start(0x469016, 0x4693ea, count=100000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x4693ea
        offsets = (0xb0, 0xc8) if slot == 9 else (0xb8, 0xd0)
        base = [self.call(0x402180, [], receiver=self.output+o) for o in offsets]
        flat = [struct.unpack('<f', self.cpu.mem_read(self.output+o, 4))[0] for o in (0xc0, 0xd8)]
        return base, flat, addition
