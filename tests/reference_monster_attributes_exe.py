"""原怪物属性分派与攻击安装；仅替换公开 ATK 拷贝和数值容器接口边界。"""
import json
import struct
from pathlib import Path
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows

ROOT = Path(__file__).resolve().parents[1]


def recovery_changes():
    """执行三十四号原分支，独立记录 +258 整数与 +260 倍率；不混入三十号。"""
    m = OriginalGameWindows()
    app, attributes, row = (m.manager + n for n in (0, 0x1000, 0x3000))
    m.write(app + 0x74, row)
    m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x438B60, bytes.fromhex('d901c3'))
    m.cpu.mem_write(0x46F2F0, bytes.fromhex('8b442404d900d801d919c20400'))
    m.cpu.mem_write(0x40FF90, bytes.fromhex('8b4424048b000101c20400'))
    rows = []
    for percent in (False, True):
        for initial in (600, 1000):
            for value in (-200.5, -0.2, 0., 50.5):
                m.write(row + 8, int(percent))
                m.cpu.mem_write(row + 0x10, struct.pack('<f', value))
                m.write(attributes + 0x258, initial)
                m.cpu.mem_write(attributes + 0x260, struct.pack('<f', 1.))
                m.cpu.mem_write(attributes + 0x358, struct.pack('<f', 1.))
                for register, number in [(UC_X86_REG_ESI, app), (UC_X86_REG_EBX, attributes),
                        (UC_X86_REG_EDI, 0), (UC_X86_REG_EBP, m.stack + 0x100),
                        (UC_X86_REG_ESP, m.stack)]:
                    m.cpu.reg_write(register, number)
                m.cpu.emu_start(0x5B0A80, 0x5B0495, count=1000)
                base = struct.unpack('<i', m.cpu.mem_read(attributes + 0x258, 4))[0]
                multiplier = struct.unpack('<f', m.cpu.mem_read(attributes + 0x260, 4))[0]
                assert struct.unpack('<f', m.cpu.mem_read(attributes + 0x358, 4))[0] == 1.
                rows.append(dict(percent=percent, initial=initial, value=value,
                    base=base, multiplier=multiplier))
    assert any(row['base'] != row['initial'] for row in rows)
    assert any(row['multiplier'] != 1 for row in rows)
    return rows


def monster_attack_installer():
    """全登记虚表确认公共入口，执行 4BEBD0/4FD250，观察其不追加角色专用 +358 缩放。"""
    m = OriginalGameWindows()
    definitions = json.loads((ROOT / 'docs/pvf-script/evidence/monster-native-types.json').read_text())
    entries = {}
    for key, definition in definitions['monsters'].items():
        entry = m.read(int(definition['vtable'], 16) + 0x1A4)
        assert entry in (0x4BEBD0, 0x811120)
        assert m.read(int(definition['vtable'], 16) + 0x1AC) == 0x43E6F0
        entries.setdefault(f'{entry:X}', []).append(int(key))
    assert len(entries['4BEBD0']) == 655 and entries['811120'] == [702]
    actor, attack = m.manager + 0x1000, m.manager + 0x6000
    m.write(actor, 0xDFCE74)
    m.cpu.mem_write(0x4AFBB0, bytes.fromhex('c20400'))
    m.cpu.mem_write(0x43E710, b'\xc3')
    copies, resets = [], []

    def boundary(cpu, address, size, user):
        """ATK 安全容器拷贝与命中历史清理为外部接口，不执行或研究数值保护内部。"""
        if address == 0x4AFBB0:
            sp = cpu.reg_read(UC_X86_REG_ESP)
            source = m.read(sp + 4)
            target = cpu.reg_read(UC_X86_REG_ECX)
            m.write(target + 0x180, m.read(source + 0x180))
            copies.append((source, target))
        elif address == 0x43E710:
            resets.append(cpu.reg_read(UC_X86_REG_ECX))

    m.cpu.hook_add(UC_HOOK_CODE, boundary)
    rows = []
    for pause in (-1, 0, 1, 20, 100, 333):
        for attribute in (0.5, 0.8, 1., 1.25, 2., 2.5):
            m.write(attack + 0x180, pause)
            m.cpu.mem_write(actor + 0x524 + 0x358, struct.pack('<f', attribute))
            copies.clear(); resets.clear()
            m.call(0x4BEBD0, actor, attack)
            actual = struct.unpack('<i', m.cpu.mem_read(actor + 0x3B4, 4))[0]
            assert copies == [(attack, actor + 0x234)]
            assert resets == [actor + 0x3FC, actor + 0x454]
            assert actual == pause
            rows.append(dict(pause=pause, attribute_358=attribute, result=actual))
    return dict(entries=entries, rows=rows)


def evidence():
    """输出来源哈希、实测范围和边界，供 Rust 原消费者回归复核。"""
    import hashlib
    return dict(exe_sha256=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
        scope='5B0A80 原分支；656 怪物虚表；4BEBD0→4FD250→43E6F0。ATK拷贝/数值容器/历史子容器是边界；非原客户端联机实测。',
        recovery_changes=recovery_changes(), attack_installer=monster_attack_installer())


if __name__ == '__main__':
    print(json.dumps(evidence(), indent=2, ensure_ascii=False))
