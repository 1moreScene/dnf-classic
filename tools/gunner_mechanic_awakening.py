"""核对 Citris-60 机械战神的学习入口、脚本、对象成员、血量门以及同队机器人名单。"""
import hashlib
import json
import os
import re
import struct
import sys
import zipfile
from pathlib import Path

from exe_disasm import ROOT, load_pe
from item_script_research import decode, registry

sys.path.insert(0, str(ROOT / "tests"))
from reference_game_windows_exe import OriginalGameWindows
from reference_ani import parse as animation
from reference_pvf import Archive, CITRIS_SHA256, WIDE_SHA256
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP

EVIDENCE = ROOT / 'docs/pvf-script/evidence/gunner-mechanic-awakening.json'
RANGES = (
    (0x6FD4A0, 0x6FD4C6), (0x6FDC40, 0x6FDE24), (0x7112B5, 0x7113B7),
    (0x71EDBA, 0x71EFC8), (0x723E56, 0x723EE0), (0x6730E0, 0x67317D),
    (0x6731C0, 0x673650), (0x673650, 0x673898), (0x673AC0, 0x673DE0),
    (0x673DE0, 0x674310), (0x674310, 0x674594), (0x7CBFB0, 0x7CC029),
    (0x7CC980, 0x7CCB60), (0x7CCD20, 0x7CCFF0), (0x7CD930, 0x7CDB90),
    (0x7CDF40, 0x7CE140), (0xDD4D28, 0xDD4D54),
    (0x501820, 0x501979), (0x50B180, 0x50B224), (0x5009D0, 0x500A28),
    (0x501C80, 0x501D15), (0x5086C0, 0x50870D), (0x508ADF, 0x508AFE), (0x509714, 0x509788),
    (0x508F05, 0x508F76), (0x5065B0, 0x506662), (0xE2D06C, 0xE2D728)
)


def digest(body):
    """记录逐项原始字节哈希，避免解码后比较时漏掉差异。"""
    return hashlib.sha256(body).hexdigest()


def original_calls():
    """执行原程序的 22228 字段解析、68 血量门和 6FD4A0，外部状态查询由测试对象提供。"""
    m = OriginalGameWindows()
    table, actor, data = m.manager, m.manager + 4096, m.manager + 0x9000
    m.write(actor, table)
    m.cpu.mem_write(0x4A9D80, b'\xc2\x08\x00')
    punch = []
    for triple in [(120, 700, 8), (103, 489, 3), (65534, 32768, 215)]:
        m.cpu.mem_write(data, struct.pack('<HHB', *triple))
        m.call(0x673100, actor, data, 5)
        values = [m.read(actor + n) for n in (0x880, 0x884, 0x8A8)]
        assert values == list(triple)
        punch.append(values)
    robots = [i for i in range(60000, 60050) if m.call(0x6FD4A0, 0, i) & 0xff]
    assert robots == [m.read(i) for i in range(0xDD4D28, 0xDD4D54, 4)]

    def stop(cpu, address, size, user):
        """在未达到触发条件的返回路径停机，保留真实 x87 比较。"""
        cpu.emu_stop()

    m.cpu.hook_add(UC_HOOK_CODE, stop, begin=0x6FDE1F, end=0x6FDE1F)
    m.write(table + 0x240, m.stop + 0x100, m.stop + 0x200)
    m.write(table + 0x6A0, m.stop + 0x300)
    m.cpu.mem_write(m.stop + 0x300, b'\xc2\x04\x00')
    checks = []
    for threshold in (25, 40):
        for hp in (threshold * 10 - 1, threshold * 10, threshold * 10 + 1):
            for pc, value, ret in ((m.stop + 0x100, hp, b'\xc3'), (m.stop + 0x200, 1000, b'\xc3'),
                                   (0x562570, threshold, b'\xc2\x08\x00')):
                m.cpu.mem_write(pc, b'\xb8' + struct.pack('<I', value) + ret)
                m.cpu.ctl_remove_cache(pc, pc + 8)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
            m.cpu.reg_write(UC_X86_REG_ESI, actor)
            m.cpu.emu_start(0x6FDC9B, 0x6FDCF4, count=100)
            pc = m.cpu.reg_read(UC_X86_REG_EIP)
            assert pc in (0x6FDCF4, 0x6FDE1F) and (pc == 0x6FDCF4) == (hp <= threshold * 10)
            checks.append([threshold, hp, 1000, pc == 0x6FDCF4])
    # 71EDBA 到 71EDEA 的开关门，+D8 指向实际本体动画，4A8E70 由测试席位提供。
    for addr in (0x720F07, 0x71EECE):
        m.cpu.hook_add(UC_HOOK_CODE, stop, begin=addr, end=addr)
    frames = []
    m.write(actor + 0xD8, data)
    for mark in (0, 1):
        for frame in (3, 4, 7):
            for controller in (0, 1):
                m.write(actor + 0x394C, mark)
                m.write(data + 0xF8, frame)
                m.cpu.mem_write(0x4A8E70, bytes([0xB0, controller, 0xC3]))
                m.cpu.ctl_remove_cache(0x4A8E70, 0x4A8E73)
                m.cpu.reg_write(UC_X86_REG_ESI, actor)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.cpu.emu_start(0x71EDBA, 0x71EDEA, count=64)
                pc = m.cpu.reg_read(UC_X86_REG_EIP)
                expected = 0x720F07 if mark or frame < 4 else (0x71EDEA if controller else 0x71EECE)
                assert pc == expected, (mark, frame, controller, hex(pc))
                frames.append([mark, frame, controller, hex(pc)])
    # 6FDD2A…6FDDBA 使用原五次调用的顺序，仅用预定输入替换 92B830 的返回值。
    launches = []
    m.cpu.mem_write(0x92B830, b'\xc3')

    def draw(cpu, address, size, user):
        """每次进入原随机接口时提供一项输入值。"""
        cpu.reg_write(UC_X86_REG_EAX, next(values))

    m.cpu.hook_add(UC_HOOK_CODE, draw, begin=0x92B830, end=0x92B830)
    for seq, expect in [([0]*5, [25, 25, 40, 1, 3]), ([49, 99, 1, 3, 119], [74, 74, 99, 0, 2]),
                        ([17, 68, 21, 90, 66], [42, 43, 46, 0, 3])]:
        values = iter(seq)
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
        m.cpu.emu_start(0x6FDD2A, 0x6FDDBA, count=128)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x6FDDBA
        launch = list(struct.unpack('<HHHBB', m.cpu.mem_read(m.stack - 0x10, 8)))
        assert launch == expect
        launches.append([seq, launch])
    # 7CCAF0 的父类更新、装入动画、专用曲检查与模式请求作为边界，原调用决定是否执行。
    modes = []
    m.cpu.mem_write(0x50B180, b'\xc3')
    m.cpu.mem_write(0x7CC8E0, b'\xb0\x01\xc3')
    m.write(table + 0x3B0, m.stop + 0x400)
    m.write(table + 0x104, m.stop + 0x500)
    m.write(table + 0x618, m.stop + 0x600)
    m.cpu.mem_write(m.stop + 0x400, b'\xc2\x04\x00')
    m.cpu.mem_write(m.stop + 0x500, b'\xc2\x28\x00')
    m.cpu.mem_write(m.stop + 0x600, b'\x8b\x44\x24\x04\x89\x81\xdc\x22\0\0\xc2\x04\0')
    for mode in (0, 13, 24):
        m.write(actor + 0x22DC, mode)
        m.call(0x7CCAF0, actor)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
        actual = m.read(actor + 0x22DC)
        assert actual == (mode or 24)
        modes.append([mode, actual])
    # 674310 取受体的控制权、+30C 和伤害类型，采集传给状态四的全部五项。
    victim = m.manager + 0x7000
    m.write(victim, table)
    m.write(table + 0xA0, m.stop + 0x700)
    m.write(table + 0x30C, m.stop + 0x800)
    m.write(table + 0x338, m.stop + 0x900)
    m.write(victim + 0x49E, 1)
    m.cpu.mem_write(0xC5BA03, b'\x8b\x44\x24\x04\xc3')
    m.cpu.mem_write(0x407070, b'\xc2\x04\x00')
    reactions = []

    def append(cpu, address, size, user):
        """截获原 407070 的整数指针入参，不执行容器分配或目标状态机。"""
        args.append(m.read(m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)))

    m.cpu.hook_add(UC_HOOK_CODE, append, begin=0x407070, end=0x407070)
    for mark in (0x67444B, 0x674460, 0x674612):
        m.cpu.hook_add(UC_HOOK_CODE, stop, begin=mark, end=mark)
    for stuck, local, eligible, damage, z, direction, lift, push, expected in [
        (1, 1, 1, 0, 0, 1, 120, 700, []),
        (0, 0, 1, 0, 0, 1, 120, 700, []),
        (0, 1, 0, 0, 0, 1, 120, 700, []),
        (0, 1, 1, 2, 0, 1, 120, 700, []),
        (0, 1, 1, 3, 0, 1, 120, 700, []),
        (0, 1, 1, 0, 3, 1, 120, 700, [1, 0, 0, 700, 117]),
        (0, 1, 1, 1, 76, 0, 103, 489, [0, 0, 0, 489, 30]),
        (0, 1, 1, 1, 73, 1, 103, 489, [1, 0, 0, 489, 30]),
    ]:
        args = []
        m.write(actor + 0x880, lift, push)
        m.write(victim + 0x4A0, damage)
        for addr, value, ret in (
            (0x4A8E70, local, b'\xc3'),
            (m.stop + 0x700, z, b'\xc3'),
            (m.stop + 0x800, eligible, b'\xc2\x08\x00'),
            (m.stop + 0x900, direction, b'\xc2\x04\x00'),
        ):
            m.cpu.mem_write(addr, b'\xb8' + struct.pack('<I', value) + ret)
            m.cpu.ctl_remove_cache(addr, addr + 8)
        m.call(0x674310, actor, victim, 0, stuck)
        pc = m.cpu.reg_read(UC_X86_REG_EIP)
        assert pc == (0x674612 if stuck else 0x67444B if expected else 0x674460), hex(pc)
        if expected:
            assert m.read(m.cpu.reg_read(UC_X86_REG_ESP)) == 4
        assert args == expected, args
        reactions.append([stuck, local, eligible, damage, z, direction, lift, push, args])
    return dict(gaebolg_fields=punch, robots=robots, hp_gate=checks, reactions=reactions,
                cast_frames=frames, spirit_launch=launches, spirit_mode=modes)


def spirit_directions(sight):
    """执行 60019 实际虚表的 501C80 → 5086C0 → 5065B0，比较空攻击种类的两种内存布局。"""
    m = OriginalGameWindows()
    table, obj, source, scene, gap = (m.manager + i for i in (0, 0x1000, 0x6000, 0x7000, 0x8000))
    walk, choose = [m.read(0xE2D06C + i) for i in (0x6B8, 0x658)]
    assert (walk, choose) == (0x501C80, 0x5086C0)
    m.write(obj, table)
    m.write(obj + 0xD4, scene)
    m.write(scene + 0x114, scene)
    m.write(scene + 0x40, scene)
    m.write(obj + 0x242C, source)
    m.write(obj + 0x2558, sight)
    m.write(table + 0x658, choose)
    m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x4A8E70, bytes.fromhex('b801000000c3'))
    for slot, code in [
        (0x23C, '31c0c3'), (0x618, '8b4424048981dc220000c20400'),
        (8, 'a1' + gap.to_bytes(4, 'little').hex() + 'c20800'),
        (0xE8, 'b801000000c3'), (0xEC, 'b803000000c3'),
    ]:
        ptr = m.stop + 0x100 + slot * 8
        m.write(table + slot, ptr)
        m.cpu.mem_write(ptr, bytes.fromhex(code))

    def stop(cpu, address, size, user):
        """在原 501D15 第一次读取输出轴之前截取结果，跳过后续随机移动间隔。"""
        cpu.emu_stop()

    m.cpu.hook_add(UC_HOOK_CODE, stop, begin=0x501D15, end=0x501D15)
    rows = []
    for vector in (0, source):
        m.write(obj + 0x2610, vector, vector)
        for distance in (sight // 2 - 1, sight // 2, sight // 2 + 1):
            m.write(obj + 0x22DC, 24)
            m.write(gap, distance)
            m.call(walk, obj)
            assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x501D15
            frame = m.cpu.reg_read(UC_X86_REG_EBP)
            axes = [m.read(frame - 8), m.read(frame - 4)]
            mode = m.read(obj + 0x22DC)
            assert axes == [4, 4] and mode == (24 if distance > sight / 2 else 13), (axes, mode)
            rows.append(dict(allocated=bool(vector), distance=distance, mode=mode, axes=axes))
    return rows


def evidence():
    """核对本地原归档、实际装载的宽屏归档、男女导师和同版服务端学习公式。"""
    path = os.environ.get('CITRIS_CLIENT') or json.loads((ROOT / 'config/sources.local.json').read_text())['client']
    source = Archive.open(Path(path) / 'Script.pvf')
    assert digest(source.data) == CITRIS_SHA256
    index = {r['id']: r['path'] for r in registry(source, 'skill/gunnerskill.lst') if r['id'] in (67, 68, 183)}
    assert len(index) == 3
    female = {r['id']: r['path'] for r in registry(source, 'skill/atgunnerskill.lst') if r['id'] in index}
    female_chr = 'character/gunner/atgunner.chr'
    female_text = ' '.join(decode(source.read(female_chr))[1].split())
    female_grow = female_text.split('[growtype 4]', 1)[1].split('[growtype 5]', 1)[0]
    female_grant = list(map(int, female_grow.split('[awakening skill]', 1)[1].split('[/awakening skill]', 1)[0].split()))
    assert female_grant[0] != 68

    rows = {}
    for n, p in index.items():
        body = ' '.join(decode(source.read(p))[1].split())
        base = re.search(r'\[growtype maximum level\] ([\d ]+)', body)[1]
        second = re.search(r'\[second growtype maximum level\] ([\d ]+)', body)
        rows[n] = dict(path=p, growtype_3=int(base.split()[3]),
                       awakening_1=int(second[1].split()[6]) if second else None,
                       kind=re.search(r'\[type\] `\[(\w+)\]`', body)[1],
                       group=int(re.search(r'\[skill class\] (\d+)', body)[1]))
    assert rows[67]['awakening_1'] == 20 and rows[68]['awakening_1'] == 10
    assert rows[67]['growtype_3'] == rows[68]['growtype_3'] == 0
    assert rows[183]['kind'] == 'passive' and rows[183]['group'] == 4
    chr_path = 'character/gunner/gunner.chr'
    chr_data = ' '.join(decode(source.read(chr_path))[1].split())
    grow = chr_data.split('[growtype 4]', 1)[1].split('[growtype 5]', 1)[0]
    grants = list(map(int, grow.split('[skill]', 1)[1].split('[/skill]', 1)[0].split()))
    grants = dict(zip(grants[::2], grants[1::2]))
    assert grants[183] == 5
    awakened = list(map(int, grow.split('[awakening skill]', 1)[1].split('[/awakening skill]', 1)[0].split()))
    assert awakened == [68, 1]
    npcs = {}
    common = {}
    missing = []
    for row in registry(source, 'npc/npc.lst'):
        if row['path'].lower() not in source.by_path:
            missing.append(row['path'])
            continue
        raw = source.read(row['path'])
        if b'[skill]' not in raw.lower():
            continue
        text = ' '.join(decode(raw)[1].split()).lower()
        for block in re.findall(r'\[skill\] `\[gunner\]` (.*?) \[/skill\]', text):
            found = sorted(set(map(int, re.findall(r'\d+', block))) & set(index))
            if found:
                npcs[row['path']] = found
        for block in re.findall(r'\[skill\] `\[common\]` (.*?) \[/skill\]', text):
            found = sorted(set(map(int, re.findall(r'\d+', block))) & set(index))
            if found:
                common[row['path']] = found
    assert common['npc/seria.npc'] == common['npc/seria_tutorial.npc'] == [183]
    assert npcs['npc/kiri.npc'] == [67, 68]
    assert not any(183 in v for v in npcs.values())
    paths = [chr_path, *common, 'skill/gunnerskill.lst', 'npc/npc.lst', *index.values(), *npcs,
             'monster/gunner/robot/fightingspirit.mob', 'monster/gunner/robot/particle/rx78_boom.ptl',
             'passiveobject/character/gunner/gaebolgpunch.obj', 'data/skill/gunner.sd',
             'passiveobject/character/gunner/attackinfo/gaebolgpunch.atk',
             'character/gunner/animation/gaebolgpunch.ani', 'character/gunner/effect/animation/gaebolgpunch.ani',
             'character/gunner/effect/animation/gaebolgpunchclick.ani']
    paths.extend('passiveobject/character/gunner/animation/gaebolgpunch' + s + '.ani'
                 for s in ('', 'gate', 'gatedodge', 'hit', 'hiteffect', 'shoot', 'electric'))
    paths.extend([female_chr, 'skill/atgunnerskill.lst', 'passiveobject/common/animation/earthquake.ani'])
    paths.extend('monster/gunner/robot/fightingspirit_ani/' + name + '.ani'
                 for name in ('stay', 'move', 'damage1', 'damage2', 'effect'))
    motions = {}
    for p in paths:
        if not p.endswith('.ani'):
            continue
        ani = animation(source.read(p))
        delays = []
        boxes = []
        flips = []
        for frame, f in enumerate(ani['frames']):
            boxes.extend([frame, *v['value']['value']] for v in f['boxes'] if v['code'] == 15)
            for v in f['parameters']:
                if v['code'] == 12:
                    delays.append(v['value']['value'])
                elif v['code'] == 24:
                    flips.append([frame, v['value']['value']])
        motions[p] = dict(frame_count=len(ani['frames']), delays=delays, attack_boxes=boxes, flips=flips)
    assert len(motions['passiveobject/character/gunner/animation/gaebolgpunchhit.ani']['attack_boxes']) == 2
    assert not any(row['attack_boxes'] for p, row in motions.items() if 'fightingspirit_ani' in p)
    mob = ' '.join(decode(source.read('monster/gunner/robot/fightingspirit.mob'))[1].split())
    assert '[attack kind] [/attack kind]' in mob
    sight = int(re.search(r'\[sight\] (\d+)', mob)[1])
    files = {p: digest(source.read(p)) for p in paths}
    sd = decode(source.read('data/skill/gunner.sd'))[1]
    offsets = dict(re.findall(r'`(gp [^`]+)`\s+([-.\d]+)', sd))
    del source
    client = Archive.open(ROOT / 'dnf-client/Script.pvf')
    assert digest(client.data) == WIDE_SHA256
    for p in files:
        assert digest(client.read(p)) == files[p], p
    del client
    exe, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
    anchors = {f'{a:08X}..{b:08X}': digest(exe[off(a):off(b)]) for a, b in RANGES}
    src = Path(os.environ.get('CITRIS_SERVER_ZIP', Path.home() / 'Downloads/源码/Citris60-Server-src-20261206.zip'))
    with zipfile.ZipFile(src) as z:
        server = z.read('Citris60-Server/src/Citris60.Server/Rules/World/CharacterGrowthAndSkills.cs')
        assert b'character.GrowType * 2 + character.AwakeningType - 1' in server
    return dict(exe=digest(exe), original=CITRIS_SHA256, client=WIDE_SHA256, CharacterGrowthAndSkills=digest(server),
                entries=rows, female=female, female_grant=female_grant, teachers=npcs, common=common,
                grants=grants, awakening=awakened, missing_npc=missing, gp=offsets,
                files=files, motions=motions, ranges=anchors, isolated=original_calls(),
                spirit_sight=sight, spirit_directions=spirit_directions(sight))


if __name__ == '__main__':
    EVIDENCE.write_text(json.dumps(evidence(), ensure_ascii=False, indent=2) + '\n')
