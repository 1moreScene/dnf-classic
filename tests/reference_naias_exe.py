"""在同版私有映像执行冰奈斯的施法、受击和实际的相对创建坐标转换。"""
from itertools import product
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EIP
from reference_game_windows_exe import OriginalGameWindows


def original():
    """隔离公共状态、目标、世界和工厂出口，保留闩锁、概率、控制门及创建参数。"""
    m = OriginalGameWindows()
    table, obj, target, body, args = (m.manager + i for i in (0, 0x1000, 0x6000, 0xA000, 0xB000))
    m.write(obj, table)
    m.write(target, table)
    m.write(args + 4, args + 16)
    m.write(table + 0x2cc, 0x4FA8F0)
    m.write(table + 0xf0, 0x4086E0)
    m.write(obj + 0x15c, 71)
    m.write(obj + 0x1d8, 600)
    calls = {0x4FA3A0: ('create', 0), 0x4A8E70: ('controller', 0),
             0x402180: ('slot', 0), 0x92B830: ('roll', 0),
             0x8272D0: ('base', 0), 0x82B270: ('state_base', 4), 0x50A220: ('hit_base', 3)}
    for slot, name, argc in ((0x23c,'state',0),(0x100,'ani',0),(0x98,'x',0),(0x9c,'y',0),
                             (0xa0,'z',0),(0xcc,'right',0),(0x174,'retired',0),(0x68,'world',0),
                             (0x2c,'active',1),(0x1d8,'int',1),(0x6f0,'sound',0)):
        pc = m.stop + 0x100 + slot * 4
        m.write(table + slot, pc)
        calls[pc] = name, argc
    values = dict(state=8, ani=body, x=403, y=286, z=40, right=1, retired=0, world=1, active=1,
                  controller=1, slot=1, roll=0, int=5)
    other = dict(x=627, y=301, right=1)
    creations = []
    markers = []

    def record(cpu, pc, size, data):
        """采集 4FA3A0 的实参，区分 +2430 目标和施法者，基类回调只记录顺序。"""
        name, _ = calls[pc]
        sp = cpu.reg_read(UC_X86_REG_ESP)
        me = cpu.reg_read(UC_X86_REG_ECX)
        if name == 'create':
            assert m.read(sp+4) == obj
            creations.append([m.read(sp+4*i) for i in range(2,13)])
        if name == 'active':
            assert m.read(sp+4) == 0x11
        if name == 'int':
            assert m.read(sp+4) == 0
        if name.endswith('base') or name == 'roll':
            markers.append(name)
        value = other.get(name) if me == target and name in other else values.get(name, 1)
        cpu.reg_write(UC_X86_REG_EAX, value)

    for pc, (_, argc) in calls.items():
        m.cpu.mem_write(pc, bytes([0xc2, 4 * argc, 0]))
        m.cpu.hook_add(UC_HOOK_CODE, record, begin=pc, end=pc)

    def run(pc, *params):
        """每次必须从原入口正常退栈，不能以模拟器指令限额代替返回。"""
        m.call(pc, obj, *params)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop

    run(0x8242E0)
    assert m.read(obj + 0x30ac) == 5
    casts, hits = [], []
    for index, slot, right, control, present in product((600,60006,60103), (0,1,2), range(2), range(2), range(2)):
        values.update(slot=slot, controller=control, right=right)
        m.write(obj + 0x1d8, index)
        m.write(obj + 0x2430, target if present else 0)
        m.write(args+16, slot)
        m.write(obj + 0x30a8, 1)
        creations.clear()
        markers.clear()
        run(0x82BA20, 8, args, 0, 0)
        states = []
        for frame in (0, 1, 2, 1):
            m.write(body+0xf8, frame)
            run(0x827450)
            states.append([frame, len(creations), m.read(obj + 0x30a8)])
        assert markers == ['state_base'] + ['base']*4
        casts.append(dict(index=index, slot=slot, right=right, control=control, present=present,
                          states=states, objects=creations.copy()))
    for control, active, same, roll, stuck in product(range(2),range(2),range(2),(0,4,5,99),range(2)):
        values.update(active=active, controller=control, right=1, roll=roll)
        other['right'] = same
        creations.clear()
        markers.clear()
        run(0x824350, target, 0, stuck)
        assert markers[-1] == 'hit_base'
        hits.append(dict(control=control,active=active,same=same,roll=roll,stuck=stuck,
                         draws=markers.count('roll'),objects=creations.copy()))
    return dict(casts=casts, hits=hits)
