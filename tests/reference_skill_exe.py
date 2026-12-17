"""直接执行原 CNRDSkill 数据、消耗、冷却与装备修正链，不重写公式作为期待值。"""
from __future__ import annotations
import struct
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_FPCW
from unicorn import UC_HOOK_CODE
from reference_physics_exe import OriginalPhysics

SOURCES = ['StaticData', 'LevelInfo', 'CoolTime', 'ConsumeMp', 'ConsumeItem', 'CastingTime']


class OriginalSkills(OriginalPhysics):
    """保护整数保留原双副本存储；仅将武器、技能 MP 倍率与时钟提供为受控输入。"""
    def __init__(self):
        """准备无窗口技能、所有者、23 个槽位及原保护值池。"""
        super().__init__()
        self.skill = 0x2010000
        self.actor = 0x20c0000
        self.actor_table = 0x20d0000
        self.slot_table = 0x20d1000
        self.attributes = 0x20c7000
        self.key = 0x10203040
        self.pool = (0x20e1000, 0x20e8000)
        self.write_i(0x1298bc8, 0x20e0000)
        self.write_i(0x1298bcc, self.key)
        self.write_i(0x20e0044, self.pool[0])
        self.write_i(0x20e0048, self.pool[1])
        self.cpu.mem_write(0x438b60, bytes.fromhex('d901 c3'))
        self.cpu.mem_write(0x566160, b'\xd9\x05' + struct.pack('<I', 0x20c7010) + b'\xc2\x04\x00')
        # 函数 566160 负责所有者按技能编号查表；返回率由用例提供，后续原乘法及截断照常执行。
        self.cpu.mem_write(0xbc3b90, b'\xa1' + struct.pack('<I', 0x20c7020) + b'\xc3')
        # 超等级分支先记录诊断再钳制；只屏蔽外部日志输出，不替换钳制指令。
        self.cpu.mem_write(self.code + 0xd00, b'\xc3')
        self.write_i(0x107f5ac, self.code + 0xd00)
        stubs = {
            0x44c: bytes.fromhex('8b442404 8b0485') + struct.pack('<I', 0x20c5000) + bytes.fromhex('c20400'),
            0x34: bytes.fromhex('8b8100300000 c3'),
            0x5d4: b'\xb8' + struct.pack('<I', 0x20c6000) + b'\xc3',
            0x6d4: bytes.fromhex('8b442404 d90485') + struct.pack('<I', 0x20c7030) + bytes.fromhex('c20400'),
            0x368: b'\xb8' + struct.pack('<I', self.attributes) + b'\xc2\x04\x00',
        }
        for index, (slot, code) in enumerate(stubs.items()):
            address = self.code + 0x400 + index * 0x40
            self.cpu.mem_write(address, code)
            self.write_i(self.actor_table + slot, address)
        for slot, code in ((0xfc, bytes.fromhex('8b4104 c3')), (0x138, bytes.fromhex('8b4108 c3'))):
            address = self.code + 0x800 + slot
            self.cpu.mem_write(address, code)
            self.write_i(self.slot_table + slot, address)
        self.reset()

    def reset(self):
        """清空用例对象，保留映像、原保护值读写器和共享虚接口。"""
        self.cpu.mem_write(self.skill, bytes(0x500))
        self.cpu.mem_write(self.actor, bytes(0x8000))
        self.write_i(self.actor, self.actor_table)
        self.counter = 0
        self.protected_indexes = {}
        self.cursor = 0x2070000

    def protect(self, address, value):
        """按原双副本编码创建保护整数，原 402180 自行解码并核对两份数据。"""
        if address not in self.protected_indexes:
            self.protected_indexes[address] = self.counter
            self.counter += 1
        index = self.protected_indexes[address]
        self.write_i(address, (address + index) ^ self.key)
        self.write_i(address + 4, index)
        for pool in self.pool:
            at = pool + index * 4
            self.write_i(at, at ^ self.key ^ value)

    def allocate(self, length):
        """在已映射私有内存中为原容器预留空间，不调用系统分配器。"""
        address = self.cursor
        self.cursor += (length + 15) & -16
        if self.cursor >= 0x20a0000:
            raise ValueError('native fixture capacity exceeded')
        return address

    def write_vector(self, address, records, stride, writer):
        """创建原 vector 的首尾容量指针，并让各元素使用其真实布局。"""
        start = self.allocate(max(16, len(records) * stride)) if records else 0
        self.cpu.mem_write(address, struct.pack('<4I', 0, start, start + len(records) * stride, start + len(records) * stride))
        for index, record in enumerate(records):
            writer(start + index * stride, record)

    def rules(self, address, records):
        """写入原 40 字节装备/AI 技能修正记录，字段位置来自 562220/562330。"""
        def write(at, record):
            """编码单条原修正记录，保留加法与百分比运算的整数操作码。"""
            self.write_i(at, record['job'])
            self.protect(at + 4, record['skill'])
            self.write_i(at + 12, record['index'])
            self.protect(at + 16, record['operation'])
            self.protect(at + 24, record['amount'])
            self.write_i(at + 32, SOURCES.index(record['source']))
            self.write_i(at + 36, record['mode'])
        self.write_vector(address, records, 40, write)

    def configure_owner(self, data):
        """装入原所有者 23 槽位、槽内两类修正及最后的 AI 修正容器。"""
        chain = data['chain']
        self.write_i(0x20c6000, chain['job'])
        self.write_i(0x108bdd8, 0x20c6100)
        self.protect(0x20c6118, chain['mode'])
        self.cpu.mem_write(0x20c7010, struct.pack('<f', data['skill_mp_multiplier']))
        self.cpu.mem_write(0x20c7030, struct.pack('<4f', *data['weapon_multipliers']))
        self.cpu.mem_write(self.attributes + 0x390, struct.pack('<f', data['cool_time_multiplier']))
        for index, slot in enumerate(chain['slots']):
            if not slot['equipment'] and not slot['appendage']:
                continue
            instance = self.allocate(16)
            self.write_i(instance, self.slot_table)
            self.write_i(0x20c5000 + index * 4, instance)
            for offset, key in ((4, 'equipment'), (8, 'appendage')):
                container = self.allocate(0x2c0)
                self.write_i(instance + offset, container)
                self.rules(container + 0x2ac, slot[key])
        if chain['ai'] is not None:
            self.write_i(self.actor + 0x3000, 1)
            self.write_i(self.actor + 0x3114, 0x20b0000)
            self.rules(0x20b0b88, chain['ai'])

    def call(self, address, arguments, receiver=None, floating=False):
        """直接调用原 thiscall/cdecl；浮点返回写入 f64，整数返回保留原低 32 位。"""
        end = self.stop
        if floating:
            end = self.stop + 0x40
            self.cpu.mem_write(end, b'\xdd\x1d' + struct.pack('<I', 0x2021100) + b'\xf4')
        stack = 0x200f000
        self.cpu.mem_write(stack, struct.pack('<' + 'I' * (len(arguments) + 1), end, *(value & 0xffffffff for value in arguments)))
        self.cpu.reg_write(UC_X86_REG_ESP, stack)
        self.cpu.reg_write(UC_X86_REG_ECX, self.skill if receiver is None else receiver)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.cpu.emu_start(address, end + 6 if floating else end, count=1000000)
        if floating:
            return struct.unpack('<d', self.cpu.mem_read(0x2021100, 8))[0]
        value = self.cpu.reg_read(UC_X86_REG_EAX)
        return value if value < 0x80000000 else value - 0x100000000

    def equipped_level(self, learned, maximum, rows, job=0, index=46):
        """原 4E2F70 全函数执行，角色虚表按编号返回测试技能，原程序自行读取和写回保护值。"""
        self.reset()
        self.write_i(0x20c6000, job)
        self.write_i(self.actor_table + 0x6a0, self.code + 0x7800)
        self.cpu.mem_write(self.code + 0x7800, bytes.fromhex('8b442404 8b0485') +
                           struct.pack('<I', 0x20c5000) + bytes.fromhex('c20400'))
        self.write_i(0x20c5000 + 4*index, self.skill)
        self.protect(self.skill + 0x314, learned)
        self.protect(self.skill + 0x31c, learned)
        self.protect(self.skill + 0x20, maximum)

        def write(at, row):
            """职业是普通整数，技能编号和调整量各占一对保护字段。"""
            self.write_i(at, row[0])
            self.protect(at+4, row[1])
            self.protect(at+12, row[2] & 0xffffffff)

        vector = self.allocate(16)
        self.write_vector(vector, rows, 20, write)
        self.call(0x4e2f70, [vector], receiver=self.actor)
        return tuple(self.call(0x402180, [], receiver=self.skill + offset) for offset in (0x314, 0x31c))

    def maintain_table(self, endpoints, maximum):
        """564DC2 调用原插值器后按单精度回写，保留小数部分。"""
        first, last = struct.unpack('<II', struct.pack('<ff', *endpoints))
        return [struct.unpack('<f', struct.pack('<f', self.call(
            0xbc7400, [first, last, index, maximum - 1], floating=True)))[0]
            for index in range(maximum)]

    def initial_and_maintain(self, level, start, maintain, weapon, owner):
        """调用原 561F90、563340，所有者与浮点读操作复用已有受控环境。"""
        self.reset()
        self.protect(self.skill + 8, 46)
        self.protect(self.skill + 0x31c, level)
        self.protect(self.skill + 0x208, weapon)
        self.write_vector(self.skill + 0x2d8, start, 8, self.protect)
        self.write_vector(self.skill + 0x190, maintain, 8,
                          lambda p, v: self.cpu.mem_write(p, struct.pack('<f', v)))
        if owner:
            self.configure_owner(owner)
        args = [self.actor if owner else 0, -1]
        return self.call(0x561f90, args), self.call(0x563340, args, floating=True)

    def level_table(self, case):
        """执行原 BC7400 和原 CRT 截断，不用 Python 实现插值公式。"""
        first, last = (struct.unpack('<I', struct.pack('<f', v))[0] for v in case['range'])
        result = []
        store = self.stop + 0x60
        self.cpu.mem_write(store, bytes.fromhex('e8') + struct.pack('<i', 0xc5c294 - (store + 5)) + b'\xf4')
        for level in range(1, case['maximum'] + 1):
            self.call(0xbc7400, [first, last, level - 1, case['maximum'] - 1], floating=True)
            # ST0 已写出；重新读取原结果后执行原转换器，保留最终整数返回。
            code = self.stop + 0x80
            self.cpu.mem_write(code, b'\xdd\x05' + struct.pack('<I', 0x2021100) + b'\xe8' + struct.pack('<i', 0xc5c294 - (code + 11)) + b'\xf4')
            self.cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
            self.cpu.emu_start(code, code + 11, count=1000)
            value = self.cpu.reg_read(UC_X86_REG_EAX)
            result.append(value if value < 0x80000000 else value - 0x100000000)
        return result

    def limit_counts(self, case):
        """执行原不钳制的 4F3340，仅让原本有效的表索引进入原机器码。"""
        self.reset()
        self.protect(self.skill + 0x31c, case['level'])
        self.write_vector(self.skill + 0x1b8, case['data']['limit_count'], 8, self.protect)
        return [self.call(0x4f3340, [self.actor, level]) for level in case['reads']]

    def modify(self, case):
        """完整执行原 562450 的槽位顺序及原两个记录消费者。"""
        self.reset()
        self.configure_owner(dict(chain=case['chain'], skill_mp_multiplier=1, weapon_multipliers=[1] * 4, cool_time_multiplier=1))
        return self.call(0x562450, [self.actor, case['value'], case['index'], SOURCES.index(case['source']), case['skill']])

    def skill_case(self, case):
        """执行各原公共技能入口并读取其实际结果，未使用 Rust 结果填充期待值。"""
        self.reset()
        data = case['data']
        for field, value in ((8, case['index']), (0x31c, case['level']), (0x208, ['None', 'Physical', 'Magical'].index(data['weapon_effect_type'])),
                             (0x3c8, int(case['command_advantage'])), (0x304, data['command_cool_time_reduction']), (0x30c, data['command_mp_reduction']), (0x378, 0), (0x380, 0)):
            self.protect(self.skill + field, value)
        for field, values in ((0x180, data['consume_mp']), (0x1e0, data['cool_time']), (0x22c, data['static_data'])):
            self.write_vector(self.skill + field, values, 8, self.protect)
        def column(at, values):
            """按原列向量结构存放每个技能参数列。"""
            self.write_vector(at, values, 8, self.protect)
        self.write_vector(self.skill + 0x23c, data['level_info'], 16, column)
        def item(at, value):
            """按原三保护整数布局存放物品编号及两个端点。"""
            for offset, key in ((0, 'item'), (8, 'first_level_amount'), (16, 'maximum_level_amount')):
                self.protect(at + offset, value[key])
        self.write_vector(self.skill + 0x210, data['consume_items'], 24, item)
        owner = case['owner']
        pointer = 0
        if owner is not None:
            self.configure_owner(owner)
            pointer = self.actor
        reads = []
        for index, level in case['reads']:
            reads.append(dict(static=self.call(0x562570, [index, pointer]), level=self.call(0x562690, [index, level, pointer, -1, -1, 13, 0, 0])))
        mp = self.call(0x5631f0, [pointer, -1])
        cool = self.call(0x563460, [pointer, -1])
        vector = 0x20b8000
        storage = vector + 0x100
        self.cpu.mem_write(vector, struct.pack('<4I', 0, storage, storage, storage + 0x1000))
        self.write_i(self.skill + 4, pointer)
        self.call(0x5636d0, [vector, case['level'], case['consume_maximum']])
        size = (self.read_i(vector + 8) - storage) // 4
        raw_items = struct.unpack('<' + 'i' * size, self.cpu.mem_read(storage, size * 4))
        items = [list(raw_items[index:index + 2]) for index in range(0, size, 2)]
        self.write_i(0x20c7020, case['now_ms'])
        self.call(0x5613a0, [case['duration_ms']])
        duration = self.call(0x402180, [], receiver=self.skill + 0x378)
        end = self.call(0x402180, [], receiver=self.skill + 0x380)
        cooling = []
        for now in case['clocks']:
            self.write_i(0x20c7020, now)
            cooling.append(bool(self.call(0x561440, [])))
        return dict(data=reads, mp=mp, cool_time=cool, items=items, items_error=None, duration=duration, end=end, cooling=cooling)

    def start_case(self, case):
        """执行原 5635D0，包括关联技能查找、倍率、覆盖时长与同一绝对时钟写入。"""
        data = dict(case['data'], consume_items=[])
        initial = dict(index=46, level=case['level'], data=data, command_advantage=False,
                       owner=dict(skill_mp_multiplier=1, weapon_multipliers=[1] * 4,
                                  cool_time_multiplier=1, chain=dict(job=0, mode=0, slots=[dict(equipment=[], appendage=[]) for _ in range(23)], ai=None)),
                       reads=[], now_ms=0, duration_ms=0, clocks=[], consume_maximum=2)
        self.skill_case(initial)
        self.protect(self.skill + 0x20, len(data['cool_time']))
        self.write_vector(self.skill + 0x1f0, data['linked_cooltime_skills'], 8, self.protect)
        lookup = self.code + 0xc00
        self.cpu.mem_write(lookup, bytes.fromhex('8b442404 8b0485') + struct.pack('<I', 0x20b9000) + bytes.fromhex('c20400'))
        self.write_i(self.actor_table + 0x6a0, lookup)
        self.write_i(0x108c6bc, 0x20b7000)
        self.write_i(0x20b702c, 1)
        self.cpu.mem_write(0x20b9000, bytes(0x400))
        instances = {}
        for index, skill in enumerate(sorted(set(case['existing']))):
            instance = self.skill if skill == 46 else 0x20ba000 + index * 0x500
            instances[skill] = instance
            self.write_i(0x20b9000 + skill * 4, instance)
            self.protect(instance + 0x378, 0)
            self.protect(instance + 0x380, 0)
        request = case['request']
        self.write_i(0x20c7020, request['now_ms'])
        self.call(0x5635d0, [self.actor, request['level'], struct.unpack('<I', struct.pack('<f', request['multiplier']))[0],
                            -1 if request['duration_override_ms'] is None else request['duration_override_ms']])
        result = []
        for skill, instance in sorted(instances.items()):
            result.append([skill, self.call(0x402180, [], receiver=instance + 0x378), self.call(0x402180, [], receiver=instance + 0x380)])
        return dict(duration=next(record[1] for record in result if record[0] == 46), skills=result)

    def reset_case(self,case):
        """直接执行完整 561F10；原每次写入冷却时都独立读取时钟，包含自引用和重复关联。"""
        self.reset();instances={}
        self.cpu.mem_write(0x20b9000,bytes(0x400))
        for index,skill in enumerate(sorted(set(case['existing']))):
            at=self.skill if skill==46 else 0x20ba000+index*0x500;instances[skill]=at
            self.write_i(0x20b9000+skill*4,at);self.protect(at+0x378,123);self.protect(at+0x380,579)
        self.write_vector(self.skill+0x1f0,case['data']['linked_cooltime_skills'],8,self.protect)
        lookup=self.code+0xc00
        self.cpu.mem_write(lookup,bytes.fromhex('8b442404 8b0485')+struct.pack('<I',0x20b9000)+bytes.fromhex('c20400'));self.write_i(self.actor_table+0x6a0,lookup)
        calls=[]
        def clock(cpu,address,size,data):
            """只替换时间来源，每次原调用都会取下一份来源时间。"""
            cpu.reg_write(UC_X86_REG_EAX,case['clocks'][len(calls)]&0xffffffff);calls.append(address)
        hook=self.cpu.hook_add(UC_HOOK_CODE,clock,begin=0xbc3b95,end=0xbc3b95)
        try:self.call(0x561f10,[self.actor])
        finally:self.cpu.hook_del(hook)
        return dict(calls=len(calls),skills=[[index,self.call(0x402180,[],receiver=at+0x378),self.call(0x402180,[],receiver=at+0x380)] for index,at in sorted(instances.items())])
