"""直接执行原城镇速度指令、远端移动消费者、点通行和逐轴物理。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_EDI, UC_X86_REG_ESP, UC_X86_REG_FPCW
from reference_skill_exe import OriginalSkills
from reference_physics_exe import ROOT, load_pe

DIRECTIONS = ['Left', 'Right', 'Up', 'Down', 'Stopped']


class OriginalVirtualCharacter(OriginalSkills):
    """保留原保护浮点读写、位置舍入和目标处理，只替换对象环境和无设备向量存储。"""
    def __init__(self):
        """装入真实对象虚接口及 438B60 原保护浮点读取器，所有数值计算仍运行原指令。"""
        super().__init__()
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        self.cpu.mem_write(0x438b60, raw[offset(0x438b60):offset(0x438b60) + 16])
        self.motion = self.skill
        for slot, function in ((0x94, 0x4a5d60), (0x98, 0x408480), (0x9c, 0x408490), (0xa0, 0x4084a0),
                               (0x1b8, 0x4b1f70), (0x1bc, 0x4b1200), (0x1f0, 0x4b1cc0), (0xb8, 0x4b3b20)):
            self.write_i(self.actor_table + slot, function)
        flags = self.code + 0x2000
        self.cpu.mem_write(flags, bytes.fromhex('8b542404 8bc2 83e012 3bc2 0f94c0 0fb6c0 c20400'))
        self.write_i(self.actor_table + 0x2c, flags)
        self.cpu.mem_write(self.code + 0x2200, bytes.fromhex('b801000000 c3'))
        self.write_i(self.actor_table + 0x100, self.code + 0x2200)
        self.cpu.mem_write(0xb3ca20, b'\xc2\x04\x00')
        self.cpu.mem_write(0xb3cb00, b'\xc2\x08\x00')
        self.cpu.mem_write(0xb3db10, b'\xc3')
        self.cpu.hook_add(UC_HOOK_CODE, self.append_packet, begin=0xb3cb00, end=0xb3cb00)
        self.cpu.mem_write(self.code + 0x2300, b'\xc2\x14\x00')
        self.cpu.hook_add(UC_HOOK_CODE, self.capture_direction, begin=self.code + 0x2300, end=self.code + 0x2300)

    def append_packet(self, cpu, address, size, data):
        """只代替原报文容器追加字节，原写入字段、编码和取整仍来自 4B2110。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        self.packet.extend(cpu.mem_read(self.read_i(stack + 4), self.read_i(stack + 8)))

    def capture_direction(self, cpu, address, size, data):
        """记录原 4B1170 送给虚接口的两个实际方向，不用 Python 重写解码算法。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        self.decoded = [DIRECTIONS[self.read_i(stack + offset)] for offset in (12, 16)]

    def setup(self, character):
        """装入两轴浮点状态、前帧/目标位置和原保护倍率，保持各存储彼此独立。"""
        self.reset()
        self.protect(0x108d904, 0x3f000000)
        self.write_i(self.actor + 0xc8, self.motion)
        self.write_i(self.motion + 8, self.table)
        self.write_i(self.motion + 0x74, self.actor)
        self.cpu.mem_write(self.vector, bytes(24))
        for axis, state in enumerate(character['axes']):
            self.cpu.mem_write(self.vector + axis * 4, struct.pack('<f', state['position']))
            self.cpu.mem_write(self.vector + 12 + axis * 4, struct.pack('<f', state['velocity']))
            self.write_i(self.motion + 36 + axis * 4, state['acceleration'])
            self.write_i(self.motion + 48 + axis * 4, state['acceleration_remaining_ms'])
        for axis in range(2):
            self.write_i(self.actor + 0x25c + axis * 4, DIRECTIONS.index(character['directions'][axis]))
            self.write_i(self.actor + 0x264 + axis * 4, character['target'][axis])
            self.write_i(self.actor + 0x274 + axis * 4, character['previous_position'][axis])
        bits = struct.unpack('<I', struct.pack('<f', character['speed_multiplier']))[0]
        self.protect(self.actor + 0x26c, bits)

    def state(self):
        """读取原消费者写回的数据，浮点值返回原位模式。"""
        speed = self.call(0x438b60, [], receiver=self.actor + 0x26c, floating=True)
        self.packet = bytearray()
        self.write_i(self.actor + 0x284, 0)
        self.call(0x4b2110, [], receiver=self.actor)
        network_speed = struct.unpack_from('<H', self.packet, 5)[0]
        return dict(position_bits=list(struct.unpack('<2I', self.cpu.mem_read(self.vector, 8))),
                    velocity_bits=list(struct.unpack('<2I', self.cpu.mem_read(self.vector + 12, 8))),
                    directions=[DIRECTIONS[self.read_i(self.actor + field)] for field in (0x25c, 0x260)],
                    target=[self.read_i(self.actor + field) for field in (0x264, 0x268)],
                    speed_bits=struct.unpack('<I', struct.pack('<f', speed))[0], network_speed=network_speed, position_body=list(self.packet))

    def velocity(self, case):
        """执行原 4B6FF0 的速度生产完整指令块，包括斜向基础、截断和有符号方向。"""
        character = dict(axes=[dict(position=0, velocity=0, acceleration=0, acceleration_remaining_ms=-1) for _ in range(2)],
                         directions=case['directions'], target=[0, 0], previous_position=[0, 0], speed_multiplier=case['multiplier'])
        self.setup(character)
        frame = 0x200e000
        self.write_i(frame - 0x14, DIRECTIONS.index(case['directions'][0]))
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        self.cpu.reg_write(UC_X86_REG_EDI, DIRECTIONS.index(case['directions'][1]))
        self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x400)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.cpu.emu_start(0x4b7625, 0x4b7730, count=100000)
        return self.state()['velocity_bits']

    def receive(self, case):
        """完整执行原 4B1170 → 4B1F70 → 4B1200 → 4B1CC0 链。"""
        self.setup(case['character'])
        self.call(0x4b1170, [*case['position'], case['direction'], case['speed']], receiver=self.actor)
        state = self.state()
        self.write_i(self.actor_table + 0x1b8, self.code + 0x2300)
        self.call(0x4b1170, [*case['position'], case['direction'], case['speed']], receiver=self.actor)
        self.write_i(self.actor_table + 0x1b8, 0x4b1f70)
        return dict(state=state, decoded=self.decoded)

    def target(self, case):
        """完整执行原目标追赶和越界校正入口。"""
        self.setup(case['character'])
        self.call(0x4b1cc0, [], receiver=self.actor)
        return self.state()

    def map(self, source):
        """为原 4B3B20 装入场景和 MAP 虚拟区域；普通图块不参与本入口。"""
        if source is None:
            self.write_i(self.actor + 0xd4, 0)
            return
        self.write_i(self.actor + 0xd4, 0x20b0000)
        self.write_i(0x20b0114, 0x20b1000)
        self.write_i(0x20b1040, 0x20b2000)
        rectangles = source['virtual_movable_area']
        self.write_i(0x20b2164, 0x20b3000 if rectangles else 0)
        self.write_i(0x20b2168, 0x20b3000 + len(rectangles) * 16 if rectangles else 0)
        for index, rectangle in enumerate(rectangles):
            self.cpu.mem_write(0x20b3000 + index * 16, struct.pack('<4i', *rectangle))

    def passable(self, case):
        """执行原城镇点通行，包括无地图和空区域的不同分支。"""
        self.map(case['map'])
        return bool(self.call(0x4b3b20, [*case['point'], 0], receiver=self.actor) & 0xff)

    def physics(self, case):
        """原逐轴积分直接调用原城镇点通行，组合后比较位置、速度和轴状态。"""
        self.setup(case['character'])
        self.map(case['map'])
        states = [self.call(0x520b50, [axis, case['elapsed_ms']], receiver=self.motion) for axis in (0, 1)]
        return dict(state=self.state(), axis_states=states)
