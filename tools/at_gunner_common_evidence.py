"""从 Citris-60 读取女枪未转职列，执行两个角色共用的枪口位置以及增益选层和音效分支。"""
import json
import struct
from gunner_common_evidence import (Archive, OriginalGameWindows, ROOT, load_pe, original_pvf,
                                    scope, sha)
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI)


def samples():
    """传入外部的武器、角色状态、朝向和零坐标，调用原本的查表和坐标计算函数。"""
    m = OriginalGameWindows()
    actor, out = m.manager + 0x1000, m.manager + 0x9000
    m.write(actor, m.manager)
    for slot, code in [(0x644, '8b4120c3'), (0xcc, '8b4124c3'), (0x98, '31c0c3'),
                       (0x9c, '31c0c3'), (0xa0, '31c0c3')]:
        m.write(m.manager + slot, m.stop + slot)
        m.cpu.mem_write(m.stop + slot, bytes.fromhex(code))
    m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))

    def branch(start, end, skill):
        """保留原性别、技能分支，并核查是否抵达预期的消费点。"""
        m.cpu.reg_write(UC_X86_REG_ESI, actor)
        m.cpu.reg_write(UC_X86_REG_EAX, skill)
        m.cpu.emu_start(start, end, count=25)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end
        return m.cpu.reg_read(UC_X86_REG_EAX)

    rows = []
    for job in (2, 5):
        m.write(actor + 0x2414, int(job == 5))
        resources = {}
        for key, start, end, skill in [('silver', 0x719C2B, 0x719C3F, 30),
                                       ('jump', 0x719FF2, 0x719C3F, 33),
                                       ('slide', 0x719FF2, 0x719C3F, 37),
                                       ('layer', 0x7175C0, 0x7175D4, 33)]:
            address = branch(start, end, skill)
            resources[key] = bytes(m.cpu.mem_read(address, 128)).decode('utf-16le', 'replace').split('\0')[0]
        branch(0x71C889, 0x71C8A1, 37)
        resources['slide_offset'] = [struct.unpack('<i', struct.pack('<I', m.cpu.reg_read(r)))[0]
                                     for r in (UC_X86_REG_EDI, UC_X86_REG_EBX)]
        weapons = []
        for kind in range(5):
            m.write(actor + 0x20, kind)
            directions = []
            for mode in range(3):
                args = [mode] if mode < 2 else []
                flash = [m.call(0x6FD9E0 if mode < 2 else 0x6FDA70, actor, i, *args) for i in range(3)]
                bullet = [m.call(0x6FD950 if mode < 2 else 0x6FD9B0, actor, i, *args) for i in range(3)]
                m.write(actor + 0x1e20, 8 if mode < 2 else 7)
                m.write(actor + 0x3458, int(mode == 1))
                offsets = []
                for last in (0, 1):
                    m.write(actor + 0x20dc, last)
                    m.write(actor + 0x3490, last)
                    for right in (0, 1):
                        m.write(actor + 0x24, right)
                        m.call(0x6FE330, actor, out, out + 4, out + 8, *flash)
                        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
                        offsets.append(list(struct.unpack('<3i', m.cpu.mem_read(out, 12))))
                directions.append(dict(flash=flash, bullet=bullet, offsets=offsets))
            weapons.append(directions)
        rows.append(dict(job=job, resources=resources, weapons=weapons))
    return rows


def collect():
    """按本地可执行文件和脚本的实际版本记录可重跑的样本。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    original = original_pvf()
    client = Archive.open(ROOT / 'dnf-client/Script.pvf')
    ranges = dict(select=(0x6FD950, 0x6FDAD0), adjust=(0x6FE330, 0x6FE6F0),
                  shoot=(0x71AF05, 0x71AF43), bullet=(0x71BBEF, 0x71BC1E),
                  jump=(0x71C154, 0x71C180), layer=(0x7175C0, 0x7175D4),
                  slide=(0x71C889, 0x71C8A1), silver=(0x719C2B, 0x719C3F),
                  sound=(0x719FF2, 0x71A036))
    return dict(exe_sha256=sha(raw), original_pvf_sha256=sha(original.data),
                client_pvf_sha256=sha(client.data), skills=scope(original, client, 'atgunner'),
                samples=samples(), ranges={k: dict(start=f'{lo:X}', end=f'{hi:X}',
                sha256=sha(raw[offset(lo):offset(hi)])) for k, (lo, hi) in ranges.items()})


if __name__ == '__main__':
    report = collect()
    (ROOT / 'docs/pvf-script/evidence/at-gunner-common.json').write_text(
        json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf-8', newline='\n')
    print(len(report['skills']), [s['resources'] for s in report['samples']])
