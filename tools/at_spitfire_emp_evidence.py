"""隔离外部网络、资源和角色，复跑 Citris-60 的 EMP 创建参数、控制权与计时器。"""
import json
import struct
import zipfile

from gunner_common_evidence import (Archive, ROOT, load_pe, original_pvf, registered_constructors,
                                    registry, sha, UC_X86_REG_ESI, UC_X86_REG_EBP, UC_X86_REG_ESP)
from reference_passive_action import PassiveActionMachine


def probe(control, right, duration):
    """用不同的技能输入和坐标执行父物件装配及 +2CC，截取真正的 15h 序列化参数。"""
    m = PassiveActionMachine()
    obj = m.obj
    virtual, phys, ints, clip, payload, buf = [obj + x for x in range(0x10000, 0x16000, 0x1000)]
    m.write(obj, virtual)
    m.write(obj + 0xc8, phys)
    m.write(phys, phys + 0x100)
    m.write(phys + 0x100, phys + 0x200)
    m.write(phys + 0x20c, m.stop + 0x900)
    m.stub(m.stop + 0x900, 2)
    m.write(obj + 0x208, ints)
    m.write(ints, -100, -1500)
    m.write(obj + 0xd8, clip)
    m.write(0xfc5cac, 0x1000, buf, 0)
    m.write(virtual + 0x2cc, m.read(0xd81f1c + 0x2cc))
    for slot, argc, result in [(0x1a4, 1, 0), (0x174, 0, 0), (0x68, 0, 1), (0xcc, 0, right),
                               (0x98, 0, 325), (0x9c, 0, 245), (0xa0, 0, 0), (0x80, 1, clip),
                               (0x104, 10, 0), (0x118, 4, 0)]:
        address = m.stop + 0x400 + slot
        m.write(virtual + slot, address)
        m.stub(address, argc, argc, result=result)
    for addr, argc in [(0x4a9d80, 2), (0x4aa9e0, 4), (0x4ba080, 1),
                       (0xadaf80, 1), (0xad6f00, 1), (0xadb2a0, 1)]:
        m.stub(addr, argc)
    m.stub(0x4a8e70, 0, result=control)
    m.stub(0x4fa3a0, 0, 12)
    m.stub(m.stop + 0x3a0, 0, result=600)
    m.write(virtual + 0xa0, m.stop + 0x3a0)
    m.cpu.mem_write(payload, struct.pack('<4fHBHH', 113., 223.75, 337.5, 449.25,
                                         2000, 17, 133, duration))
    m.call(0x664030, obj, payload, 23)
    staged = m.cpu.mem_read(buf, m.read(0xfc5cb4)).hex()
    if control:
        m.write(virtual + 0xa0, m.stop + 0x4a0)
        m.call(0x663910, obj, 3, 0, 0, 0)
        m.cpu.reg_write(UC_X86_REG_ESI, obj)
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack + 0x100)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.run(0x66539d, 0x66542d)
    children = []
    for pc, _, args in m.log:
        if pc == 0x4fa3a0:
            assert args[0] == obj and args[7] == 0 and args[10:] == [0, 0]
            data = m.cpu.mem_read(args[9], args[8]).hex() if args[8] else ''
            children.append(dict(index=args[1], parameter=args[2], position=args[3:6],
                                 direction=args[6], size=args[8], data=data))
    return dict(control=control, right=right, duration=duration, staged=staged, children=children)


def timer(optional):
    """比较空附加区和显式调用 665BB0 这两个入口对 22279 原计时器的影响。"""
    m = PassiveActionMachine()
    base = m.obj + 0x87c
    m.call(0xb2fa10, base)
    m.call(0xb2fb10, base)
    if optional:
        m.write(m.obj + 0x1000, 40000)
        m.stub(0x4a9d80, 2)
        m.call(0x665bb0, m.obj, m.obj + 0x1000, 2)
    return {str(t): m.call(0xb2faa0, base, t) & 0xff for t in [0, 1, 39999, 40000, 40001, 70000]}


def impact(stuck):
    """用真实 665C70 检查 STUCK 分支。仅隔离分配、场景、目标属性、声音与基础命中回调。"""
    m = PassiveActionMachine()
    virtual, target, effect = (m.obj + off for off in (0x10000, 0x11000, 0x12000))
    m.write(m.obj, virtual)
    m.write(target, virtual)
    for offset, result in [(0xcc, 0), (0x98, 427), (0x9c, 244), (0xa0, 13), (0xf0, 121)]:
        address = m.stop + 0x400 + offset
        m.write(virtual + offset, address)
        m.stub(address, 0, result=result)
    m.stub(0x401e80, 0, 1, result=effect)
    m.stub(0xade260, 3, 3, receiver=True)
    m.stub(0x4a1690, 3, 3, receiver=True)
    m.stub(0x51f090, 7, 7)
    m.stub(0x4aa6d0, 3, 3)
    pose = m.read(0xd248f4 + 0x8c)
    direction = m.read(0xd248f4 + 0xc8)
    m.stub(pose, 3, 3)
    m.stub(direction, 1, 1)
    m.call(0x665c70, m.obj, target, 0, stuck)
    call = {addr: args for addr, _, args in m.log}
    assert call[0x4aa6d0] == [target, 0, stuck]
    if not stuck:
        assert call[0x51f090] == [m.obj, 2, 0, effect, target, 0, 0]
        assert call[0xade260] == [0xdbff18, 1, 0]
    return dict(stuck=stuck, position=call.get(pose), direction=call.get(direction))



def discharge():
    """执行 664F08 的上盖、B2FA40 与 B2FAA0，隔离相机、随机美术和实际创建。"""
    m = PassiveActionMachine()
    o = m.obj
    table, clip, clock, link, head = [o + off for off in range(0x14000, 0x19000, 0x1000)]
    m.write(o, table)
    m.write(head, link)
    m.write(link, head, 0, 0, clip)
    m.write(o + 0xe0, head)
    m.write(table + 0x80, m.stop + 0x400)
    m.write(table + 0x104, m.stop + 0x500)
    m.stub(m.stop + 0x400, 1, 1, result=clip)
    m.stub(m.stop + 0x500, 10, 10)
    m.stub(0x4a8e70, 0, result=1)
    m.stub(0x92b830, 0, result=1)
    m.cpu.mem_write(0xbc3b90, b'\xa1' + struct.pack('<I', clock) + b'\xc3')
    m.skip(0x665068, 0x665314)
    m.call(0x6635d0, o)
    m.call(0xb2fa10, o + 0x8ec)
    m.cpu.reg_write(UC_X86_REG_ESI, o)
    m.cpu.reg_write(UC_X86_REG_EBP, m.stack + 0x100)
    m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
    phases = []
    for t in [0, 200, 400, 401, 580] + [581 + k * 180 for k in range(16)]:
        m.write(clock, t)
        m.run(0x664f08, 0x665662)
        y, = struct.unpack('<i', m.cpu.mem_read(link + 0x14, 4))
        phases.append([t, y, m.read(o + 0x8fc), m.cpu.mem_read(o + 0x892, 1)[0]])
    m.write(clip + 0xf8, 1)
    m.run(0x665314, 0x66539d)
    return phases


def detach(control):
    """保留 +168 的父链变更、+2B8 的真实递归及同根比较，隔离属性、RTTI 和析构器。"""
    m = PassiveActionMachine()
    p = m.obj
    body, owner, role, other = (p + off for off in range(0x10000, 0x14000, 0x1000))
    caster, stranger, child, twin = (p + off for off in range(0x14000, 0x18000, 0x1000))
    m.write(p, owner)
    m.write(twin, owner)
    m.write(p + 0x528, caster)
    m.write(caster, role)
    m.write(stranger, other)
    m.write(child, body)
    for v in [body, owner]:
        for slot in [0x198, 0x2b8, 0x364]:
            m.write(v + slot, m.read(0xd822b4 + slot))
    m.write(owner + 0x2c, m.stop + 0x300)
    m.write(role + 0x2b8, m.stop + 0x400)
    m.write(other + 0x2b8, m.stop + 0x500)
    m.write(body + 0x170, m.stop + 0x600)
    m.stub(m.stop + 0x300, 1, result=1)
    m.stub(m.stop + 0x400, 0, result=caster)
    m.stub(m.stop + 0x500, 0, result=stranger)
    m.stub(m.stop + 0x600, 1, 1)
    m.stub(0x4a8e70, 0, result=control)
    m.stub(0xc5ba03, 0, 5, result=p)
    m.skip(0x4ada25, 0x4adb77)
    m.skip(0x4adbc1, 0x4adf45)
    m.skip(0x4aa372, 0x4aa4fd)
    results = []
    for index, table in [(22279, 0xd829e4), (22280, 0xd822b4), (22281, 0xd8264c)]:
        for mode in ('parent', 'same', 'other'):
            m.log.clear()
            m.write(twin + 0x528, stranger if mode == 'other' else caster)
            m.write(child + 0x528, p if mode == 'parent' else twin)
            m.call(m.read(table + 0x168), child, p)
            results.append(dict(control=control, index=index, source=mode,
                                reparent=m.read(child + 0x528) == caster,
                                destroy=any(pc == m.stop + 0x600 for pc, _, _ in m.log)))
    return results


OUTPUT = ROOT / 'docs/pvf-script/evidence/at_spitfire_emp.json'


def evidence():
    """记录原始脚本、运行脚本对应项、各入口、对象虚表和中继版本。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    ranges = [(0x602630, 0x6029e7), (0x6635d0, 0x665daf), (0x719a1d, 0x719ba7),
              (0x4fa3a0, 0x4fa60d), (0x4fa8f0, 0x4faa3e), (0x944ff1, 0x945011),
              (0xb2fa10, 0xb2fb19), (0x5d3020, 0x5d32e0), (0x4ba080, 0x4ba100),
              (0x4adb6f, 0x4adbc1), (0x43ed20, 0x43ee57), (0x4aa360, 0x4aa4f6)]
    source = original_pvf()
    client = Archive.open(ROOT / 'dnf-client/Script.pvf')
    constructors = registered_constructors(source)
    files = {e['path'] for table, ids in [('skill/atgunnerskill.lst', [98]),
                                           ('passiveobject/passiveobject.lst', range(22278, 22282))]
             for e in registry(source, table) if e['id'] in ids}
    files.update(path for path in source.by_path if path.startswith((
        'passiveobject/character/gunner/animation/empstorm/',
        'passiveobject/character/gunner/attackinfo/emp_bomb',
        'passiveobject/character/gunner/attackinfo/emplightninghit',
        'passiveobject/character/gunner/particle/empstormexp',
        'character/gunner/effect/animation/empstorm/effect_emp_lightning')))
    scripts = {}
    for path in sorted(files):
        data = source.read(path)
        assert data == client.read(path), path
        scripts[path] = sha(data)
    table = {}
    for index, virtual in enumerate([0xd81f1c, 0xd829e4, 0xd822b4, 0xd8264c], 22278):
        constructor, = [key for key, ids in constructors.items() if index in ids]
        table[str(index)] = dict(ctor=constructor, vtable=hex(virtual), slots={
            hex(slot): hex(struct.unpack_from('<I', raw, offset(virtual + slot))[0])
            for slot in (0x164, 0x168, 0x18c, 0x194, 0x238, 0x268, 0x2cc, 0x374)})
    from pathlib import Path
    path = Path.home() / 'Downloads/源码/Citris60-Server-src-20261206.zip'
    with zipfile.ZipFile(path) as z:
        relay = z.read('Citris60-Server/src/Citris60.Server/Net/PeerRelayServer.cs')
    return dict(exe=sha(raw), pvf=sha(source.data), relay=dict(file=path.name, sha256=sha(relay)),
                calls={f'{start:08X}-{stop:08X}': sha(raw[offset(start):offset(stop)])
                       for start, stop in ranges},
                methods=table, scripts=scripts,
                launches=[probe(control, right, duration) for control, right, duration in
                          [(False, True, 20000), (True, True, 20000), (True, False, 6123)]],
                timers=dict(no_data=timer(False), simulated_40000=timer(True)),
                discharge=discharge(), detach=detach(True) + detach(False),
                hits=[impact(stuck) for stuck in [False, True]])


if __name__ == '__main__':
    OUTPUT.write_text(json.dumps(evidence(), indent=2, ensure_ascii=False) + '\n')
