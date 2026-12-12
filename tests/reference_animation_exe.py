"""直接执行原 ADA970、ADA280 与 AD8630，替换的仅是未参与时间运算的帧视觉复制。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_FPCW
from reference_physics_exe import OriginalPhysics


class OriginalAnimation(OriginalPhysics):
    """在真实帧记录布局上推进原时间轴；无窗口、磁盘或音频设备调用。"""
    def __init__(self):
        """只替换视觉帧属性释放和复制，实际选帧、循环、速度和结束判断均为原指令。"""
        super().__init__()
        self.animation = 0x2070000
        self.frames = 0x2080000
        self.cpu.mem_write(0xae0aa0, b'\xc3')
        self.cpu.mem_write(0x6b3110, b'\xc2\x04\x00')
        self.write_i(0x1164310, 0)
        self.cpu.hook_add(UC_HOOK_CODE, self.record_frame, begin=0x6b3110, end=0x6b3110)

    def record_frame(self, cpu, address, size, data):
        """记录原实际视觉帧复制入口，而不是把每次选同帧请求也算作进入帧。"""
        frame_address = self.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4)
        self.entered.append((frame_address - self.frames) // 0x8c)

    def replay(self, case):
        """按序写入原动画时钟，再运行原检查函数并读取其真实状态字段。"""
        self.cpu.mem_write(self.animation, bytes(0x200))
        frame_data = bytearray(0x8c * len(case['clip']['frames']))
        for index, frame in enumerate(case['clip']['frames']):
            base = index * 0x8c
            address = self.frames + base + 0x2c
            struct.pack_into('<I', frame_data, base + 0x2c, (address + frame['delay_ms']) & 0xffffffff)
            struct.pack_into('<hxxi', frame_data, base + 0x78,
                             frame['loop_target'] if frame['loop_target'] is not None else -1,
                             frame['loop_repetitions'])
        self.cpu.mem_write(self.frames, bytes(frame_data))
        self.write_i(self.animation + 0x60, self.frames)
        self.write_i(self.animation + 0x64, self.frames + len(frame_data))
        for offset in (0x58, 0xf8, 0x16c):
            self.write_i(self.animation + offset, -1)
        self.cpu.mem_write(self.animation + 0xec, b'\xff')
        self.cpu.mem_write(self.animation + 0x104, struct.pack('<f', case['speed'] or 1))
        self.write_i(self.animation + 0x168, 2 if case['clip']['looping'] else 0)
        states = []
        for time in case['times']:
            self.entered = []
            self.write_i(self.animation + 0x54, time)
            stack = 0x200f000
            self.write_i(stack, self.stop)
            self.cpu.reg_write(UC_X86_REG_ESP, stack)
            self.cpu.reg_write(UC_X86_REG_ECX, self.animation)
            # 原 CRT __setdefaultprecision(C65614) 选择 53 位有效精度。
            self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
            self.cpu.emu_start(0xada970, self.stop, count=100000)
            frame = self.read_i(self.animation + 0xf8)
            states.append(dict(frame=frame if frame >= 0 else None,
                               finished=bool(self.read_i(self.animation + 0x168) & 0x20),
                               loop_remaining=self.read_i(self.animation + 0x16c),
                               start=self.read_i(self.animation + 0xfc), end=self.read_i(self.animation + 0x100), entered=self.entered))
        return states
