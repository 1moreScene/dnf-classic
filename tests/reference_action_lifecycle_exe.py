"""执行原 4CBD70 的状态 6/7/8 分支及原 4CD1E0、4FC5B0，共享原保护整数池。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_FPCW
from reference_action_control_exe import OriginalActionControl
from test_character_action_control import fixture

DIRECTIONS = ['Left', 'Right', 'Up', 'Down', 'Stopped']


class OriginalActionLifecycle(OriginalActionControl):
    """职业帧与已求值属性作为虚接口上下文，实际分支、参数和排队门限执行原指令。"""
    def __init__(self):
        """装入实际完成链，替换外部帧定位和朝向接口以记录有序调用。"""
        super().__init__()
        getters = [(0x100, 0xd8), (0x3a4, 0x4004), (0x4e0, 0x4008), (0x4e4, 0x400c), (0x110, 0x4010), (0xcc, 0x4014)]
        for index, (slot, offset) in enumerate(getters):
            address = self.code + 0x2800 + index * 0x30
            self.cpu.mem_write(address, b'\x8b\x81' + struct.pack('<I', offset) + b'\xc3')
            self.write_i(self.actor_table + slot, address)
        for index, (slot, effect) in enumerate([(0xc8, 'SetFacing'), (0xc4, 'SetMotionFacing')]):
            address = self.code + 0x2a00 + index * 0x30
            self.cpu.mem_write(address, b'\xc2\x04\x00')
            self.write_i(self.actor_table + slot, address)
            self.cpu.hook_add(UC_HOOK_CODE, self.effect, effect, begin=address, end=address)
        for address, name in [(0x4c9620, 'SeekBodyFrame'), (0xae45e0, 'SeekCompoundFrame')]:
            self.cpu.mem_write(address, b'\xc2\x04\x00')
            self.cpu.hook_add(UC_HOOK_CODE, self.effect, name, begin=address, end=address)
        self.cpu.mem_write(0x4cd340, b'\xa1' + struct.pack('<I', self.actor + 0x4020) + b'\xc3')
        self.write_i(self.actor_table + 0x490, 0x4cd1e0)
        self.cpu.mem_write(self.code+0x2b00,b'\x31\xc0\xc3')
        self.write_i(self.actor_table+0x3bc,self.code+0x2b00)

    def effect(self, cpu, address, size, name):
        """记录真实有序调用及实参，不在 Python 决定应否转向或跳帧。"""
        value = self.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4)
        self.effects.append({name: DIRECTIONS[value] if name.startswith('Set') else value})

    def process_lifecycle(self, case):
        """从各状态分支入口执行至公共分支结束，队列拒绝和死亡保护仍由原辅助函数执行。"""
        setup = fixture()
        setup['control']['state'] = 255
        setup['queue'] = case['queue']
        super().process(setup)
        source = case['lifecycle']
        self.write_i(0x20c7060, int(source['controlling']))
        for offset, value in [(0x203c, source['jump_phase']), (0x20a8, source['jump_mode']),
                              (0x20b0, source['jump_end_ms']), (0x2044, source['jump_attack_count']), (0x20b8, source['air_turn_lock'])]:
            self.protect(self.actor + offset, value)
        self.write_i(self.actor + 0x4008, source['jump_start_frame'])
        self.write_i(self.actor + 0x400c, source['jump_fall_frame'])
        self.write_i(self.actor + 0x4010, self.actor if source['compound_animation'] else 0)
        self.write_i(self.actor + 0x4014, DIRECTIONS.index(source['facing']))
        self.write_i(self.actor + 0x4020, source['jump_power'])
        self.write_i(0x20c7020, source['now_ms'])
        animation = source['animation']
        pointer = 0x20b6000 if animation else 0
        self.write_i(self.actor + 0xd8, pointer)
        self.write_i(self.actor + 0x4004, pointer if animation and animation['is_jump_motion'] else 0x20b6400)
        if animation:
            self.write_i(pointer + 0xf8, animation['frame'])
            self.write_i(pointer + 0x168, 0x20 if animation['finished'] else 0)
        self.cpu.mem_write(self.obj, bytes(0x200))
        self.write_i(self.actor + 0xc8, self.obj)
        self.write_i(self.obj + 8, self.table)
        self.write_i(self.obj + 0xe4, source['vertical_motion_state'])
        self.cpu.mem_write(self.vector + 20, struct.pack('<f', source['vertical_velocity']))
        self.effects = []
        frame = 0x200e000
        self.write_i(frame - 0x10, DIRECTIONS.index(source['desired_horizontal']))
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x400)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        start = {1: 0x4cc5a7, 6: 0x4ccc8b, 7: 0x4ccf8b, 8: 0x4ccfde}[source['state']]
        self.cpu.emu_start(start, 0x4cd007, count=100000)
        state = self.read_i(self.actor + 0x484)
        pending = None
        if state != -1:
            begin, end = self.read_i(self.actor + 0x48c), self.read_i(self.actor + 0x490)
            pending = dict(state=state, arguments=[self.read_i(at) for at in range(begin, end, 4)],
                           priority=self.read_i(self.actor + 0x498), sent=bool(self.cpu.mem_read(self.actor + 0x481, 1)[0]))
        return dict(queue=dict(enabled=case['queue']['enabled'], object_flags=self.object_flags, pending=pending), effects=self.effects)
