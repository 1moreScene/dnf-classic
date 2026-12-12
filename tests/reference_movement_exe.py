"""执行原移动轴选择、原输入方向入口及原基础参数生产指令块。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_FPCW
from reference_command_exe import OriginalCommands


class OriginalMovement(OriginalCommands):
    """仅替换保护数值存储与对象虚接口，不替换方向选择及速度计算。"""
    def __init__(self):
        """构造无窗口角色、向量和命令历史容器。"""
        super().__init__()
        self.actor = 0x20c0000
        self.motion = 0x20d0100
        self.motion_vector = 0x20d1000
        self.actor_table = 0x20d2000
        self.capture = 0x2065000
        self.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        self.cpu.mem_write(0x438b60, bytes.fromhex('d901 c3'))
        self.cpu.mem_write(self.capture, b'\xc2\x18\x00')
        self.cpu.hook_add(UC_HOOK_CODE, self.record_parameters, begin=self.capture, end=self.capture)
        self.write_i(self.actor_table + 0x4b0, self.capture)
        self.cpu.mem_write(self.capture + 0x40, b'\xb8' + struct.pack('<I', self.checker) + b'\xc3')
        self.write_i(self.actor_table + 0x75c, self.capture + 0x40)
        self.cpu.mem_write(self.capture + 0x80, bytes.fromhex('8b8100300000 c20400'))
        self.write_i(self.actor_table + 0x434, self.capture + 0x80)
        self.attributes = 0x20d3000
        self.cpu.mem_write(self.capture + 0xc0, b'\xb8' + struct.pack('<I', self.attributes) + b'\xc2\x04\x00')
        self.write_i(self.actor_table + 0x368, self.capture + 0xc0)
        self.cpu.mem_write(0x402320, bytes.fromhex('8b442404 8b10 8911 8bc1 c20400'))
        self.cpu.mem_write(0x4020f0, b'\xc3')
        for address, keys in ((0x1092380, (2, 3)), (0x1092390, (0, 1))):
            buffer = self.key_data + (address - 0x1092380) * 4
            self.write_vector(address, buffer, 2, 4)
            self.cpu.mem_write(buffer, struct.pack('<2i', *keys))

    def record_parameters(self, cpu, address, size, data):
        """记录原虚函数收到的参数，Python 不计算其基础速度或修正值。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        axis, straight, diagonal = (self.read_i(stack + at) for at in (4, 8, 12))
        self.parameters[axis] = dict(straight_speed=straight, diagonal_speed=diagonal,
                                     acceleration=self.read_i(stack + 20))

    def axis(self, case):
        """完整执行原 4C8C80 的绕过控制门分支，直接读取实际写回速度和加速度。"""
        self.cpu.mem_write(self.actor, bytes(0x4000))
        self.cpu.mem_write(self.motion, bytes(0x200))
        self.cpu.mem_write(self.motion_vector, bytes(0x100))
        self.write_i(self.actor + 0xc8, self.motion)
        self.write_i(self.motion, self.motion_vector)
        self.write_i(self.motion_vector, self.table)
        parameters = case['parameters']
        for address, key in ((0x1e88, 'straight_speed'), (0x1e98, 'diagonal_speed'), (0x1ea8, 'acceleration')):
            self.write_i(self.actor + address, parameters[key])
        self.write_i(self.actor + 0x1ecc, case['movement_rate'])
        direction = ['Left', 'Right', 'Up', 'Down', 'Stopped'].index(case['direction'])
        stack = 0x200f000
        self.cpu.mem_write(stack, struct.pack('<5I', self.stop, 0, direction, int(case['diagonal']), 1))
        self.cpu.reg_write(UC_X86_REG_ESP, stack)
        self.cpu.reg_write(UC_X86_REG_ECX, self.actor)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.cpu.emu_start(0x4c8c80, self.stop, count=10000)
        return dict(velocity=struct.unpack('<f', self.cpu.mem_read(self.vector + 12, 4))[0],
                    acceleration=self.read_i(self.motion_vector + 0x1c))

    def base_parameters(self, running, modifiers, jumping=False):
        """执行状态入口中完整的倍率、取整、参数调用指令块；不执行入口其余对象生命周期。"""
        self.parameters = [None, None]
        self.cpu.mem_write(self.actor, struct.pack('<I', self.actor_table))
        frame = 0x200e000
        if jumping:
            # 从对应原入口常量读取起跳基础；跳跃块自己执行 Y 的有符号除二。
            addresses = (0xd292d8, 0xd292dc, 0xd292d4, 0xd26320) if running else (0xd26328, 0xd2632c, 0xd26320, 0xd26324)
            for field, constant in zip((0x201c, 0x2024, 0x202c, 0x2034), addresses):
                self.write_i(self.actor + field, int(struct.unpack('<f', self.cpu.mem_read(constant, 4))[0]))
            self.cpu.mem_write(frame + 0x14, struct.pack('<f', modifiers[0]))
            self.cpu.mem_write(frame + 0x10, struct.pack('<f', modifiers[1]))
        else:
            self.cpu.mem_write(frame + 12, struct.pack('<f', modifiers[0]))
            self.cpu.mem_write(frame - (0x1c if running else 0x20), struct.pack('<f', modifiers[1]))
        self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x200)
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        start, end = (0x4cb2be, 0x4cb354) if jumping else ((0x4e9084, 0x4e90e4) if running else (0x4ca1cd, 0x4ca22d))
        self.cpu.emu_start(start, end, count=10000)
        return self.parameters

    def directions(self, history, confused):
        """执行完整 4DB450，包含原 B465F0 最近按住选择与混乱方向反转。"""
        self.cpu.mem_write(self.actor, struct.pack('<I', self.actor_table))
        self.write_i(self.actor + 0x3000, int(confused))
        self.cpu.mem_write(self.checker, bytes(0x100))
        self.write_i(self.checker, 0xd0a68c)
        self.write_vector(self.checker + 0x40, self.history_data, len(history), 16)
        for index, (key, down) in enumerate(history):
            self.cpu.mem_write(self.history_data + index * 16, struct.pack('<iiiBB2x', key, index, 0, down, 0))
        result = []
        for axis in (0, 1):
            stack = 0x200f000
            self.cpu.mem_write(stack, struct.pack('<II', self.stop, axis))
            self.cpu.reg_write(UC_X86_REG_ESP, stack)
            self.cpu.reg_write(UC_X86_REG_ECX, self.actor)
            self.cpu.emu_start(0x4db450, self.stop, count=10000)
            result.append(['Left', 'Right', 'Up', 'Down', 'Stopped'][self.cpu.reg_read(UC_X86_REG_EAX)])
        return result

    def gravity(self, parameters, fixed):
        """完整执行原 4C9260，包括固定基础、地图门控、百分比及整数溢出顺序。"""
        self.cpu.mem_write(self.actor, bytes(0x4000))
        self.write_i(self.actor, self.actor_table)
        self.write_i(self.actor + 0x1ef0, parameters['base_gravity'])
        self.write_i(self.actor + 0x1f14, parameters['actor_adjustment'])
        adjustment = parameters['map_adjustment']
        if adjustment is not None:
            self.write_i(self.actor + 0xd4, 0x20d4000)
            self.write_i(0x20d4000 + 0x114, 0x20d5000)
            self.write_i(0x20d5000 + 0x7c0, adjustment)
        self.write_i(self.attributes + 0x288, parameters['jump_speed'])
        self.cpu.mem_write(self.attributes + 0x290, struct.pack('<f', parameters['jump_speed_multiplier']))
        stack = 0x200f000
        self.cpu.mem_write(stack, struct.pack('<II', self.stop, int(fixed)))
        self.cpu.reg_write(UC_X86_REG_ESP, stack)
        self.cpu.reg_write(UC_X86_REG_ECX, self.actor)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.cpu.emu_start(0x4c9260, self.stop, count=10000)
        result = self.cpu.reg_read(UC_X86_REG_EAX)
        return result if result < 0x80000000 else result - 0x100000000
