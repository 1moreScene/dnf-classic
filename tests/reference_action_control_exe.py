"""执行原 4EC9B0 公共分派指令块，并调用原 4FC5B0、B472E0、4E0EA0。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_FPCW
from reference_skill_exe import OriginalSkills


class OriginalActionControl(OriginalSkills):
    """对象虚接口提供调用上下文；原动作优先级、请求门限及预输入消耗照常执行。"""
    def __init__(self):
        """复用原保护整数池，另外准备已注册公共指令和无系统分配的临时向量。"""
        super().__init__()
        self.checker = 0x20b0000
        self.checker_table = 0x20b0800
        self.write_i(self.checker_table + 0x48, 0xb472e0)
        self.flags_callback = self.code + 0x1400
        self.cpu.mem_write(self.flags_callback, b'\xc2\x04\x00')
        self.cpu.hook_add(UC_HOOK_CODE, self.read_flags, begin=self.flags_callback, end=self.flags_callback)
        self.write_i(self.actor_table + 0x2c, self.flags_callback)
        for index, (slot, offset, pop) in enumerate(((0x60c, 0x3010, 0), (0x3ac, 0x3014, 4), (0x614, 0x3018, 0), (0x698, 0x301c, 0), (0x69c, 0x3020, 4))):
            address = self.code + 0x1500 + index * 0x40
            self.cpu.mem_write(address, bytes.fromhex('8b81') + struct.pack('<I', offset) + (b'\xc3' if not pop else b'\xc2' + struct.pack('<H', pop)))
            self.write_i(self.actor_table + slot, address)
        self.cpu.mem_write(self.code + 0x1700, b'\xb8' + struct.pack('<I', self.checker) + b'\xc3')
        self.write_i(self.actor_table + 0x75c, self.code + 0x1700)
        self.write_i(self.actor_table + 0x2a0, 0x4fc5b0)
        self.write_i(self.actor_table + 0x774, 0x4e0ea0)
        self.cpu.mem_write(0x4a8e70, b'\xa1' + struct.pack('<I', 0x20c7060) + b'\xc3')
        self.cpu.mem_write(0xc5b6da, b'\xc3')
        for address, pop in ((0x407070, 4), (0x406070, 12)):
            self.cpu.mem_write(address, b'\xc2' + struct.pack('<H', pop))
            self.cpu.hook_add(UC_HOOK_CODE, self.append_argument, begin=address, end=address)

    def read_flags(self, cpu, address, size, data):
        """返回对象类型查询的给定结果，调用方的死亡保护和优先级判断仍是原指令。"""
        requested = self.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4)
        cpu.reg_write(UC_X86_REG_EAX, int(self.object_flags & requested == requested))

    def append_argument(self, cpu, address, size, data):
        """仅为原 vector 追加/插入保留参数值；不决定应请求哪个状态或传什么参数。"""
        vector = cpu.reg_read(UC_X86_REG_ECX)
        stack = cpu.reg_read(UC_X86_REG_ESP)
        pointer = self.read_i(stack + (4 if address == 0x407070 else 12))
        start, end = self.read_i(vector + 4), self.read_i(vector + 8)
        if start == 0:
            start = self.allocate(64)
            end = start
            self.cpu.mem_write(vector + 4, struct.pack('<3I', start, end, start + 64))
        self.write_i(end, self.read_i(pointer))
        self.write_i(vector + 8, end + 4)

    def process(self, case):
        """执行实际公共分派至 4EE09B 边界；不假称覆盖前后职业技能和状态生命周期。"""
        self.reset()
        control, commands, queue = case['control'], case['commands'], case['queue']
        self.object_flags = queue['object_flags']
        self.write_i(0x20c7060, int(control['controlling']))
        for offset, value in ((0x1e20, control['state']), (0x203c, control['jump_phase']),
                              (0x2044, control['jump_attack_count']), (0x204c, control['jump_attack_limit']),
                              (0x20dc, control['attack_index']), (0x2fd4, control['attack_buffer'])):
            self.protect(self.actor + offset, value)
        self.write_i(self.actor + 0x184, control['pause_kind'])
        self.write_i(self.actor + 0x2ce8, control['next_attack_override'])
        self.write_i(self.actor + 0x3010, int(control['dash_motion_available']))
        self.write_i(self.actor + 0x3014, int(control['attack_motion_available']))
        self.write_i(self.actor + 0x3018, int(control['pick_up_instead_of_attack']))
        self.write_i(self.actor + 0x301c, control['attack_index'] + (control['combo_accept_frame'] is not None))
        self.write_i(self.actor + 0x3020, control['combo_accept_frame'] or 0)
        self.write_i(self.actor + 0x2d6c, int(control['pick_up_instead_of_attack']))
        self.write_i(0x108c708, 0x20b5000)
        self.cpu.mem_write(0x20b5004, b'\xff\xff')
        self.write_i(self.actor + 0xd8, 0x20b6000)
        self.write_i(0x20b60f8, control['animation_frame'])
        self.cpu.mem_write(self.checker, bytes(0x100))
        self.write_i(self.checker, self.checker_table)
        sentinel = 0x20b1100
        self.write_i(self.checker + 0x74, sentinel)
        self.write_i(sentinel, 0x20b1000)
        registered = [(0x22dc, commands['attack']), (0x2308, commands['jump']),
                      (0x2334, commands['dash'][0]), (0x2360, commands['dash'][1])]
        for index, (offset, matched) in enumerate(registered):
            node = 0x20b1000 + index * 16
            self.write_i(node, node + 16 if index != len(registered) - 1 else sentinel)
            self.write_i(node + 8, self.actor + offset)
            self.write_i(self.actor + offset + 0x24, int(matched))
            self.cpu.mem_write(self.actor + offset + 0x28, b'\x01')
        self.cpu.mem_write(self.actor + 0x480, bytes([queue['enabled'], bool(queue['pending'] and queue['pending']['sent'])]))
        pending = queue['pending']
        self.write_i(self.actor + 0x484, -1 if pending is None else pending['state'])
        self.write_i(self.actor + 0x498, 0 if pending is None else pending['priority'])
        storage = self.allocate(64)
        arguments = [] if pending is None else pending['arguments']
        self.cpu.mem_write(self.actor + 0x488, struct.pack('<4I', 0, storage, storage + len(arguments) * 4, storage + 64))
        for index, value in enumerate(arguments):
            self.write_i(storage + index * 4, value)
        frame = 0x200e000
        self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x400)
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        # 这两个门控位于分派块之前，证据为 4EC9B0；下面的状态分派、B472E0 和请求函数完整执行。
        if control['controlling'] and control['pause_kind'] != 2:
            self.cpu.emu_start(0x4edbf1, 0x4ee09b, count=1000000)
        state = self.read_i(self.actor + 0x484)
        pending = None
        if state != -1:
            start, end = self.read_i(self.actor + 0x48c), self.read_i(self.actor + 0x490)
            pending = dict(state=state, arguments=[self.read_i(at) for at in range(start, end, 4)],
                           priority=self.read_i(self.actor + 0x498), sent=bool(self.cpu.mem_read(self.actor + 0x481, 1)[0]))
        buffer = self.call(0x402180, [], receiver=self.actor + 0x2fd4)
        return dict(queue=dict(enabled=queue['enabled'], object_flags=self.object_flags, pending=pending), attack_buffer=buffer)
