"""执行原完整 4EE9E0；库存事务、环境与消息输出是接口边界，MP 实际写入仍用原函数。"""
from __future__ import annotations
import copy
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_attack_info_exe import OriginalAttackInfo
from reference_mp_exe import OriginalMp


class OriginalSkillUse(OriginalMp, OriginalAttackInfo):
    """原条件、顺序、保护整数、次数递增、两个报文调用与完整 MP 减少门均保持机器码。"""
    def __init__(self):
        """提供明确的外部设备、技能数值、库存和通知接口，不替换待比较的技能入口。"""
        super().__init__()
        self.use_callbacks = {}
        self.cpu.mem_write(0x4a8e70, b'\xc3')
        for index, (slot, kind, pop) in enumerate([
            (0x6a0, 'skill', 4), (0x34, 'ai', 0), (0x370, 'job', 0),
            (0x688, 'mp_fail', 0), (0x68c, 'cool_fail', 0),
        ]):
            at = self.code + 0x7000 + index * 0x40
            self.cpu.mem_write(at, b'\xc2' + struct.pack('<H', pop))
            self.write_i(self.actor_table + slot, at)
            self.use_callbacks[at] = kind
            self.cpu.hook_add(UC_HOOK_CODE, self.use_external, begin=at, end=at)
        for address, kind, pop in [
            (0x440150, 'league', 0), (0x561440, 'cooling', 0), (0x5631f0, 'cost', 8),
            (0xbc3b70, 'item_started', 0), (0x5636d0, 'requirements', 12),
            (0xb081a0, 'resolve', 4), (0x486370, 'find', 4), (0x404320, 'stack', 4),
            (0x487d50, 'consume', 8),
            (0x4db130, 'failed', 0), (0x4d9ba0, 'mp_used', 0),
            (0x4498c0, 'alert', 0), (0xb2eb90, 'message_id', 0),
            (0xa5bd20, 'message', 20), (0x483830, 'item_name', 0), (0x401cd0, 'format', 0),
            (0x404470, 'guide_stage', 0), (0xa79980, 'guide', 0),
            (0x4f41f0, 'count', 4), (0x4f5f30, 'set_count', 8),
            (0x563460, 'cool_time', 8), (0xbd3c60, 'channel_time', 0),
            (0xb3ca20, 'channel_begin', 4), (0xb3cb00, 'channel_write', 8), (0xb3db10, 'channel_send', 0),
        ]:
            self.cpu.mem_write(address, b'\xc2' + struct.pack('<H', pop))
            self.use_callbacks[address] = kind
            self.cpu.hook_add(UC_HOOK_CODE, self.use_external, begin=address, end=address)
        self.cpu.hook_add(UC_HOOK_CODE, self.mode_read, begin=0x402180, end=0x402180)
        self.cpu.mem_write(self.code + 0x7400, b'\xc2\x04\x00')
        self.write_i(self.writer_table + 0x20, self.code + 0x7400)
        self.use_callbacks[self.code + 0x7400] = 'byte'
        self.cpu.hook_add(UC_HOOK_CODE, self.use_external, begin=self.code + 0x7400, end=self.code + 0x7400)
        self.cpu.mem_write(self.code + 0x7440, b'\xc3')
        self.write_i(0x107f5ac, self.code + 0x7440)
        self.use_callbacks[self.code + 0x7440] = 'trace'
        self.cpu.hook_add(UC_HOOK_CODE, self.use_external, begin=self.code + 0x7440, end=self.code + 0x7440)
        self.event_table = 0x20b5000
        self.cpu.mem_write(self.code + 0x7480, b'\xc2\x18\x00')
        self.write_i(self.event_table + 0x1d0, self.code + 0x7480)
        self.use_callbacks[self.code + 0x7480] = 'event'
        self.cpu.hook_add(UC_HOOK_CODE, self.use_external, begin=self.code + 0x7480, end=self.code + 0x7480)
        self.cpu.mem_write(self.code + 0x74c0, bytes.fromhex('8b4104 c3'))
        self.write_i(self.event_table + 0x34, self.code + 0x74c0)

    def controlled(self, cpu, address, size, data):
        """原控制权是独立接口，本夹具也覆盖控制所有者不是当前角色的情况。"""
        self.calls.append(['controlled'])
        cpu.reg_write(UC_X86_REG_EAX, int(self.environment['controlled']))

    def mode_read(self, cpu, address, size, data):
        """记录真实全局模式读；技能 +68 的主动/被动读不计为模式访问。"""
        if cpu.reg_read(UC_X86_REG_ECX) == 0x20c6118:
            self.calls.append(['mode'])

    def external(self, cpu, address, size, data):
        """复用 MP 环境与报文接口；本函数不决定技能入口的允许结果。"""
        kind = self.callbacks[address]
        stack = cpu.reg_read(UC_X86_REG_ESP)
        receiver = cpu.reg_read(UC_X86_REG_ECX)
        value = 0
        if kind == 'timer_active':
            if receiver != self.actor + 0x21a0: raise ValueError('unexpected MP timer')
            self.calls.append(['timer_active']); value = self.environment['mp_timer_active']
        elif kind == 'clock':
            if receiver == self.actor + 0x21a0:
                self.calls.append(['timer_elapsed']); value = self.environment['mp_timer_elapsed']
            elif receiver == self.actor + 0x30a0:
                self.calls.append(['item_elapsed']); value = self.environment['item_timer_elapsed']
            else: raise ValueError('unexpected skill-use clock')
        elif kind in ('network_id', 'object_id'): value = 123 if kind == 'network_id' else 456
        elif kind == 'begin':
            if [self.read_i(stack + at) for at in (4, 8)] != [25, 2]: raise ValueError('skill-use P2P prefix')
            self.packet_identifiers = []; self.packet_bytes = []
        elif kind == 'identifier': self.packet_identifiers.append(self.read_i(stack + 4))
        elif kind == 'mp_value': self.packet_mp = self.read_i(stack + 4)
        elif kind == 'send':
            if [self.read_i(stack + at) for at in (4, 8, 12, 16)] != [1, -1, self.actor, 3]: raise ValueError('skill-use P2P dispatch')
            if self.packet_identifiers != [123, 456] or len(self.packet_bytes) != 3: raise ValueError('skill-use body')
            self.calls.append(['peer', dict(skill=self.packet_bytes[0], level=self.packet_bytes[1], remaining_mp=self.packet_mp, run_skill_hooks=bool(self.packet_bytes[2]))])
        else: return super().external(cpu, address, size, data)
        cpu.reg_write(UC_X86_REG_EAX, int(value) & 0xffffffff)

    def use_external(self, cpu, address, size, data):
        """记录原边界调用，并提供按用例给出的库存、时钟和消费结果。"""
        kind = self.use_callbacks[address]; stack = cpu.reg_read(UC_X86_REG_ESP)
        receiver = cpu.reg_read(UC_X86_REG_ECX); env = self.environment; value = 0
        argument = lambda index: self.read_i(stack + 4 + index * 4)
        if kind == 'skill': value = self.skill if self.source['skill'] is not None else 0
        elif kind in ('ai', 'league', 'job', 'cooling', 'item_started', 'channel_time', 'guide_stage'):
            self.calls.append([kind]); value = env['item_timer_started' if kind == 'item_started' else kind]
            if kind == 'guide_stage': self.write_i(0x20b7274, value); value = 0x20b7000
        elif kind in ('cost', 'cool_time'):
            key = 'costs' if kind == 'cost' else 'cool_times'
            at = self.cost_index if kind == 'cost' else self.cool_index
            value = env[key][min(at, len(env[key]) - 1)]
            if kind == 'cost': self.cost_index += 1
            else: self.cool_index += 1
            self.calls.append([kind, value])
        elif kind == 'requirements':
            self.calls.append(['requirements']); vector = argument(0)
            self.write_vector(vector, env['requirements'], 8, lambda at, row: self.cpu.mem_write(at, struct.pack('<2i', *row)))
        elif kind == 'resolve': value = argument(0); self.calls.append(['resolve', value])
        elif kind == 'find':
            self.missing_item = argument(0); self.calls.append(['find', self.missing_item])
            item = env['inventory'].get(str(self.missing_item)); value = -1 if item is None else item['slot']
            if item is not None: self.last_stack = item
        elif kind == 'stack':
            value = 0x20b6000; self.write_i(value, self.event_table); self.write_i(value + 4, self.last_stack['quantity'])
        elif kind == 'consume':
            vector = argument(0); start = self.read_i(vector + 4); end = self.read_i(vector + 8)
            if argument(1) != 2: raise ValueError('skill item transaction kind')
            rows = [list(struct.unpack('<iI', self.cpu.mem_read(at, 8))) for at in range(start, end, 8)]
            self.calls.append(['consume', rows]); value = env['transaction']
        elif kind in ('mp_fail', 'cool_fail', 'failed', 'alert', 'guide'): self.calls.append([kind])
        elif kind == 'mp_used': self.calls.append(['mp_used', argument(0)])
        elif kind == 'message_id':
            self.message = {0xe0d:'LimitCount', 0x355:'CoolTime', 0x356:'Mp', 0x357:dict(MissingItem=self.missing_item), 0xe0c:'InventoryTransaction'}[argument(0)]
        elif kind == 'message': self.calls.append(['message', self.message])
        elif kind in ('item_name', 'format'): pass
        elif kind == 'count': value = self.use_counts.get(argument(0), 0)
        elif kind == 'set_count': self.use_counts[argument(0)] = argument(1)
        elif kind == 'event':
            slot = self.event_slots[receiver]; vector = argument(5); start = self.read_i(vector + 4)
            if [argument(i) for i in range(5)] != [3, 0, 0, 0, 0]: raise ValueError('skill event arguments')
            row = list(struct.unpack('<2i', self.cpu.mem_read(start, 8))); self.calls.append(['event', slot, *row])
            old = self.call_from_hook_mp(); self.protect(self.actor + 0x1aec, old + env['event_mp_delta'])
        elif kind == 'byte': self.packet_bytes.append(argument(0) & 255)
        elif kind == 'channel_begin':
            if argument(0) != 0x29: raise ValueError('skill channel prefix')
            self.channel_fields = []
        elif kind == 'channel_write': self.channel_fields.append(int.from_bytes(self.cpu.mem_read(argument(0), argument(1)), 'little'))
        elif kind == 'channel_send': self.calls.append(['channel', *self.channel_fields])
        elif kind == 'trace':
            if argument(0) != 0xd299b0: raise ValueError('unexpected native diagnostic, fixture is incomplete')
            self.calls.append(['trace', argument(1), argument(2)])
        else: raise ValueError('unknown original skill consumer')
        cpu.reg_write(UC_X86_REG_EAX, int(value) & 0xffffffff)

    def call_from_hook_mp(self):
        """回调不能嵌套执行 CPU；仅读取原双副本 MP 池，不改变任何原流程。"""
        index = self.read_i(self.actor + 0x1af0); at = self.pool[0] + index * 4
        value = (self.read_i(at) ^ at ^ self.key) & 0xffffffff
        return value if value < 0x80000000 else value - 0x100000000

    def run_use(self, case):
        """装入对象和技能，然后从原入口运行至原返回，最后读取实际保护存储。"""
        self.reset(); self.source = case; self.environment = copy.deepcopy(case['environment'])
        self.use_counts = {int(key): value for key, value in case['state']['use_counts'].items()}
        self.calls = []; self.cost_index = 0; self.cool_index = 0; self.missing_item = 0
        state = case['state']; skill = case['skill']
        self.write_i(self.actor + 0x184, state['pause_kind']); self.write_i(self.actor + 0x2fe0, 0x20b4000 if state['has_inventory'] else 0)
        self.cpu.mem_write(self.actor + 0x3094, bytes([state['skill_hooks_active']]))
        for offset, key in ((0x2a54,'counted_skill_uses'), (0x2a58,'skill_use_mark'), (0x2a5c,'skill_use_followup_count')): self.write_i(self.actor + offset, state[key])
        for offset, key in ((0x1aec,'value'), (0x1e80,'synchronization_started_ms'), (0x21c8,'decrease_block_limit_ms')): self.protect(self.actor + offset, state['mp'][key])
        self.protect(self.actor + 0x30c8, state['item_decrease_block_limit_ms'])
        if skill is not None:
            data = skill['data']
            for offset, value in [(8,case['index']), (0x20,len(data['consume_mp'])), (0x31c,skill['level']), (0x3c8,skill['command_advantage']),
                                  (0x1c8,data.get('auto_limit_count_reduce',1)), (0x2fc,data.get('league_ban',0)), (0x68,int(data.get('skill_type','Active')=='Passive'))]: self.protect(self.skill + offset, int(value))
            self.write_vector(self.skill + 0x1b8, data.get('limit_count',[]), 8, self.protect)
        self.write_i(0x10dc134, self.actor if self.environment['local'] else 0)
        self.write_i(0x108bdd8, 0x20c6100); self.protect(0x20c6118, self.environment['mode'])
        self.write_i(0x20c6130,0x20c6200); self.write_i(0x20c6228,self.environment['submode'])
        self.event_slots = {}
        for slot in self.environment['event_slots']:
            at = 0x20b8000 + slot * 16; self.event_slots[at] = slot
            self.write_i(at, self.event_table); self.write_i(self.actor + 0x1db0 + slot * 4, at)
        options = case['options']
        result = self.call(0x4ee9e0, [case['index'], options['show_alerts'], options['consume_mp'], options['consume_items']], receiver=self.actor)
        actual = copy.deepcopy(state)
        for offset, key in ((0x2a54,'counted_skill_uses'), (0x2a58,'skill_use_mark'), (0x2a5c,'skill_use_followup_count')): actual[key] = self.read_i(self.actor + offset)
        for offset, key in ((0x1aec,'value'), (0x1e80,'synchronization_started_ms'), (0x21c8,'decrease_block_limit_ms')): actual['mp'][key] = self.call(0x402180, [], receiver=self.actor + offset)
        actual['use_counts'] = {str(key):value for key,value in self.use_counts.items()}
        return dict(accepted=bool(result & 255), state=actual, calls=self.calls)
