"""隔离执行 Citris-60 的起身入口、夜叉通知和跳跃首尾，外部查询和创建只记录参数。"""
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EAX
from reference_game_windows_exe import OriginalGameWindows


def transitions():
    """保留 50EF20 的旧状态跳表与 +5F4 调用，省略 50F1D7 之后的通用新动作安装。"""
    m = OriginalGameWindows()
    table, obj, stats = m.manager, m.manager + 0x1000, m.manager + 0x5000
    m.write(obj, table)
    m.write(obj + 0x304d, 1)
    m.write(obj + 0xd4, stats)
    m.write(stats + 0x114, stats)
    m.write(stats + 0x278, 900)
    m.write(stats + 0x280, 0x3f800000)
    m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x438b60, bytes.fromhex('d901c3'))
    m.cpu.mem_write(0x50f1d7, bytes.fromhex('e9c1ffffff'))  # 50F19D 原清栈
    events, rolls, slots = [], [], {}
    controls, hidden = True, False

    def capture(cpu, pc, size, data):
        """截获虚表边界及原始向量，随机按调用顺序取测试输入。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        args = [m.read(sp + i * 4) for i in range(1, 14)]
        v = slots.get(pc)
        result = {0x98: 321, 0x9c: 230, 0xcc: 1, 0x240: 10, 0x23c: 4, 0x368: stats}.get(v, 0)
        if pc == 0x92b830:
            result = rolls.pop(0)
        elif pc == 0x4a8e70:
            result = int(controls)
        elif v == 0x51c:
            result = int(hidden)
        elif pc == 0x548e20:
            events.append(['shake', *args[:2]])
        elif pc == 0x4fa3a0:
            events.append(['create', *args[1:7]])
        elif pc == 0x81bda0:
            events.append(['message', args[0]])
        elif v == 0x2cc:
            events.append(['relative', *args])
        elif v == 0x118:
            events.append(['sound', bytes(cpu.mem_read(args[0], 40)).decode('utf-16le').split(chr(0))[0]])
        elif v in (0x238, 0x2a0):
            base = m.read(args[1] + 4)
            events.append(['state', args[0], *[m.read(p) for p in range(base, m.read(args[1]+8), 4)]])
        elif pc in (0xb48bc0, 0xb48ba0, 0xb48b70):
            events.append(['notify', args[0], args[3] if pc == 0xb48b70 else 0])
        cpu.reg_write(UC_X86_REG_EAX, result)

    def hook(pc, size):
        """按原入口约定返回，保留调用方的分支和清栈。"""
        m.cpu.mem_write(pc, bytes((0xc2, size, 0)))
        m.cpu.hook_add(UC_HOOK_CODE, capture, begin=pc, end=pc)

    for v, size in ((0x98,0),(0x9c,0),(0xcc,0),(0x240,0),(0x23c,0),(0x51c,0),(0x368,4),(0x1d8,4),
                    (0x2cc,52),(0x238,16),(0x2a0,20),(0x118,16),(0x2ec,4)):
        pc = m.stop + 0x100 + v
        m.write(table + v, pc)
        slots[pc] = v
        hook(pc, size)
    for pc, size in ((0x4fa3a0,0),(0x92b830,0),(0x4a8e70,0),(0x501530,8),(0x81bda0,4),
                     (0x4fc970,12),(0x548e20,8),(0xb48bc0,12),(0xb48ba0,12),(0xb48b70,16)):
        hook(pc, size)
    rows = []
    for entry, cb, role, old, new, draws in (
        (0x843800,0x500a60,3,4,1,[29]), (0x843800,0x500a60,3,4,1,[30]),
        (0x83f990,0x500a60,0,4,1,[]), (0x83f990,0x500a60,0,4,0,[]),
        (0x85ab10,0x500a60,0,4,1,[99]), (0x80b950,0x500a60,0,4,0,[]),
        (0x80b950,0x500a60,3,4,0,[]), (0x80b950,0x500a60,3,3,0,[]),
        (0x50ef20,0x806d30,3,4,1,[49]), (0x50ef20,0x806d30,3,4,1,[50,24]),
        (0x50ef20,0x806d30,3,4,1,[50,25]), (0x50ef20,0x81c290,0,4,1,[9]),
        (0x50ef20,0x81c290,3,4,1,[10,49]), (0x50ef20,0x81c290,3,4,1,[10,50]),
        (0x81d610,0x81c290,0,6,0,[]), (0x81d610,0x81c290,3,6,0,[]),
        (0x81d610,0x81c290,3,6,1,[]),
    ):
        m.write(obj+0x1e20, old)
        m.write(obj+0x3104, 1)
        m.write(obj+0x2268, role)
        m.write(table+0x5f4, cb)
        m.write(table+0x6f0, 0x81c340 if role==3 else 0x81c3d0)
        events.clear()
        rolls[:] = draws
        m.call(entry, obj, new, 0, 1, 1)
        assert not rolls
        rows.append(dict(entry=f'{entry:X}',callback=f'{cb:X}',role=role,old=old,new=new,
                         draws=draws,events=events.copy()))
    # 80B950 伪装门和 81C340 的控制权判定分别位于创建前、震屏和通知后。
    for entry, old, controls, hidden in ((0x80b950,4,True,True),(0x81d610,6,False,False)):
        m.write(obj+0x1e20, old)
        m.write(table+0x6f0, 0x81c340)
        events.clear()
        m.call(entry, obj, 0, 0, 1, 1)
        rows.append(dict(entry=f'{entry:X}',old=old,new=0,controls=controls,hidden=hidden,
                         events=events.copy()))
    controls = True
    for enabled in (0,1):
        events.clear()
        m.write(obj+0x301d, enabled)
        m.call(0x81d430, obj)
        rows.append(dict(entry='81D430',enabled=enabled,events=events.copy()))
    return rows


def base_tables(pvf):
    """执行 50CCE4 的模式取值和 926BF3…926E61 的实表查找，保留原等级字段与 HP。"""
    from test_monster_health import OriginalHealth
    from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_EDI
    from exe_disasm import ROOT, load_pe
    raw, _, _, offset = load_pe(ROOT/'raw-exe/DNF.exe')
    results = []
    for mode, table, name, ids in (
        (6, 2, 'warroom', (2000, 2001, 2002)),
        (7, 3, 'chaos', (3000, 3001, 3002)),
        (3, 0, '', (1,)),
        (3, 1, 'summon', (11000,)),
    ):
        values = list(map(int, pvf.read(f'monster/{name}monsterbaseparameter.tbl').split()))
        rows = [values[i:i+11] for i in range(0, len(values), 11)]
        for dungeon in ids:
            m = OriginalHealth()
            # 43FBB0 在控制权测试中被替代，恢复原 DGN 类型判断。日志调用不参与返回值。
            m.cpu.mem_write(0x43fbb0, raw[offset(0x43fbb0):offset(0x43fbb0)+0x1b])
            m.write(0x107f5ac,m.tmp+0x40)
            m.cpu.mem_write(m.tmp+0x40,b'\xc3')
            w, area, scene, dgn = m.world,m.world+0x400,m.world+0x800,m.world+0xc00
            m.write(0x108bdd8,w)
            m.field(w+0x18,mode)
            m.write(w+0x28,dgn)
            m.write(dgn+0x1dc,10 if dungeon==11000 else 0)
            if mode in (6,7):
                m.write(w+(0x38 if mode==6 else 0x3c),area)
                m.write(area+(0x14 if mode==6 else 0x20),scene)
                m.write(scene+0x94,dgn)
                m.write(dgn+0x78,dungeon)
            m.cpu.reg_write(UC_X86_REG_EBP,m.stack+0x800)
            m.cpu.reg_write(UC_X86_REG_ESI,m.obj)
            m.cpu.reg_write(UC_X86_REG_EDI,m.mob)
            m.write(m.stack+0x808,34)
            m.execute(0x50cce4,0x50cd3e)
            sp=m.cpu.reg_read(UC_X86_REG_ESP)
            assert [m.read(sp+4*i) for i in range(3)] == [m.mob,m.attr,34]
            selected=m.read(sp+12)
            assert selected == (dungeon if mode in (6,7) else 0xffffffff)
            declared=0 if dungeon==11000 else table
            hp=m.base(rows,table,34,(32,38),dungeon=selected,declared=declared)
            assert hp==next(r[5] for r in rows if r[0]==(dungeon if table in (2,3) else 34))
            assert m.call(0x402180,m.attr)==34
            results.append(dict(mode=mode,dungeon=dungeon,level=34,declared=declared,table=table,hp=hp))
    return results
