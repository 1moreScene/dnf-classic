"""在 Citris-60 映像内执行 ACT 编译器，检查未知标签、组提交与读取边界。"""
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_passive_action import PassiveActionMachine


class ActionCompiler(PassiveActionMachine):
    """保留原版字符串比较、指令分支与提交顺序，隔离令牌来源和容器的动态分配。"""

    def compile(self, *tokens):
        """提供已切分的标签与整数，返回原版依次提交的组类型和指令。"""
        inputs = iter(tokens)
        records, groups, params, choices = [], [], [], []
        target = self.obj + 0x25000
        cursor = target + 0x1000

        def tag(dest):
            """向原版字符串对象提供下一条标签，跳过无消费者读取的普通参数。"""
            value = next((v for v in inputs if isinstance(v, str)), '')
            return string(dest, value)

        def string(dest, value):
            """写入当前标签，不额外跳过或消耗令牌。"""
            nonlocal cursor
            self.cpu.mem_write(cursor, (value + '\0').encode('utf-16-le'))
            self.write(dest+4, cursor, 0, 0, 0, len(value), max(len(value), 8))
            cursor += 2 * (len(value) + 1)
            return int(bool(value))

        def intercept(cpu, pc, size, data):
            """在读取或写入容器时保存内容，原调用方负责选择指令和结束位置。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            this = cpu.reg_read(UC_X86_REG_ECX)
            arg = self.read(sp + 4)
            result = 0
            if pc == 0x89adb0:
                result = tag(arg)
            elif pc == 0x89b170:
                # 89B271…89B2D6 同时返回是否标签和读取成功，非整数也会推进输入。
                value = next(inputs)
                cpu.mem_write(arg, bytes([isinstance(value, str)]))
                cpu.mem_write(self.read(sp + 12), b'\x01')
                if isinstance(value, str):
                    string(self.read(sp + 8), value)
                else:
                    result = value
            elif pc == 0x899580:
                result = next(inputs)
                if self.read(sp) == 0xaf3fb9:
                    # 8995B6/8995F4 把是否仍有整数写回调用方，AF3FB4 以此结束随机列表。
                    cpu.mem_write(arg, bytes([isinstance(result, int)]))
                    if isinstance(result, str):
                        assert result == '[/RANDOM SELECT]'
                        result = 0
                assert isinstance(result, int)
            elif pc == 0x93ae60:
                if self.read(sp) == 0xaf3fd2:
                    # AF3FCD 先存入临时向量。原调用方根据首尾指针计算个数，再复制到指令向量。
                    choices.append(self.read(arg))
                    self.write(this + 8, 4 * len(choices))
                else:
                    params.append(self.read(arg))
            elif pc == 0xaf3fff:
                params.extend(choices)
                choices.clear()
                cpu.reg_write(UC_X86_REG_ESP, sp + 16)
                cpu.reg_write(UC_X86_REG_EIP, 0xaf4004)
                return
            elif pc == 0xafcf20:
                records.append((self.read(arg), *params))
                params.clear()
            else:
                groups.append((this - target, records.copy()))
                records.clear()
                params.clear()
            cpu.reg_write(UC_X86_REG_EAX, result)
            cpu.reg_write(UC_X86_REG_ESP, sp + (4 if pc in (0x89adb0, 0x899580, 0x89b170) else 8))
            cpu.reg_write(UC_X86_REG_EIP, self.read(sp))

        for addr in (0x89adb0, 0x899580, 0x89b170, 0x93ae60, 0xaf3fff, 0xafcf20, 0xafd060):
            self.cpu.hook_add(UC_HOOK_CODE, intercept, begin=addr, end=addr)
        for addr in (0x4af650, 0x4b09e0, 0xbd28d0):
            self.stub(addr, 0)
        self.write(self.stack+8, target)
        tag(self.stack-0xc0)
        for reg, value in [(UC_X86_REG_EBP, self.stack), (UC_X86_REG_ESP, self.stack-0x4000),
                           (UC_X86_REG_EDI, 0), (UC_X86_REG_ESI, 1)]:
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(0xaf4320, 0xafc40c, count=500000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0xafc40c
        return groups


def original_jump(payload):
    """直接执行 500C50，记录活动对象、轴参数、方向、重力和高度的调用参数。"""
    machine = PassiveActionMachine()
    table, data = 0xdf48a4, machine.obj + 0x18000
    machine.write(machine.obj, table)
    machine.write(machine.obj + 0x2700, data)
    machine.cpu.mem_write(data, payload)
    state, axis, direction = [machine.read(table + x) for x in (0x238, 0x4b0, 0x4c4)]
    for addr, argc in [(state, 4), (axis, 6), (direction, 3), (0x4c9380, 2),
                       (0x522b60, 1), (0xb48b70, 4)]:
        machine.stub(addr, argc, argc)
    machine.stub(0xc5abe3, 0)
    machine.call(0x500c50, machine.obj)
    assert machine.cpu.reg_read(UC_X86_REG_EIP) == machine.stop
    assert not machine.read(machine.obj + 0x2700)
    first = [args for pc, _, args in machine.log if pc in (state, axis, direction, 0x4c9380, 0x522b60)]
    machine.log.clear()
    machine.call(0x500c50, machine.obj)
    assert machine.cpu.reg_read(UC_X86_REG_EIP) == machine.stop and not machine.log
    return first


def creation_direction(initial, value):
    """直接调用无 PTL 的方向写入及读取，隔离运动存储而不替换方向判断。"""
    machine = PassiveActionMachine()
    motion = machine.obj + 0x25000
    machine.write(machine.obj + 0xc8, motion)
    machine.write(machine.obj + 0x184, 0)
    machine.write(motion, 0)
    machine.write(motion + 0x3c, initial)
    machine.call(0x4a5d90, machine.obj, value)
    assert machine.cpu.reg_read(UC_X86_REG_EIP) == machine.stop
    return machine.call(0x4a5db0, machine.obj)


def original_missing_attachment():
    """让原 ADDF90 的缓存查询返回空值，检查 +168 的结束位和主体时钟相互独立。"""
    m = PassiveActionMachine()
    folder, name, attachment = m.obj+0x12000, m.obj+0x12100, m.obj+0x12200
    m.cpu.mem_write(folder, 'PassiveObject/Common/'.encode('utf-16le')+bytes(2))
    m.cpu.mem_write(name, 'Animation/GoreCross2.ani'.encode('utf-16le')+bytes(2))
    m.stub(0xb3eff0,6,6,result=0)
    m.stub(0xb3eeb0,5,5,result=0)
    m.write(attachment+0x168, 1)
    m.call(0xaddf90, attachment, folder, name, 1, 0, 0, 0, 0, 0)
    assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
    assert any(pc == 0xb3eff0 for pc,_,_ in m.log)
    return m.read(attachment+0x168)


def original_roll(position):
    """执行 6BB968 的三次坐标读取、首个角度清零和 0x09 字段写入，只替换当前对象和网络接口。"""
    import struct
    m = PassiveActionMachine()
    raw = m.obj+0x12000
    pt = bytearray(103)
    struct.pack_into('<3H2i', pt, 12, 1, 0, 0, 250, 250)
    struct.pack_into('<ii', pt, 72, 200, 45)
    struct.pack_into('<iHii', pt, 89, 1200, 3, 100, 100)
    m.cpu.mem_write(raw, bytes(pt))
    for offset, result in zip([0x98, 0x9c, 0xa0, 0x44], [*position, 1]):
        fn = m.stop+0x400+offset
        m.write(0xd4cb04+offset, fn)
        m.stub(fn, 0, result=result)
    for offset, count in [(0x2c, 1), (0x34, 2)]:
        fn = m.stop+0x100+offset
        m.write(m.obj+0x6100+offset, fn)
        m.stub(fn, count, count)
    m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
    m.cpu.reg_write(UC_X86_REG_EAX, raw)
    m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
    m.run(0x6bb968, 0x6bba12)
    body = bytearray()
    for pc, _, values in m.log:
        slot = pc - m.stop - 0x100
        if slot == 8:
            assert values == [9, 2]
        if slot in (0x20, 0x24, 0x2c):
            body.extend(struct.pack('<I', values[0])[:{0x20:1, 0x24:2, 0x2c:4}[slot]])
        if slot == 0x34:
            body.extend(m.cpu.mem_read(*values))
    return bytes(body)


def original_summon(apc=False, jump=False, circle=False):
    """保留 4FAB70、4F8420 的字段、标志、分支和顺序，替换网络接口、分配器及对象号来源。"""
    import struct
    m = PassiveActionMachine()
    net, room, params, extra = (m.obj+n for n in (0x6000,0x12000,0x12500,0x12600))
    m.write(m.obj+0xd4,room)
    m.write(room+0x114,room)
    m.write(0x10dc134,m.obj)
    m.write(m.obj+0x7a8,34)
    m.write(m.obj+0x7b8,27)
    m.stub(m.stop+0x200,0,result=0xf001)
    m.write(0xd4cb04+0x708,m.stop+0x200)
    m.stub(0x51e7f0,0,result=113)
    m.stub(0xc487f8,0,result=extra+0x100)
    m.stub(0xc5bc1f,0)
    for off, count in [(0x2c,1),(0x34,2)]:
        addr=m.stop+0x100+off
        m.write(net+0x100+off,addr)
        m.stub(addr,count,count)
    m.cpu.mem_write(params,struct.pack('<3Bi',1,2,0,1350))
    m.cpu.mem_write(extra,struct.pack('<3hBB',-120,40,80,0,2))
    args=[1000,3,35,120,61,10,1,2 if circle else int(jump),
          extra if jump else 0,8 if jump else 0,65535,0,0,params]
    if not apc:
        args.extend([0,0])
    if circle:
        m.stub(0x4fa3a0,0,12)
    m.call(0x4f8420 if apc else 0x4fab70,m.obj,*args)
    assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
    if circle:
        args=next(v for a,_,v in m.log if a==0x4fa3a0)
        assert args[1]==48024 and args[8]==17
        return bytes(m.cpu.mem_read(args[9],args[8]))
    body=bytearray()
    for pc,_,values in m.log:
        slot=pc-m.stop-0x100
        if slot==8:
            assert values==[0x2e if apc else 0x16,2]
        if slot in [0x20,0x24,0x2c]:
            body.extend(struct.pack('<I',values[0])[:{0x20:1,0x24:2,0x2c:4}[slot]])
        if slot==0x34:
            body.extend(m.cpu.mem_read(*values))
    return bytes(body)


def original_message(kind, *args):
    """执行 AEDBBB 至 AEDF62，替换命令参数容器、身份查询以及网络写入接口。"""
    import struct
    from unicorn.x86_const import UC_X86_REG_EBX
    m = PassiveActionMachine()
    target = m.obj + 0x10000
    table = target + 0x1000
    frame = m.stack - 0x100
    m.write(target, table)
    for slot, result in [(0x40, 0xf001), (0x44, 113), (0x16c, m.obj)]:
        addr = m.stop + 0x300 + slot
        m.write(table + slot, addr)
        m.stub(addr, 0, result=result)
    m.write(m.obj + 0x612c, m.stop + 0x12c)
    m.stub(m.stop + 0x12c, 1, 1)
    m.stub(0x544b50, 1, 1, result=dict(enumerate((kind, *args))))
    m.stub(0x40fa20, 0, 2)
    m.write(frame + 8, target)
    m.write(frame - 0x24, m.action)
    for reg, value in [(UC_X86_REG_ESP, frame - 0x100), (UC_X86_REG_EBP, frame),
                       (UC_X86_REG_EBX, 0), (UC_X86_REG_ESI, m.obj), (UC_X86_REG_EDI, target)]:
        m.cpu.reg_write(reg, value)
    m.run(0xaedbbb, 0xaedf62)
    body = bytearray()
    for pc, _, values in m.log:
        if pc == m.stop + 0x108:
            assert values == [0x34, 2]
        if pc in (m.stop + 0x124, m.stop + 0x12c):
            body.extend(struct.pack('<I', values[0])[:2 if pc == m.stop + 0x124 else 4])
    return bytes(body)


def original_thunder(mode, parameter, data):
    """实跑 6BEED0 的构造、43E640 的数据读取与 BC7400 的插值，读取两个副本的安装结果。"""
    import struct
    m = PassiveActionMachine()
    m.write(m.obj, 0xd50e0c)
    values = m.obj + 0x10000
    m.write(m.obj+0x208, values, values+len(data)*4)
    m.write(values, *data)
    offsets = [0x5d8, 0x5e8, 0x62c, 0x644]
    for index, offset in enumerate(offsets, 1):
        m.write(m.obj+offset+4, index)
    m.stub(0xc5abcd, 0)
    m.stub(0x403410, 2)
    m.call(0x6beed0, m.obj, parameter, mode)
    assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop and m.read(m.obj+0x87c) == mode
    result = []
    for index in range(1, 5):
        first, second = [m.obj+v+index*4 for v in (0x5100, 0x5200)]
        a, b = m.read(first), m.read(second)
        if not a and not b:
            result.append(None)
            continue
        assert (a ^ first) == (b ^ second)
        result.append(struct.unpack('<f' if index in [1,3] else '<i', struct.pack('<I', a ^ first))[0])
    return result
