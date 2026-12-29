"""在 Citris-60 原始资料和安装资料上重建男枪炮师学习范围、对象工厂和蓄力证据。"""
from collections import Counter
from pathlib import Path
from zipfile import ZipFile
import argparse
import json
import struct

from at_launcher_roster import SERVER, collect as roster, serialize as registry_files
from exe_disasm import ROOT, load_pe
from gunner_common_evidence import OriginalGameWindows, sha
from unicorn.x86_const import (UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_EIP,
                               UC_X86_REG_EBX, UC_X86_REG_EBP, UC_X86_REG_AL)

OUTPUT = ROOT / 'docs/pvf-script/evidence/gunner-launcher'


def cannon_data():
    """执行 6005D4…600633 的原 7 字节解码和分流，替代基类初始化和 ANI 装载。"""
    m = OriginalGameWindows()
    actor = m.manager
    addr = actor + 0x5000
    result = []
    for full in [False, True]:
        for life, ratio in [(251, 107), (345, 162), (777, 212)]:
            m.cpu.mem_write(actor, bytes(0x900))
            m.cpu.mem_write(addr, struct.pack('<BiH', full, life, ratio))
            m.write(0xFC5CB8, addr, 0)
            m.cpu.reg_write(UC_X86_REG_ESI, actor)
            m.cpu.reg_write(UC_X86_REG_EDI, addr)
            m.cpu.emu_start(0x6005D4, 0x600633, count=32)
            assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x600633
            result.append(dict(full=m.read(actor+0x87C), life=m.read(actor+0x880),
                               normal=m.read(actor+0x530), explosion=m.read(actor+0x884),
                               consumed=m.read(0xFC5CBC)))
    return result


def cannon_layers():
    """原 71B651 算登记位置，71B6D9 回跳，逐档检查实际循环次数。跳过图像装载和场景登记。"""
    m = OriginalGameWindows()
    base = m.manager + 0x5000
    m.cpu.reg_write(UC_X86_REG_EBP, base)
    result = []
    for grade in (0, 1, 2):
        m.write(0x114F90C, grade)
        m.write(base - 0x14, 0)
        before = []
        for _ in range(8):
            m.cpu.reg_write(UC_X86_REG_EBX, m.read(base - 0x14))
            m.cpu.emu_start(0x71B651, 0x71B657, count=2)
            before.append(m.cpu.reg_read(UC_X86_REG_AL))
            ip = 0x71B6D9
            for _ in range(12):
                m.cpu.emu_start(ip, 0x71B6F6, count=1)
                ip = m.cpu.reg_read(UC_X86_REG_EIP)
                if ip in (0x71B5C0, 0x71B6F6):
                    break
            assert ip in (0x71B5C0, 0x71B6F6)
            if ip == 0x71B6F6:
                break
        result.append(before)
    return result


def collect(server=SERVER):
    """复用同版本 6FD550 与 70B370 原映像探针。登记实际读取的附加范围，结束地址不含在内。"""
    rows, meta = roster(server, job=2)
    raw, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
    meta['ranges'].update({f'{a:X}..{b:X}':sha(raw[off(a):off(b)]) for a,b in (
        (0x4496A0,0x449700),(0x93CFE0,0x93D24C),(0x70F68E,0x70F79D),
        (0x4F0E10,0x4F0F3A),(0x4F5E90,0x4F5F03),(0x72B3F0,0x72B48B),(0x70B8C0,0x70B930),
        (0x705590,0x705641),(0x72894D,0x728BDB),(0x71A058,0x71A1B4),(0x71AABB,0x71AB01),
        (0x708E9F,0x708F3A),(0x709004,0x7091EC),(0x70BB1D,0x70BB89),(0x71BEA5,0x71BF68),
        (0x6003B0,0x6006EC),(0x4F8D60,0x4F8DE0),(0x4E43F0,0x4E46B0),
        (0x4FA3A0,0x4FA8F0),(0x944CEE,0x94508A),(0x6BE920,0x6BE9D0),(0x6B8C7C,0x6B9104))})
    with ZipFile(server) as z:
        for path in ['Handlers/PartyPvp/PeerNetworkHandlers.cs','Data/Character/CharacterStore.Skills.cs']:
            meta['server'][path] = sha(z.read('Citris60-Server/src/Citris60.Server/'+path))
    meta['callbacks'] = {f'{vt:X}+{i:X}': f'{struct.unpack_from("<I",raw,off(vt+i))[0]:X}'
                         for vt, offsets in [(0xDF2844,(0x2FC,)),(0xD7D4AC,(0x194,0x268,0x288,0x374))]
                         for i in offsets}
    meta['cannon_data'] = cannon_data()
    meta['groups'] = dict(Counter(r['group'] for r in rows))
    return rows, meta


def files(rows, meta):
    """记录整张男枪表，未开放项目保留原始上限，防止只扫非零普通列漏掉觉醒。"""
    return {OUTPUT.with_suffix(p.suffix):s for p,s in registry_files(rows, meta).items()}


if __name__ == '__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--server', type=Path, default=SERVER)
    parser.add_argument('--check', action='store_true')
    args=parser.parse_args()
    rows,meta=collect(args.server)
    for p,s in files(rows,meta).items():
        if args.check:
            assert p.read_text(encoding='utf8')==s, p
        else:
            p.write_text(s,encoding='utf8',newline='\n')
    print(meta['names'], meta['groups'], meta['growth'], meta['awakening'])
