"""隔离执行 465390、4669D0、46B8CC；保留原计件、损坏、主件和实例标志。"""
import struct

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_skill_exe import OriginalSkills


class OriginalEquipmentSets(OriginalSkills):
    """边界为 PVF 对象输入、穿戴虚接口和 std::map 查询，不替换任何生效比较。"""

    def __init__(self):
        """复用原保护整数，装备对象保留原属性、耐久、清单和所属角色位置。"""
        super().__init__()
        self.maps = {}
        self.parts = {}
        self.lookup_calls = []
        self.cpu.mem_write(self.code + 0x5000, bytes.fromhex('8bc1 c3'))
        self.write_i(self.slot_table + 0x18, self.code + 0x5000)
        self.write_i(self.slot_table + 0x118, 0x4f7a10)
        self.write_i(self.slot_table + 0x134, 0x4f7920)
        self.write_i(self.slot_table + 0x148, 0x4f7960)
        self.cpu.hook_add(UC_HOOK_CODE, self.external)

    def return_value(self, value, pop):
        """容器查找只提供返回节点及原 ABI 栈清理，不修改原调用方。"""
        stack = self.read_i(self.cpu.reg_read(UC_X86_REG_ESP))
        self.cpu.reg_write(UC_X86_REG_EAX, value & 0xffffffff)
        self.cpu.reg_write(UC_X86_REG_EIP, stack & 0xffffffff)
        self.cpu.reg_write(UC_X86_REG_ESP, self.cpu.reg_read(UC_X86_REG_ESP) + 4 + pop)

    def write_values(self, pointer, *values):
        """写入原连续字段和容器指针，整数保护字段仍由 protect 写入。"""
        self.cpu.mem_write(pointer, struct.pack('<' + 'I' * len(values), *(v & 0xffffffff for v in values)))

    def external(self, cpu, address, size, data):
        """std::map 查找和 ETC 索引提供已解码输入；原整数与所有判断照常执行。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        owner = cpu.reg_read(UC_X86_REG_ECX)
        if address == 0x4974d0:
            output = self.read_i(stack + 4)
            key = self.read_i(self.read_i(stack + 8))
            self.write_i(output, self.maps[owner].get(key, owner + 8))
            self.return_value(output, 8)
        elif address == 0x479120:
            key = self.read_i(self.read_i(stack + 4))
            self.return_value(self.parts[key], 4)
        elif address == 0x47cec0:
            key = self.read_i(self.read_i(stack + 4))
            self.lookup_calls.append(key)
            self.return_value(self.maps[owner].get(key, owner + 8) + 12, 4)
        elif address in (0x46ba70, 0x46ba7f, 0x46b908) and self.selecting:
            cpu.emu_stop()

    def map(self, counts):
        """为原 map 迭代器构造存在键与 end；不在夹具中计算激活档位。"""
        pointer = self.allocate(0x30)
        nodes = {count: self.allocate(0x600) for count in counts}
        self.maps[pointer] = nodes
        self.write_i(pointer + 8, pointer + 8)
        return pointer

    def evaluate(self, definitions, worn, parts=None, skill_data=False):
        """每件原对象执行重算、生效、精确键选择，返回与生产选择记录相同的字段。"""
        self.reset()
        self.maps, self.parts, self.lookup_calls = {}, {}, []
        self.selecting = False
        self.cpu.mem_write(0x20c5000, bytes(23 * 4))
        for key, definition in (parts or {}).items():
            pointer = self.allocate(0x30)
            source = self.allocate(0x700)
            self.write_i(pointer + 12, source)
            rows = definition['slots']
            first = self.allocate(max(16, len(rows) * 28))
            self.write_values(pointer + 16, 0, first, first + len(rows) * 28)
            for i, slot in enumerate(rows):
                self.protect(first + i * 28 + 4, slot)
            self.parts[key] = pointer
        objects = []
        for instance in worn:
            definition = definitions[instance['id']]
            pointer = self.allocate(0x900)
            self.cpu.mem_write(pointer, bytes(0x900))
            self.write_i(pointer, self.slot_table)
            self.write_i(pointer + 8, instance['id'])
            self.write_i(pointer + 0x124, instance['slot'])
            self.protect(pointer + 0x130, definition.get('durability', 0))
            self.protect(pointer + 0x700, instance['durability'])
            self.protect(pointer + 0x780, definition.get('part', -1))
            self.write_i(pointer + 0x78c, definition.get('master', -1))
            self.write_i(pointer + 0x790, self.actor)
            members = definition.get('members', [])
            first = self.allocate(max(16, len(members) * 4))
            for i, number in enumerate(members):
                self.write_i(first + i * 4, number)
            self.write_values(pointer + 0x760, first, first + len(members) * 4)
            if definition.get('part', -1) != -1:
                part = parts[definition['part']]
                counts = part['counts']
                self.write_i(pointer + 0x788, int(0 not in counts or part['slots'][0] == instance['slot']))
            else:
                counts = definition.get('counts', [])
            self.write_i(pointer + 0x76c, self.map(counts))
            self.write_i(0x20c5000 + instance['slot'] * 4, pointer)
            objects.append((pointer, instance, definition))
        selected = []
        for pointer, instance, definition in objects:
            self.call(0x4669d0, [], receiver=pointer)
            if skill_data:
                self.lookup_calls.clear()
                self.call(0x46ec40, [], receiver=pointer)
                if self.lookup_calls:
                    count = self.lookup_calls[-1]
                    if count in self.maps[self.read_i(pointer + 0x76c)]:
                        selected.append(dict(item=instance['id'], slot=instance['slot'],
                                             part_set=definition.get('part'), count=count))
                continue
            if not 9 <= instance['slot'] <= 18 or self.call(0x4f7a10, [], receiver=pointer):
                continue
            frame = 0x200e000
            self.cpu.reg_write(UC_X86_REG_EBP, frame)
            self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x100)
            self.cpu.reg_write(UC_X86_REG_ESI, pointer)
            self.cpu.reg_write(UC_X86_REG_EDI, 0)
            self.cpu.reg_write(UC_X86_REG_EAX, 1)
            self.lookup_calls.clear()
            self.selecting = True
            self.cpu.emu_start(0x46b8c5, 0, count=10000)
            self.selecting = False
            if self.cpu.reg_read(UC_X86_REG_EIP) == 0x46ba70:
                count = self.lookup_calls[-1]
                source = self.maps[self.read_i(pointer + 0x76c)]
                if count in source:
                    selected.append(dict(item=instance['id'], slot=instance['slot'],
                                         part_set=definition.get('part'), count=count))
        self.objects = objects
        return sorted(selected, key=lambda s: s['slot'])
