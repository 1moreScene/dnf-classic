"""在固定原 EXE 隔离执行原生范围的队伍判断和暗王的销毁帧；只替换明确的外部虚接口。"""
from reference_game_windows_exe import OriginalGameWindows
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ECX
from unicorn import UC_HOOK_CODE


def cosmofiend_regeneration():
    """完整执行 86F1C0 的固定百分比、缓存和写回；属性对象及最大生命 getter 为显式输入。"""
    from reference_skill_exe import OriginalSkills
    m = OriginalSkills()
    stub = m.actor_table+0x4000
    m.cpu.mem_write(stub, bytes.fromhex('8b8100050000c3'))
    m.write_i(m.actor_table+0x244, stub)
    m.cpu.mem_write(stub+0x40, bytes.fromhex('c20400'))
    m.write_i(m.actor_table+0x36C, stub+0x40)
    m.cpu.mem_write(stub+0x80, bytes.fromhex('31c0c20400'))
    m.write_i(m.actor_table+0x434, stub+0x80)
    calls = []
    def record(cpu, address, size, data):
        """记录原刷新调用，异常查询若被调用则单列，不在夹具内重写派生计算。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        calls.append(['refresh' if address == stub+0x40 else 'status', m.read_i(stack+4)])
    for address in (stub+0x40, stub+0x80):
        m.cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)
    def signed(value):
        """保留原 PE32 有符号返回位模式。"""
        value &= 0xFFFFFFFF
        return value-0x100000000 if value&0x80000000 else value
    rows = []
    for role in range(9):
        for base in (-10, 0, 19, 16777217):
            for maximum in (1, 999, 1001, 16777217, 2147483647):
                for target in (False, True):
                    for cached in (None, (123, 456)):
                        m.reset()
                        m.write_i(m.actor+0x2268, role)
                        m.write_i(m.actor+0x500, maximum)
                        m.protect(m.attributes+0x208, base)
                        for i, value in enumerate(cached or (-1, -1)):
                            m.write_i(m.actor+0x29EC+i*4, value)
                        calls.clear()
                        m.call(0x86F1C0, [int(target), 0], m.actor)
                        values = [signed(m.read_i(m.actor+0x29EC+i*4)) for i in range(2)]
                        selected = signed(m.call(0x402180, [], m.attributes+0x208))
                        rows.append(dict(role=role, base=base, maximum=maximum, target=target,
                                         cached=cached, pair=values, selected=selected, calls=[c.copy() for c in calls]))
    assert len(rows) == 720 and all(r['calls'] == [['refresh', 0]] for r in rows)
    return rows


def monster_flower_frames():
    """执行 7D40B0 与实际的 7D3E40；只记录基类/创建边界，保留三个独立标志和帧比较。"""
    m = OriginalGameWindows()
    table, obj, target = (m.manager + n for n in (0, 0x1000, 0x5000))
    ani, values = m.manager + 0x6000, m.manager + 0x7000
    m.write(obj, table)
    m.write(target, table)
    m.write(obj + 0xD8, ani)
    m.write(obj + 0x208, values)
    m.write(obj + 0x20C, values + 16)
    m.write(values, 10, 100, 100, 30349)
    m.write(obj + 0x500, 321, 230)
    m.write(target + 0x500, 425, 275)
    m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x50D200, b'\xc3')
    m.cpu.mem_write(0x4A8E70, b'\xa1' + (m.manager + 0x8000).to_bytes(4, 'little') + b'\xc3')
    for offset, code, stub in (
        (0x98, '8b8100050000c3', 0x100),
        (0x9C, '8b8104050000c3', 0x200),
        (0xCC, '8b8108050000c3', 0x300),
        (0x2CC, 'c23400', 0x400),
        (0x2D0, 'c23800', 0x500),
        (0x2D4, 'b800900102c20400', 0x600),
        (0x118, 'c21000', 0x700),
    ):
        m.cpu.mem_write(m.stop + stub, bytes.fromhex(code))
        m.write(table + offset, m.stop + stub)
    m.write(table + 0x1D8, 0x43E640)
    created, sounds = [], []

    def record(cpu, address, size, user):
        """完整记录 +2CC 的十三项和 +2D0 的十四项，目标位置仍由原函数读取。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == m.stop + 0x700:
            sounds.append(m.read(sp + 4))
        elif address in (m.stop + 0x400, m.stop + 0x500):
            n = 13 if address == m.stop + 0x400 else 14
            created.append(dict(slot='2CC' if n == 13 else '2D0',
                                args=[m.read(sp + 4 + 4 * i) for i in range(n)]))

    m.cpu.hook_add(UC_HOOK_CODE, record, begin=m.stop + 0x400, end=m.stop + 0x700)
    rows = []
    for slot in range(3):
        m.write(obj + 0x20DC, slot)
        m.write(obj + 0x1E20, 8)
        for controls in (False, True):
            m.write(m.manager + 0x8000, int(controls))
            for right in (False, True):
                m.write(obj + 0x508, int(right))
                for has_target in (False, True):
                    m.write(obj + 0x2430, target if has_target else 0)
                    for frame in range(7):
                        m.write(ani + 0xF8, frame)
                        m.cpu.mem_write(obj + 0x3008, bytes([1, 1, 1]))
                        m.cpu.mem_write(obj + 0x3011, b'\0')
                        created.clear()
                        sounds.clear()
                        m.call(0x7D40B0, obj)
                        first, audio = list(created), list(sounds)
                        m.call(0x7D40B0, obj)
                        assert created == first and sounds == audio
                        rows.append(dict(attack=slot, controls=controls, right=right,
                                         target=has_target, frame=frame, created=first, sounds=audio))
    assert sum(bool(r['created']) for r in rows) == 26
    return rows


def monster_flower_levels():
    """执行 7D4340 的原指令和安全整数写入，核对最低等级门中保留的冗余跳转。"""
    m = OriginalGameWindows()
    table, obj, data, kinds, manager, pool_a, pool_b = (m.manager + n for n in (0,0x1000,0x5000,0x6000,0x7000,0x8000,0x9000))
    m.write(obj,table)
    m.write(obj+0x208,data)
    m.write(obj+0x20C,data+28)
    m.write(obj+0x2610,kinds)
    m.write(0x1298BC8,manager)
    m.write(0x1298BCC,0x13579246)
    m.write(manager+0x44,pool_a,pool_b)
    m.cpu.mem_write(m.stop+0x100,bytes.fromhex('8b8100060000c3'))
    m.write(table+0x664,m.stop+0x100)
    m.write(table+0x1D8,0x43E640)
    rows=[]
    for thresholds in ((1,1,10),(2,5,10),(0,0,0)):
        m.write(data,10,100,100,30349,*thresholds)
        for level in (0,1,2,4,5,9,10,58):
            m.write(obj+0x600,level)
            for slot in range(3):
                m.write(kinds+slot*0x60+4,slot)
                for pool in (pool_a,pool_b):
                    at=pool+slot*4
                    m.write(at,at^0x13579246^1)
            m.call(0x7D4340,obj)
            enabled=[bool(m.read(pool_a+4*i)^(pool_a+4*i)^0x13579246) for i in range(3)]
            rows.append(dict(thresholds=thresholds,level=level,enabled=enabled))
    assert any(row['enabled']==[True,False,False] for row in rows)
    return rows


def object_update_order():
    """执行原 4A8980 至 +194 返回；外部运动/ANI 输入写入新位置和帧，记录实际调度先后。"""
    m=OriginalGameWindows()
    table,obj,ani,head=(m.manager+n for n in (0,0x1000,0x5000,0x6000))
    m.write(obj,table)
    m.write(obj+0xE0,head)
    m.write(head,head)
    m.write(obj+0x500,321,230,0)
    m.write(ani+0xF8,0)
    for offset,stub,code in (
        (0xCC,0x100,b'\xb8\x01\0\0\0\xc3'),
        (0x98,0x200,bytes.fromhex('8b8100050000c3')),
        (0x9C,0x300,bytes.fromhex('8b8104050000c3')),
        (0xA0,0x400,bytes.fromhex('8b8108050000c3')),
        (0x2C,0x500,bytes.fromhex('33c0c20400')),
        (0x100,0x600,b'\xb8'+ani.to_bytes(4,'little')+b'\xc3'),
        (0x110,0x700,bytes.fromhex('33c0c3')),
        (0x114,0x700,bytes.fromhex('33c0c3')),
        (0x194,0x800,b'\xc3'),
    ):
        m.write(table+offset,m.stop+stub)
        m.cpu.mem_write(m.stop+stub,code)
    m.cpu.mem_write(0x522D60,b'\xc3')
    m.cpu.mem_write(0xAD8290,bytes.fromhex('c20400'))
    steps=[]

    def record(cpu,address,size,user):
        """不更改 4A8980 的调度，只提供两个公共子系统的本帧结果和派生回调记录点。"""
        if address==0x522D60:
            steps.append('522D60')
            m.write(obj+0x500,425,275,0)
        elif address==0xAD8290:
            steps.append('AD8290')
            m.write(ani+0xF8,4)
        elif address==m.stop+0x800:
            steps.append(dict(callback='194',position=[m.read(obj+0x500+4*i) for i in range(3)],frame=m.read(ani+0xF8)))

    m.cpu.hook_add(UC_HOOK_CODE,record)
    m.write(m.stack,m.stop)
    m.cpu.reg_write(UC_X86_REG_ESP,m.stack)
    m.cpu.reg_write(UC_X86_REG_ECX,obj)
    m.cpu.emu_start(0x4A8980,0x4A8B7B,count=10000)
    assert steps==['522D60','AD8290',dict(callback='194',position=[425,275,0],frame=4)]
    return steps


def resource_paths():
    """直接执行 B33BB0 的折叠段，覆盖原火球的开头斜杠及普通父目录、反斜杠和大小写。"""
    rows = []
    for owner, name in (
        ('passiveobject/monster/cosmofiend/fireball.obj', '/Animation/FireballLoop.ani'),
        ('monster/cosmofiend/braze.mob', 'Particle/FireBall.ptl'),
        ('passiveobject/monster/cosmofiend/steam.obj', '..\\succubus\\Particle\\Trident.ptl'),
    ):
        m = OriginalGameWindows()
        out = m.manager + 0x1000
        joined = owner.rsplit('/', 1)[0] + '/' + name
        m.cpu.mem_write(m.manager, (joined + '\0').encode('utf-16le'))
        for register, value in ((UC_X86_REG_ESP, m.stack - 128), (UC_X86_REG_EBP, m.stack),
                                (UC_X86_REG_EDI, m.manager), (UC_X86_REG_ESI, out)):
            m.cpu.reg_write(register, value)
        m.write(m.stack + 8, out)
        m.write(m.stack - 16, 1, m.manager + 0x2000, 0, 0)
        m.write(m.manager + 0x2000, m.manager + 0x2100)
        m.cpu.emu_start(0xB33BE2, 0xB33D34, count=10000)
        result = bytes(m.cpu.mem_read(out, 512)).decode('utf-16le').split('\0')[0]
        rows.append([owner, name, result])
    return rows


def aura_relations():
    """执行 5E4AF0 的不同队伍分支，不在 Python 重写比较式。"""
    m = OriginalGameWindows()
    table, source, target, master = (m.manager + n for n in (0, 0x1000, 0x2000, 0x3000))
    # 队伍是本场景输入，原虚接口 +1D0 读取每个对象自己的队伍槽。
    m.cpu.mem_write(m.stop + 0x100, bytes.fromhex('8b8100040000c3'))
    m.write(table + 0x1D0, m.stop + 0x100)
    m.write(source, table)
    m.write(target, table)
    m.write(master + 4, source)
    m.write(master + 0x53C, 0)
    rows = []
    for own in (0, 1, 100, 101, 200):
        for other in (0, 1, 100, 101, 200):
            m.write(source + 0x400, own)
            m.write(target + 0x400, other)
            rows.append([own, other, bool(m.call(0x5E4AF0, master + 0x70, target) & 255)])
    return rows


def darksteel_frames():
    """保留原帧比较和控制门；基类更新、已销毁查询及销毁请求作为可记录的虚接口边界。"""
    m = OriginalGameWindows()
    table, obj, ani = (m.manager + n for n in (0, 0x1000, 0x2000))
    m.write(obj, table)
    m.write(obj + 0xD8, ani)
    m.cpu.mem_write(m.stop + 0x100, bytes.fromhex('0fb681bc010000c3'))
    m.cpu.mem_write(m.stop + 0x200, bytes.fromhex('c681bc0100000133c0c20400'))
    m.write(table + 0x174, m.stop + 0x100)
    m.write(table + 0x170, m.stop + 0x200)
    m.cpu.mem_write(0x4AAE90, b'\xc3')
    # 控制权通过输入内存切换，避免修改已经翻译缓存的指令导致第二轮仍执行旧的立即数。
    m.cpu.mem_write(0x4A8E70, b'\xa1' + (m.manager + 0x5000).to_bytes(4, 'little') + b'\xc3')
    rows = []
    for index, entry in ((30498, 0x6C1C60), (30499, 0x6C1C10)):
        for control in (False, True):
            m.write(m.manager + 0x5000, int(control))
            for frame in range(10):
                m.write(obj + 0x1BC, 0)
                m.write(ani + 0xF8, frame)
                m.call(entry, obj)
                rows.append([index, control, frame, bool(m.read(obj + 0x1BC))])
    return rows


def getup_bombs():
    """执行两份 +5F4 回调；角色、控制权及随机数为外部输入，原概率门与原创建实参保持不变。"""
    m = OriginalGameWindows()
    table, obj = m.manager, m.manager + 0x1000
    m.write(obj, table)
    for offset, value, stub in ((0x98, 321, 0x100), (0x9C, 230, 0x200), (0xCC, 1, 0x300)):
        m.cpu.mem_write(m.stop + stub, b'\xb8' + value.to_bytes(4, 'little') + b'\xc3')
        m.write(table + offset, m.stop + stub)
    m.cpu.mem_write(0x4A8E70, b'\xa1' + (m.manager + 0x5000).to_bytes(4, 'little') + b'\xc3')
    m.cpu.mem_write(0x92B830, b'\xa1' + (m.manager + 0x5004).to_bytes(4, 'little') + b'\xc3')
    m.cpu.mem_write(0x4FA3A0, b'\xc3')
    created = []

    def capture(cpu, address, size, user):
        """在原创建入口记录十二项实参，不替换上游分支、对象虚接口顺序或坐标选择。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        created.append([m.read(sp + 4 + i * 4) for i in range(12)])

    m.cpu.hook_add(UC_HOOK_CODE, capture, begin=0x4FA3A0, end=0x4FA3A0)
    rows = []
    for entry in (0x500A60, 0x86EAB0):
        for role in (0, 1, 3, 8):
            m.write(obj + 0x2268, role)
            for controls in (False, True):
                m.write(m.manager + 0x5000, int(controls))
                for random in (0, 29, 30, 99, 100, 129, 130):
                    m.write(m.manager + 0x5004, random)
                    created.clear()
                    m.call(entry, obj)
                    rows.append(dict(entry=f'{entry:X}', role=role, controls=controls, random=random,
                                     created=[r[1:] for r in created]))
    return rows


def cosmofiend_feedback():
    """执行 86EF70 的状态前后比较，基类写状态及音频/移除接口只记录，不改写派生分支。"""
    m = OriginalGameWindows()
    table, obj = m.manager, m.manager + 0x1000
    m.write(obj, table)
    m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x50EF20, bytes.fromhex('8b4424048981201e0000c21000'))
    sound, remove = m.stop + 0x100, m.stop + 0x200
    m.cpu.mem_write(sound, bytes.fromhex('c21000'))
    m.cpu.mem_write(remove, bytes.fromhex('c20800'))
    m.write(table + 0x118, sound)
    m.write(table + 0x56C, remove)
    sounds, removed = [], []

    def record(cpu, address, size, user):
        """音频仍由原 86EF70 选择字面量，删除回调保留原两项实参。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == sound:
            pointer = m.read(sp + 4)
            sounds.append(bytes(cpu.mem_read(pointer, 80)).decode('utf-16le').split('\0')[0])
        elif address == remove:
            removed.append([m.read(sp + 4), m.read(sp + 8)])

    m.cpu.hook_add(UC_HOOK_CODE, record, begin=sound, end=remove)
    rows = []
    for old in (0, 4, 5, 8):
        for new in (0, 4, 5, 8):
            m.write(obj + 0x1E20, old)
            sounds.clear()
            removed.clear()
            m.call(0x86EF70, obj, new, 0, 0, 0)
            rows.append(dict(old=old, new=new, sounds=list(sounds), removed=list(removed)))
    assert sum(bool(r['sounds']) for r in rows) == 7
    return rows


def vapor_armor():
    """执行 870CF0 的状态八霸体门；其 CNSuperArmor 的 +38 已由原构造链固定为零。"""
    m = OriginalGameWindows()
    table, obj, armor, armor_table = (m.manager + n for n in (0, 0x1000, 0x5000, 0x6000))
    m.write(obj, table)
    m.write(obj + 0x3074, armor)
    m.write(armor, armor_table)
    m.write(obj + 0xD8, 0)
    m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
    for entry in (0x8703B0, 0x870290, 0x8704D0, 0x870650, 0x50D200):
        m.cpu.mem_write(entry, b'\xc3')
    for offset, stub, code in (
        (0x68, 0x100, '0fb64160c3'),
        (0x70, 0x200, '33c0c3'),
        (0x50, 0x300, 'c6416001c21c00'),
        (0x64, 0x400, '8b442404884160c20400'),
    ):
        m.cpu.mem_write(m.stop + stub, bytes.fromhex(code))
        m.write(armor_table + offset, m.stop + stub)
    rows = []
    for state in (0, 1, 4, 5, 8, 17, 18):
        for active in (False, True):
            m.write(obj + 0x1E20, state)
            m.write(obj + 0x20DC, 0)
            m.write(armor + 0x60, int(active))
            m.call(0x870CF0, obj)
            rows.append([state, active, bool(m.read(armor + 0x60) & 255)])
    assert sum(r[2] for r in rows) == 2
    return rows


def auxo_root():
    """直接执行 60FEC0；保留原 +64 为 609D20，区分关闭活动位与请求 +170 销毁。"""
    m = OriginalGameWindows()
    table, obj, ani = (m.manager + n for n in (0, 0x1000, 0x2000))
    m.write(obj, table)
    m.write(obj + 0xD8, ani)
    m.write(table + 0x64, 0x609D20)
    sound = m.stop + 0x100
    m.cpu.mem_write(sound, bytes.fromhex('c21000'))
    m.write(table + 0x118, sound)
    sounds = []

    def record(cpu, address, size, user):
        """记录原音频常量，不替换原帧比较、首次标志或活动位写入。"""
        sounds.append(m.read(cpu.reg_read(UC_X86_REG_ESP) + 4))

    m.cpu.hook_add(UC_HOOK_CODE, record, begin=sound, end=sound)
    rows = []
    for frame in range(7):
        m.write(ani + 0xF8, frame)
        m.write(obj + 0x158, 1)
        m.write(obj + 0x87C, 0)
        sounds.clear()
        m.call(0x60FEC0, obj)
        m.call(0x60FEC0, obj)
        rows.append([frame, bool(m.read(obj + 0x158) & 255), sounds.count(0xDB721C)])
    assert rows[0] == [0, True, 1] and rows[2] == [2, False, 0]
    return rows


def poison_bug_ticks():
    """执行 6CCD10 的完整到期/重置/发射顺序；外部时钟及空场景输出仅作为输入和记录边界。"""
    m = OriginalGameWindows()
    table, obj, particle, particle_table, now, start = (m.manager + n for n in (0, 0x1000, 0x3000, 0x4000, 0x5000, 0x5004))
    m.write(obj, table)
    m.write(obj + 0x87C, particle)
    m.write(particle, particle_table)
    m.write(start, 0)
    m.cpu.mem_write(0x402180, bytes.fromhex('b832000000c3'))
    m.cpu.mem_write(0xBC3B90, b'\xa1' + now.to_bytes(4, 'little') + b'\x2b\x05' + start.to_bytes(4, 'little') + b'\xc3')
    m.cpu.mem_write(0xBC3C70, b'\xa1' + now.to_bytes(4, 'little') + b'\xa3' + start.to_bytes(4, 'little') + b'\xc3')
    m.cpu.mem_write(0xBC3BF0, bytes.fromhex('c20800'))
    m.cpu.mem_write(0x4AAE90, b'\xc3')
    m.cpu.mem_write(0x520160, bytes.fromhex('c21400'))
    for offset, value, stub in ((0x98, 321, 0x100), (0x9C, 230, 0x200), (0xA0, 50, 0x300)):
        m.cpu.mem_write(m.stop + stub, b'\xb8' + value.to_bytes(4, 'little') + b'\xc3')
        m.write(table + offset, m.stop + stub)
    for offset, stub, code in ((0xC, 0x400, 'c20400'), (0x28, 0x500, 'c20c00'),
        (0x5C, 0x600, '8b442404c7400400000000c7400800000000c7400c00000000c20400')):
        m.cpu.mem_write(m.stop + stub, bytes.fromhex(code))
        m.write(particle_table + offset, m.stop + stub)
    emitted = []

    def record(cpu, address, size, user):
        """只记录原 +5C 是否被调用，不替换六条时限比较或把跳帧补成多次发射。"""
        emitted.append(m.read(now))

    m.cpu.hook_add(UC_HOOK_CODE, record, begin=m.stop + 0x600, end=m.stop + 0x600)
    rows = []
    for value in (0, 49, 50, 50, 99, 100, 245):
        m.write(now, value)
        emitted.clear()
        m.call(0x6CCD10, obj)
        rows.append([value, len(emitted)])
    assert rows == [[0, 0], [49, 0], [50, 1], [50, 0], [99, 0], [100, 1], [245, 1]]
    return rows
