"""执行原 502080 的完整选敌计分；属性、距离及附加容器查询作为独立边界输入。"""
import struct
from reference_game_windows_exe import OriginalGameWindows
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_ESI, UC_X86_REG_ESP


def scores():
    """不替换计分、插值、整数截断及分派指令；外部属性 getter 的输入值随案例记录。"""
    m = OriginalGameWindows()
    table, source, target, extrema, result = (m.manager + n for n in (0, 0x1000, 0x9000, 0xD000, 0xE000))
    for obj in (source, target):
        m.write(obj, table)
    for slot, stub, code in (
        (8, 0x100, '8b8104050000c20800'),
        (0xCC, 0x200, '8b810c050000c3'),
        (0x98, 0x300, '8b8100050000c3'),
        (0xD4, 0x400, '8b8108050000c20400'),
        (0x368, 0x500, '8d8100080000c20400'),
        (0x23C, 0x600, '8b8110050000c3'),
        (0x434, 0x700, '8b4424048b91140500000fa3c20f92c00fb6c0c20400'),
        (0x3E8, 0x800, '8d81000b0000c3'),
    ):
        m.write(table + slot, m.stop + stub)
        m.cpu.mem_write(m.stop + stub, bytes.fromhex(code))
    for entry, code in (
        (0x402180, '8b01c3'),
        (0x438B60, 'd901c3'),
        (0x4BF9A0, '8b8118050000c20400'),
        (0x4C43D0, '8b01c3'), (0x4F3110, '8b4104c3'),
        (0x4C4440, '8b4108c3'), (0x4F3180, '8b410cc3'),
        (0x4C94B0, '8b4110c3'),
        (0x579A00, '8b01c20400'),
    ):
        m.cpu.mem_write(entry, bytes.fromhex(code))
    flags = [('base', [])]
    flags += [(f'mode-{offset:X}-{value}', [(offset, value, 4)])
              for offset in (0x2594, 0x2598, 0x259C, 0x25A0, 0x25A4, 0x25A8, 0x25AC)
              for value in (1, 2)]
    flags += [(f'flag-{offset:X}', [(offset, 1, 1)])
              for offset in (0x2575, 0x258D, 0x258E, *range(0x2576, 0x257A), *range(0x257A, 0x258C))]
    flags.append(('combined', [(0x2594, 2, 4), (0x2598, 1, 4),
                               (0x25A0, 1, 4), (0x25AC, 2, 4),
                               (0x2576, 1, 1), (0x2579, 1, 1), (0x257D, 1, 1)]))
    rows = []
    for name, fields in flags:
        for case in range(12):
            m.cpu.mem_write(source + 0x2572, bytes(0x25B8 - 0x2572))
            for offset, value, width in fields:
                m.cpu.mem_write(source + offset, value.to_bytes(width, 'little'))
            distance = (0, 50, 299, 300, 640, 900)[case % 6]
            sight = (0, 300)[case // 6]
            right = case % 2
            target_x = (400, 500, 600)[case % 3]
            y_distance = (0, 150, 300, 301)[case % 4]
            primary = [100, 200, 300, 400]
            other_primary = [1, 100, 200, 1000] if case % 2 else [300, 400, 600, 800]
            speed, other_speed = (100, 50) if case % 2 else (100, 300)
            elements = [(-200, -100, -1, 0, 1, 99, 100, 200)[(case + i) % 8] for i in range(4)]
            state = 4 if case % 3 == 0 else 0
            statuses = 1 << (case % 18)
            targeting_appendage = case % 2
            last_attacker = case % 2 == 0
            damage_from_target = (0, 25, 75)[case % 3]
            m.write(source + 0x500, 500, distance, y_distance, right)
            m.write(target + 0x500, target_x)
            m.write(target + 0x510, state, statuses)
            m.write(source + 0x518, damage_from_target)
            m.write(source + 0x2558, sight)
            m.write(source + 0x2434, target if last_attacker else 0)
            m.write(source + 0x800, *primary, speed)
            m.write(target + 0x800, *other_primary, other_speed)
            for i, value in enumerate(elements):
                m.write(target + 0x868 + i * 8, value)
                m.cpu.mem_write(target + 0x888 + i * 8, struct.pack('<f', 1.))
            m.write(target + 0xB00, targeting_appendage)
            # 六列分别是等级、HP 与第三种极值的低/高对象；同值取哪一列由生产者独立核对。
            selected = [target if (case + i) % 3 == 0 else 0 for i in range(6)]
            m.write(extrema, *selected)
            m.write(result, 0)
            m.call(0x502080, source, result, target, extrema)
            total = m.read(result)
            if total >= 0x80000000:
                total -= 0x100000000
            rows.append(dict(name=name, fields=fields, distance=distance, sight=sight,
                             right=right, target_x=target_x, y_distance=y_distance, primary=primary,
                             target_primary=other_primary, speed=speed, target_speed=other_speed,
                             elements=elements, state=state, statuses=statuses,
                             targeting_appendage=bool(targeting_appendage), last_attacker=last_attacker,
                             damage_from_target=damage_from_target,
                             extrema=[v == target for v in selected], score=total))
    return rows


def extrema():
    """执行三个完整极值生产者，保留真实对象表遍历、条件过滤、同值顺序及 STL 计数向量。"""
    m = OriginalGameWindows()
    table, world, array, outputs = (m.manager + n for n in (0, 0x30000, 0x31000, 0x32000))
    objects = [m.manager + 0x1000 + i * 0x4000 for i in range(6)]
    for slot, stub, code in (
        (0x2C, 0x100, '8b4424042341043b4424040f94c00fb6c0c20400'),
        (0x1D0, 0x200, '8b4108c3'),
        (0x46C, 0x300, '8b4424048b4018c20400'),
        (0x368, 0x400, '8d8100080000c20400'),
        (0x384, 0x500, '8d8104080000c3'),
        (0x5D8, 0x600, '8d811c240000c3'),
    ):
        m.write(table + slot, m.stop + stub)
        m.cpu.mem_write(m.stop + stub, bytes.fromhex(code))
    m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x4FB700, bytes.fromhex('8b4424048b4014c20400'))
    m.cpu.mem_write(0x4F8DF0, bytes.fromhex('8b411cc3'))
    source = objects[0]
    m.write(source + 0xD4, world)
    m.write(array, *objects)
    m.write(world + 0x90, array, array + len(objects) * 4)
    rows = []
    for entry, name in ((0x506BC0, 'level'), (0x506D90, 'hp'), (0x50C140, 'targeted')):
        for excluded in range(5):
            for assignments in ((1, 1), (1, 2), (2, 3), (0, 0)):
                for i, obj in enumerate(objects):
                    # 记录类型、队伍、敌我、视野、隐藏和当前目标；三个敌对候选的等级/HP 包含同值。
                    m.write(obj, table, 0x211 if i in (0, 4, 5) else 0x111, 100 if i in (0, 4, 5) else 0)
                    m.write(obj + 0x14, int(i in (1, 2, 3)), 1,
                            int(i in (1, 2, 3) and (excluded == i or excluded == 4)))
                    m.write(obj + 0x800, (0, 5, 10, 10, 20, 20)[i], (100, 100, 50, 50, 100, 100)[i])
                    m.write(obj + 0x2430, 0)
                for obj, target in zip(objects[4:], assignments, strict=True):
                    m.write(obj + 0x2430, objects[target] if target else 0)
                m.write(outputs, 0, 0)
                m.cursor = 0x2080000
                m.call(entry, source, outputs, outputs + 4)
                low, high = m.read(outputs), m.read(outputs + 4)
                rows.append(dict(kind=name, excluded=excluded, assignments=assignments,
                                 low=objects.index(low) if low else None,
                                 high=objects.index(high) if high else None))
    assert any(r['low'] is not None and r['high'] is not None for r in rows if r['kind'] == 'targeted')
    return rows


def cadence():
    """执行 501820 的选敌门；控制、移除、视野、时钟 getter 和后续 AI 回调为显式边界。"""
    m = OriginalGameWindows()
    table, source, target = (m.manager + n for n in (0, 0x1000, 0x9000))
    m.write(source, table)
    for slot, stub, code in (
        (0x400, 0x100, '8b8100050000c3'),
        (0x46C, 0x200, '8b4424048b4008c20400'),
        (0x6B4, 0x300, 'ff8104050000c3'),
        (0x60C, 0x400, 'c3'), (0x6B8, 0x500, 'c3'),
        (0x6AC, 0x600, 'c3'), (0x6A8, 0x700, 'c3'),
    ):
        m.write(table + slot, m.stop + stub)
        m.cpu.mem_write(m.stop + stub, bytes.fromhex(code))
    # 每段替代代码只安装一次，案例只改数据，避免 Unicorn 旧 JIT 块掩盖变化。
    m.cpu.mem_write(0x4A8E70, bytes.fromhex('8b8118050000c3'))
    m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0xBC3B90, bytes.fromhex('8b4104c3'))
    m.cpu.mem_write(0x51C4D0, bytes.fromhex('8b4424048b4004c20400'))
    rows = []
    for present, registered, visible in ((False, True, True), (True, True, True),
                                         (True, False, True), (True, True, False)):
        for term in (-1, 0, 500, 1000):
            for now in (0, 499, 500, 999, 1000, 1499, 1500):
                for controlled, excluded in ((True, False), (False, False), (True, True)):
                    m.write(source + 0x500, excluded, 0)
                    m.write(source + 0x518, controlled)
                    m.write(target + 4, registered, visible)
                    m.write(source + 0x2430, target if present else 0)
                    m.write(source + 0x2438, 500)
                    m.write(source + 0x2560, term)
                    m.write(source + 0x2628, now)
                    m.write(source + 0x2668, now)
                    m.write(source + 0x2440, 0x7FFFFFFF)
                    m.call(0x501820, source)
                    rows.append(dict(present=present, registered=registered, visible=visible,
                                     term=term, now=now, last=500, controlled=controlled,
                                     excluded=excluded, selected=m.read(source + 0x504) != 0))
    assert any(r['selected'] for r in rows) and any(not r['selected'] for r in rows)
    return rows


def winners():
    """执行完整 50EAE0 的遍历及原 500E20 setter；外部计分入口只提供显式整数分数。"""
    m = OriginalGameWindows()
    table, world, array, category, source = (m.manager+n for n in (0, 0x30000, 0x31000, 0x32000, 0x1000))
    targets = [m.manager+0x9000+i*0x4000 for i in range(3)]
    for obj in [source, *targets]:
        m.write(obj, table, 0x211)
    for slot, stub, code in (
        (0x2C, 0x100, '8b4424042341043b4424040f94c00fb6c0c20400'),
        (0x400, 0x200, '8b815c050000c3'),
        (0x46C, 0x300, '8b4424048b8058050000c20400'),
        (0x5D8, 0x400, '8d811c240000c3'),
        (0x670, 0x500, 'ff8174050000c20800'),
        (0x6C4, 0x600, 'ff8178050000c3'),
    ):
        m.write(table+slot, m.stop+stub)
        m.cpu.mem_write(m.stop+stub, bytes.fromhex(code))
    m.write(table+0x654, 0x500E20)
    for entry, code in (
        (0x4A8E70, '8b8150050000c3'), (0x402180, '8b01c3'),
        (0x4FB700, '8b4424048b8054050000c20400'),
        (0x4F8DF0, '8b8160050000c3'),
        (0xC5BA03, '8b442404c3'), (0xBC3B90, '8b4104c3'),
        (0x502080, '8b4424088b806c0500008b5424040102c20c00'),
    ):
        m.cpu.mem_write(entry, bytes.fromhex(code))
    m.write(source+0xD4, world)
    m.write(array, *targets)
    m.write(world+0x90, array, array+len(targets)*4)
    m.write(category, 25)
    rows = []
    for scores in ((-10, -10, -10), (20, 70, 70), (70, 70, 20), (-0x80000000, 0, 0x7FFFFFFF)):
        for blocked in ('none', 'inactive', 'friendly', 'hidden', 'invisible', 'excluded', 'out_of_targetting', 'all'):
            for mode in (0, 9, 10, 11, 13):
                for old in (None, 0, 1, 2):
                    for gate in ('normal', 'uncontrolled', 'warlike_zero', 'category25'):
                        for i, obj in enumerate(targets):
                            m.write(obj+4, 0x21 if blocked in ('inactive', 'all') and i == 1 else 0x211)
                            m.write(obj+0x554, int(not (blocked in ('friendly', 'all') and i == 1)),
                                    int(not (blocked in ('invisible', 'all') and i == 1)),
                                    int(blocked in ('excluded', 'all') and i == 1),
                                    int(blocked in ('hidden', 'all') and i == 1))
                            m.write(obj+0x56C, scores[i])
                            m.cpu.mem_write(obj+0x2600, bytes([int(blocked in ('out_of_targetting', 'all') and i == 1)]))
                        m.write(source+0x550, gate != 'uncontrolled')
                        m.write(source+0x2568, gate != 'warlike_zero')
                        m.write(source+0x1F8, category, category+(4 if gate == 'category25' else 0))
                        m.write(source+0x22DC, mode)
                        m.write(source+0x2430, targets[old] if old is not None else 0)
                        m.write(source+0x2438, 55)
                        m.write(source+0x2628, 1234)
                        m.write(source+0x574, 0, 0)
                        m.call(0x50EAE0, source)
                        selected = m.read(source+0x2430)
                        rows.append(dict(scores=scores, blocked=blocked, mode=mode, old=old, gate=gate,
                                         selected=targets.index(selected) if selected else None,
                                         target_time=m.read(source+0x2438),
                                         setters=m.read(source+0x574), changed=m.read(source+0x578)))
    assert any(r['changed'] for r in rows) and any(r['setters'] for r in rows)
    return rows


def target_sends():
    """执行完整 500840，捕获原四个短整数写入与网络交付调用，不执行传输层。"""
    m = OriginalGameWindows()
    table, source, target, io, network, io_table, network_table = (m.manager+n for n in
        (0, 0x1000, 0x9000, 0x30000, 0x31000, 0x32000, 0x33000))
    m.write(source, table)
    m.write(target, table)
    m.write(io, io_table)
    m.write(network, network_table)
    m.write(0x108C6E8, io)
    m.write(0x114F928, network)
    for slot, stub, code in ((0x40, 0x100, '8b4104c3'), (0x44, 0x200, '8b4108c3')):
        m.write(table+slot, m.stop+stub)
        m.cpu.mem_write(m.stop+stub, bytes.fromhex(code))
    m.cpu.mem_write(0x4A8E70, bytes.fromhex('8b8150050000c3'))
    calls = []
    words = []
    def capture(cpu, address, size, data):
        """外部序列化器边界只记录原参数，保持原分支及写入次数。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        if address == m.stop+0x300:
            calls.append(['begin', m.read(stack+4), m.read(stack+8)])
        elif address == m.stop+0x400:
            words.append(m.read(stack+4)&0xFFFF)
        else:
            calls.append(['send', *[m.read(stack+4+i*4) for i in range(4)]])
    for owner, slot, stub, code in ((io_table, 8, 0x300, 'c20800'),
                                   (io_table, 0x24, 0x400, 'c20400'),
                                   (network_table, 0x44, 0x500, 'c21000')):
        m.write(owner+slot, m.stop+stub)
        m.cpu.mem_write(m.stop+stub, bytes.fromhex(code))
        m.cpu.hook_add(UC_HOOK_CODE, capture, begin=m.stop+stub, end=m.stop+stub)
    rows = []
    for identity in ((0x211, 10000), (0x111, 11), (0x222, 12), (0xFFFF, 0xFFFF)):
        for other in ((0x111, 22), (0x211, 10001), (0x222, 3), (0xFFFF, 0xFFFF)):
            for controlled in (False, True):
                for present in (False, True):
                    m.write(source+4, *identity)
                    m.write(target+4, *other)
                    m.write(source+0x550, controlled)
                    m.write(source+0x2430, target if present else 0)
                    calls.clear()
                    words.clear()
                    m.call(0x500840, source)
                    rows.append(dict(identity=identity, target=other, controlled=controlled,
                                     present=present, words=words.copy(), calls=[c.copy() for c in calls],
                                     body=struct.pack('<'+'H'*len(words), *words).hex()))
    assert any(r['words'] for r in rows) and any(not r['words'] for r in rows)
    return rows


def target_receives():
    """执行 943037 接收分支至原 500E20；对象表查询、RTTI 和短整数读取为记录的外部边界。"""
    m = OriginalGameWindows()
    table, source, target, reader_table, context, world = (m.manager+n for n in
        (0, 0x1000, 0x9000, 0x30000, 0x31000, 0x32000))
    reader = 0x3000000
    m.cpu.mem_map(reader, 0x200000)
    m.write(reader, reader_table)
    m.write(reader+0x10A060, context)
    m.write(context+0x90, world)
    m.write(source, table)
    m.write(table+0x654, 0x500E20)
    for slot, stub, code in ((0x5D8, 0x100, '8d811c240000c3'), (0x670, 0x200, 'ff8174050000c20800')):
        m.write(table+slot, m.stop+stub)
        m.cpu.mem_write(m.stop+stub, bytes.fromhex(code))
    m.cpu.mem_write(0xBC3B90, bytes.fromhex('8b4104c3'))
    m.write(reader_table+0x54, m.stop+0x300)
    m.cpu.mem_write(m.stop+0x300, bytes.fromhex('c20400'))
    m.cpu.mem_write(0x51CC50, bytes.fromhex('c20800'))
    m.cpu.mem_write(0xC5BA03, bytes.fromhex('c3'))
    state = {}
    def boundary(cpu, address, size, data):
        """只提供消息字节和世界查找结果，目标赋值、更新时间及 +670 由原指令执行。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        if address == m.stop+0x300:
            pointer = m.read(stack+4)
            value = state['words'][state['read']]
            state['read'] += 1
            cpu.mem_write(pointer, struct.pack('<H', value))
        elif address == 0x51CC50:
            pair = [m.read(stack+4), m.read(stack+8)]
            state['lookups'].append(pair)
            which = len(state['lookups'])-1
            cpu.reg_write(UC_X86_REG_EAX, (source if which == 0 else target) if state['found'][which] else 0)
        elif address == 0xC5BA03:
            cpu.reg_write(UC_X86_REG_EAX, m.read(stack+4) if state['monster'] else 0)
        else:
            cpu.emu_stop()
    for address in (m.stop+0x300, 0x51CC50, 0xC5BA03, 0x9430E1, 0x946AE0):
        m.cpu.hook_add(UC_HOOK_CODE, boundary, begin=address, end=address)
    rows = []
    for words in ((0x211, 10000, 0x111, 22), (0x222, 4, 0x211, 10001),
                  (0xFFFF, 0xFFFF, 0, 0), (0x211, 10000, 0xFFFF, 0xFFFF)):
        for source_found in (False, True):
            for source_monster in (False, True):
                for target_found in (False, True):
                    state.update(words=words, read=0, lookups=[], found=(source_found, target_found), monster=source_monster)
                    m.write(source+0x2430, source)
                    m.write(source+0x2438, 55)
                    m.write(source+0x2628, 1234)
                    m.write(source+0x574, 0)
                    m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                    m.cpu.reg_write(UC_X86_REG_ESP, m.stack-0x300)
                    m.cpu.reg_write(UC_X86_REG_ESI, reader)
                    m.cpu.emu_start(0x943037, m.stop, count=100000)
                    value = m.read(source+0x2430)
                    rows.append(dict(words=words, source_found=source_found, source_monster=source_monster,
                                     target_found=target_found, read=state['read'], lookups=state['lookups'],
                                     after='old' if value == source else 'target' if value == target else None,
                                     target_time=m.read(source+0x2438), setters=m.read(source+0x574)))
    assert any(r['setters'] for r in rows) and any(r['after'] is None for r in rows)
    return rows


if __name__ == '__main__':
    import json
    print(json.dumps(dict(scores=scores(), extrema=extrema()), ensure_ascii=False, indent=2))
