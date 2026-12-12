"""直接执行原 522130、522C00、5221C0 和 521A60，保留原保护标记和真实物理记录。"""
from __future__ import annotations
import copy
import struct
from reference_skill_exe import OriginalSkills


class OriginalPhysicsControl(OriginalSkills):
    """仅提供原所有者和物理向量存储接口，不重写控制门、比较、同步与时间公式。"""
    def __init__(self):
        """内外两种向量记录共用实际布局，速度虚接口访问当前接收记录。"""
        super().__init__(); self.physics = 0x20b0000; self.physics_vector = 0x20b1000; self.physics_table = 0x20b2000
        getter = bytes.fromhex('8b442404 d9848150000000 c20400')
        setter = bytes.fromhex('8b442404 8b542408 89948150000000 c20800')
        self.cpu.mem_write(self.code + 0x7800, getter); self.cpu.mem_write(self.code + 0x7840, setter)
        self.write_i(self.physics_table + 8, self.code + 0x7800); self.write_i(self.physics_table + 12, self.code + 0x7840)
        self.cpu.mem_write(self.code + 0x7880, bytes.fromhex('8bc1 c3')); self.write_i(self.actor_table + 0x16c, self.code + 0x7880)

    def configure_control(self, case):
        """构建原物理和所有者存储，供物理写入与角色移动链共用。"""
        self.reset(); self.cpu.mem_write(self.physics, bytes(0x200)); self.cpu.mem_write(self.physics_vector, bytes(0x100))
        state = case['state']; vector = self.physics_vector if case['external_vector'] else self.physics + 8
        self.write_i(self.physics, self.physics_vector if case['external_vector'] else 0); self.write_i(vector, self.physics_table)
        self.write_i(self.physics + 0x74, self.actor if state['owner_attached'] else 0)
        self.write_i(0x10dc134, self.actor if state['locally_controlled'] else 0)
        self.protect(self.physics + 0xe8, state['synchronization_needed'])
        for axis, values in enumerate(state['axes']):
            self.write_i(vector + 0x1c + axis * 4, values['acceleration']); self.write_i(vector + 0x28 + axis * 4, values['acceleration_remaining_ms'])
            self.cpu.mem_write(vector + 0x50 + axis * 4, struct.pack('<f', values['velocity']))
        self.current_vector = vector

    def snapshot_control(self, state):
        """读取原实际物理记录和同步标记，不从操作参数回填输出。"""
        vector = self.current_vector; actual = copy.deepcopy(state); bits = []
        actual['synchronization_needed'] = self.call(0x402180, [], receiver=self.physics + 0xe8)
        for axis, values in enumerate(actual['axes']):
            values['acceleration'] = self.read_i(vector + 0x1c + axis * 4); values['acceleration_remaining_ms'] = self.read_i(vector + 0x28 + axis * 4)
            raw = self.cpu.mem_read(vector + 0x50 + axis * 4, 4); bits.append(struct.unpack('<I', raw)[0]); values['velocity'] = struct.unpack('<f', raw)[0]
        return dict(state=actual, velocity_bits=bits)

    def run_control(self, case):
        """每条操作调用原函数，读取真实三轴与原 +E8 标记，不从输入推算期待值。"""
        self.configure_control(case)
        trace = []
        for operation in case['operations']:
            kind = operation['kind']; arguments = [operation['axis']]
            if kind != 'stop': arguments.append(struct.unpack('<I', struct.pack('<f', operation['value']))[0] if kind == 'velocity' else operation['value'])
            self.call({'velocity':0x522130, 'acceleration':0x522c00, 'remaining':0x5221c0, 'stop':0x521a60}[kind], arguments, receiver=self.physics)
            trace.append(self.snapshot_control(case['state']))
        return trace
