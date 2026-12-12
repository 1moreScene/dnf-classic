"""保留原计时器和暂停/定位函数，仅替换时钟源与视觉帧存储。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills
from reference_physics_exe import ROOT, load_pe


class OriginalAnimationOperations(OriginalSkills):
    """独立 ANI 的原 ADABE0、ADAF80、ADB2A0、AD6F00 和原 BC3Bxx 计时器。"""
    def __init__(self):
        """恢复原计时器读取；BD05E0 的全局时钟来源按用例提供，偏移和重启仍由原代码完成。"""
        super().__init__()
        self.animation = 0x2070000
        self.frames = 0x2080000
        self.clock_data = 0x20d3000
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        self.cpu.mem_write(0xbc3b90, raw[offset(0xbc3b90):offset(0xbc3bf0)])
        self.cpu.mem_write(0xbd05e0, bytes.fromhex('8b442404 8b0485') + struct.pack('<I', self.clock_data) + b'\xc3')
        self.cpu.mem_write(0xae0aa0, b'\xc3')
        self.cpu.mem_write(0x6b3110, b'\xc2\x04\x00')
        self.write_i(0x1164310, 0)
        self.cpu.hook_add(UC_HOOK_CODE, self.record_frame, begin=0x6b3110, end=0x6b3110)

    def record_frame(self, cpu, address, size, data):
        """记录实际原视觉复制调用，并复制后续标志消费者用到的帧标志字段。"""
        frame_address = self.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4)
        self.entered.append((frame_address - self.frames) // 0x8c)
        self.cpu.mem_write(self.animation + 0xe2, bytes(self.cpu.mem_read(frame_address + 0x76, 4)))

    def replay_operations(self, case):
        """依次调用原操作并读取真实状态，暂停时不由 Python 修改其动画时钟。"""
        self.reset()
        self.cpu.mem_write(self.animation, bytes(0x200))
        data = bytearray(0x8c * len(case['clip']['frames']))
        for index, frame in enumerate(case['clip']['frames']):
            at = index * 0x8c
            encoded_delay = self.frames + at + 0x2c + frame['delay_ms']
            struct.pack_into('<I', data, at + 0x2c, encoded_delay & 0xffffffff)
            struct.pack_into('<hhxxi', data, at + 0x76, -1 if frame['flag'] is None else frame['flag'],
                             -1 if frame['loop_target'] is None else frame['loop_target'], frame['loop_repetitions'])
        self.cpu.mem_write(self.frames, bytes(data))
        self.write_i(self.animation + 0x60, self.frames)
        self.write_i(self.animation + 0x64, self.frames + len(data))
        self.write_i(self.animation + 0x134, 0x20d4000)
        self.write_i(0x20d4000, 0x20d4000)
        for field in (0x58, 0xf8, 0x16c, 0x160):
            self.write_i(self.animation + field, -1)
        self.cpu.mem_write(self.animation + 0xec, b'\xff')
        self.cpu.mem_write(self.animation + 0xe2, b'\xff\xff\xff\xff')
        self.cpu.mem_write(self.animation + 0x104, struct.pack('<f', case['speed'] or 1))
        self.write_i(self.animation + 0x168, 2 if case['clip']['looping'] else 0)
        for field, value in ((0x28, 0), (0x30, 1), (0x38, 0), (0x40, 0), (0x48, 0)):
            self.protect(self.animation + field, value)
        self.cpu.mem_write(self.clock_data, bytes(16))
        self.call(0xad5c10, [], receiver=self.animation)
        offsets = [self.call(0xad6f00, [index], receiver=self.animation) for index in case['frame_times']]
        states = []
        for operation in case['operations']:
            self.entered = []
            self.cpu.mem_write(self.clock_data, struct.pack('<4i', *([operation['now_ms']] * 4)))
            kind = operation['kind']
            if kind == 'advance':
                self.call(0xadabe0, [], receiver=self.animation)
            elif kind == 'change_speed':
                bits = struct.unpack('<I', struct.pack('<f', operation['speed']))[0]
                self.call(0xade170, [bits], receiver=self.animation)
            elif kind == 'pause':
                self.call(0xadaf80, [int(operation['paused'])], receiver=self.animation)
            elif kind == 'restart':
                self.call(0xad9bc0,[1],receiver=self.animation)
                self.call(0xad5c10,[],receiver=self.animation)
            elif kind == 'reset_only':
                self.call(0xad9bc0,[1],receiver=self.animation)
            else:
                elapsed = operation.get('elapsed_ms')
                if kind == 'seek_frame':
                    elapsed = self.call(0xad6f00, [operation['frame']], receiver=self.animation)
                self.call(0xadb2a0, [elapsed], receiver=self.animation)
            frame = self.read_i(self.animation + 0xf8)
            states.append(dict(speed_bits=struct.unpack('<I', self.cpu.mem_read(self.animation + 0x104, 4))[0],
                               frame=None if frame < 0 else frame, finished=bool(self.read_i(self.animation + 0x168) & 0x20),
                               loop_remaining=self.read_i(self.animation + 0x16c), start=self.read_i(self.animation + 0xfc),
                               end=self.read_i(self.animation + 0x100), entered=list(self.entered)))
        return dict(offsets=offsets, states=states)
