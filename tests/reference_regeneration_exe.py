"""隔离执行完整原 4DA920 → 4BCA10，只提供场景、时钟、属性及 HP/MP 请求边界。"""
from __future__ import annotations

import struct
from pathlib import Path
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills
from exe_disasm import load_pe


class OriginalRegeneration(OriginalSkills):
    """恢复率 getter、双副本浮点加减和 CRT 截断均执行固定版本的原指令。"""

    def __init__(self):
        """恢复原保护浮点 getter，外部请求只记录调用，不重写恢复运算。"""
        super().__init__()
        raw, _, _, offset = load_pe(Path(__file__).resolve().parents[1] / 'raw-exe/DNF.exe')
        self.cpu.mem_write(0x438b60, raw[offset(0x438b60):offset(0x438b60)+16])
        self.callbacks = {}
        for address, kind in [(0x43fbb0, 'pvp'), (0xbc3b90, 'clock')]:
            self.cpu.mem_write(address, b'\xc3')
            self.callbacks[address] = kind
            self.cpu.hook_add(UC_HOOK_CODE, self.external, begin=address, end=address)
        for index, (slot, kind, pop) in enumerate([
            (0x34, 'ai', 0), (0x368, 'attributes', 4),
            (0x40c, 'hp_request', 12), (0x414, 'mp_request', 8),
        ]):
            address = self.code + 0x7000 + index * 0x40
            self.cpu.mem_write(address, b'\xc2' + struct.pack('<H', pop))
            self.write_i(self.actor_table + slot, address)
            self.callbacks[address] = kind
            self.cpu.hook_add(UC_HOOK_CODE, self.external, begin=address, end=address)
        self.write_i(self.actor_table + 0x384, 0x7a68b0)
        self.cpu.mem_write(0x44abc0, b'\xdd\x05' + struct.pack('<I', self.code+0x7800) + b'\xc3')
        self.cpu.hook_add(UC_HOOK_CODE, self.scale, begin=0x44abc0, end=0x44abc0)

    def scale(self, cpu, address, size, data):
        """提供原场景缩放返回值，检查类别二和对象身份，后续原乘法照常运行。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        if [self.read_i(stack+at) for at in (4, 8)] != [self.actor, 2]:
            raise ValueError('unexpected HP regeneration scale arguments')
        self.calls.append(['scale'])

    def external(self, cpu, address, size, data):
        """只处理明确的外部环境，保留两次恢复时钟读取及 HP 后再读 MP 的顺序。"""
        kind = self.callbacks[address]
        receiver = cpu.reg_read(UC_X86_REG_ECX)
        stack = cpu.reg_read(UC_X86_REG_ESP)
        env = self.environment
        value = 0
        if kind == 'pvp':
            self.calls.append(['pvp']); value = env['pvp']
        elif kind == 'ai':
            self.calls.append(['ai']); value = env['ai']
        elif kind == 'clock':
            if receiver == self.actor+0x80:
                self.calls.append(['recovery_clock'])
                value = env['recovery_ms'][min(self.clock_index, len(env['recovery_ms'])-1)]
                self.clock_index += 1
            elif receiver == self.code+0x794c:
                self.calls.append(['match_clock']); value = env['match_ms']
            else:
                raise ValueError(f'unexpected regeneration clock {receiver:x}')
        elif kind == 'attributes':
            if self.read_i(stack+4) != 3:
                raise ValueError('unexpected attribute mode')
            self.calls.append(['attributes']); value = self.attributes
        elif kind in ('hp_request', 'mp_request'):
            requested = self.read_i(stack+4)
            if self.read_i(stack+8) != 0 or kind == 'hp_request' and self.read_i(stack+12) != 0:
                raise ValueError('regeneration request is not delayed')
            self.calls.append([kind, requested])
            if kind == 'hp_request' and env.get('mp_after_hp') is not None:
                self.protect(self.attributes+0x218, env['mp_after_hp'])
        else:
            raise ValueError(kind)
        cpu.reg_write(UC_X86_REG_EAX, int(value) & 0xffffffff)

    def run(self, case):
        """执行原入口后读取三个真实字段；所有期待值由原机器码产生。"""
        self.reset()
        self.environment = case['environment']
        self.calls = []
        self.clock_index = 0
        self.write_i(0x108bdd8, self.code+0x7900)
        self.write_i(self.code+0x7948, self.code+0x7900)
        self.protect(self.code+0x7918, self.environment['mode'])
        self.cpu.mem_write(self.code+0x7800, struct.pack('<d', self.environment['scale']))
        state = case['state']
        self.protect(self.actor+0x1e60, state['previous_ms'])
        for field, value in [(0x1e70, state['hp_fraction']), (0x1e68, state['mp_fraction'])]:
            self.protect(self.actor+field, struct.unpack('<I', struct.pack('<f', value))[0])
        for field, value in [(0x1ae4, case['hp']), (0x1aec, case['mp'])]:
            self.protect(self.actor+field, value)
        for field, key in [(0x208, 'hp_rate'), (0x218, 'mp_rate')]:
            self.protect(self.attributes+field, self.environment[key]['base'])
            bits = struct.unpack('<I', struct.pack('<f', self.environment[key]['multiplier']))[0]
            self.protect(self.attributes+field+8, bits)
        self.call(0x4da920, [], receiver=self.actor)
        return dict(
            previous_ms=self.call(0x402180, [], receiver=self.actor+0x1e60),
            hp_bits=struct.unpack('<I', struct.pack('<f', self.call(0x438b60, [], receiver=self.actor+0x1e70, floating=True)))[0],
            mp_bits=struct.unpack('<I', struct.pack('<f', self.call(0x438b60, [], receiver=self.actor+0x1e68, floating=True)))[0],
            calls=self.calls,
        )


class OriginalRegenerationClock(OriginalSkills):
    """原 BC3BF0/BC3B90/BC3DC0/BC3E40 活动时钟，仅用外部数据替换 BD05E0 时钟源。"""

    def __init__(self):
        """恢复原计时器查询，所有保护值、偏移和暂停位仍由原机器码操作。"""
        super().__init__()
        raw, _, _, offset = load_pe(Path(__file__).resolve().parents[1] / 'raw-exe/DNF.exe')
        self.cpu.mem_write(0xbc3b90, raw[offset(0xbc3b90):offset(0xbc3bf0)])
        self.clock_data = self.code+0x7a00
        self.cpu.mem_write(0xbd05e0, bytes.fromhex('8b442404 8b0485')+struct.pack('<I', self.clock_data)+b'\xc3')

    def run(self, case):
        """按已核实的 4A7960 完全暂停边界调用原计时器，不用 Python 累计已用时间。"""
        self.reset()
        timer = self.actor+0x80
        for at, value in [(8, 0), (0x10, 1), (0x18, 0), (0x20, 0)]:
            self.protect(timer+at, value)
        self.write_i(self.clock_data, case['start_ms'])
        self.call(0xbc3bf0, [0, 0], receiver=timer)
        paused = False
        result = []
        for operation in case['operations']:
            self.write_i(self.clock_data, operation['now_ms'])
            if operation['pause'] is not None:
                following = operation['pause'] >= 2
                if following != paused:
                    self.call(0xbc3dc0 if following else 0xbc3e40, [], receiver=timer)
                    paused = following
            result.append(self.call(0xbc3b90, [], receiver=timer))
        return result
