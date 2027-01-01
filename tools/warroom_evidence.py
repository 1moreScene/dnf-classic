"""只读核对 Citris-60 战场指令表，用原指令写出四种房间请求的正文。"""
import hashlib
import json
import struct
from pathlib import Path

from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_ESI, UC_X86_REG_EIP,
                              UC_X86_REG_EBX, UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EDI)
from exe_disasm import load_pe, Cs, CS_ARCH_X86, CS_MODE_32

ROOT = Path(__file__).resolve().parents[1]
SHA = "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a"


def verify():
    """对版本、原跳表、调用目标和写入字段分别断言，拒绝在不同版本上套用地址。"""
    raw, _, _, off = load_pe(ROOT / "raw-exe/DNF.exe")
    assert hashlib.sha256(raw).hexdigest() == SHA
    dis = Cs(CS_ARCH_X86, CS_MODE_32)

    def words(addr, count):
        """以映像地址读出连续的 DWORD。"""
        return struct.unpack_from(f"<{count}I", raw, off(addr))

    def code(addr):
        """只读取指令起点，保留目标操作数用于复核。"""
        _, _, op, args = next(dis.disasm_lite(raw[off(addr):off(addr) + 16], addr))
        return op + " " + args

    names = {}
    for i, name in ((92, "MAKE_WARROOM_TEMP"), (93, "ENTER_WARROOM"),
                    (94, "SET_WARROOM_SEAT_STATE"), (95, "DIE_WARROOM_CHARACTER"),
                    (96, "START_WARROOM_TEMP"), (101, "QUICK_JOIN_ROOM")):
        offset = off(words(0xFB1DD4 + (i - 93) * 4, 1)[0])
        names[i] = raw[offset:offset+128].decode("utf-16le", "replace").split("\0")[0]
        assert names[i] == "ENUM_CMDPACKET_" + name
    notices = words(0x438438 + 87 * 4, 10)
    assert notices == (0x42E440, 0x42EA74, 0x42EB70, 0x42EDF4, 0x42EE12,
                       0x42FC7E, 0x42DB73, 0x4334B5, 0x42EF8F, 0x434A40)
    assert words(0x57B3A0, 5) == (0x57B31C, 0x57B32A, 0x57B336, 0x57B342, 0x57B342)
    phases = words(0xB29DCC, 7)
    actions = (0xB29BB0, 0xB27AB0, 0xB27C80, 0xB278C0, 0xB291D0, 0xB287A0, 0xB28830)
    for entry, action in zip(phases, actions):
        assert code(entry + 6) == f"call {action:#x}"
    marks = {
        # 内容菜单、键位 57、店主提示及窗口 86 的开关。
        0x954466: "push 0x56", 0x95446A: "call 0x951100",
        0xA482C8: "push 0x39", 0xA482CF: "call 0xb47940",
        0xA482FD: "call 0xa6b440", 0xA48304: "call 0xa6b4d0",
        0xA6B541: "push 0x76d", 0xA6B555: "push 0x2b",
        # 独立档名、区域按钮和待机横幅图号。后两张在原图上固定显示四人以上。
        0x9B4C5D: "lea edx, [edi + 7]", 0x9B4C81: "call 0xbcbaf0",
        0xA7EA8B: "push 0x2c", 0xA7EA8D: "push 0x2b", 0xA7EA8F: "push 0x2b",
        0xA7EA94: "call 0x5847c0", 0xA7F2C6: "push 0x29",
        0xA7F2E9: "push 0x36", 0xA7F306: "push 0x23",
        # 回城四态按逆序压栈，位置为原面板内的 (86,388)。
        0xA7F98A: "push 0x2e", 0xA7F98C: "push 0x30",
        0xA7F98E: "push 0x2f", 0xA7F990: "push 0x2e",
        0xA7F995: "call 0x5847c0", 0xA7F9A1: "push 0x184", 0xA7F9AC: "push 0x56",
        0x42E545: "sub cl, al", 0x42EB07: "call 0xb29cc0",
        0x42EF57: "call 0xb28fc0", 0x42EF7D: "call 0xb27a70",
        0xB28BCE: "call 0x7c22c0", 0xB28C89: "call 0x51f090",
        0xB292E5: "cmp ebx, 2", 0xB292E8: "jne 0xb29436",
        0xB29436: "cmp ebx, 4", 0xB2942C: "call 0x4e0950", 0xB287CA: "call 0xb28320",
        0xB29635: "inc edx", 0xB2964D: "cmp eax, dword ptr [esi + 0x74]",
        0x8AC76A: "mov dword ptr [ebx + 0x268], eax",
        0x8ACB46: "mov dword ptr [ebx + 0x320], eax",
        0xB27B58: "mov edx, dword ptr [ecx + 0x164]",
        0xB28670: "mov esi, dword ptr [eax + 0x21c]",
    }
    for addr, expected in marks.items():
        assert code(addr) == expected, (hex(addr), code(addr), expected)

    cpu = Uc(UC_ARCH_X86, UC_MODE_32)
    for page in (0x57A000, 0x57B000, 0x433000, 0x42F000, 0x9B5000, 0x9B6000, 0x4DE000):
        cpu.mem_map(page, 4096)
        cpu.mem_write(page, raw[off(page):off(page) + 4096])
    for page in (0x1045000, 0x10DC000, 0x1164000, 0xB3C000, 0xB3D000):
        cpu.mem_map(page, 4096)
    stack, room, actor = 0x2004000, 0x2005000, 0x2006000
    cpu.mem_map(0x2000000, 0x10000)
    cpu.mem_write(0x10DC638, struct.pack("<I", room))
    cpu.mem_write(0x1045E78, struct.pack("<I", 2000))
    cpu.mem_write(room + 0x2C, struct.pack("<8I", *range(11, 19)))
    packet = []

    def observe(machine, ip, size, data):
        """只截取创建命令、追加正文与提交三个公共网络调用，原席位搜索和参数装配直接运行。"""
        if ip not in (0xB3CA20, 0xB3CB00, 0xB3DB10):
            return
        sp = machine.reg_read(UC_X86_REG_ESP)
        ret, arg, length = struct.unpack("<3I", machine.mem_read(sp, 12))
        if ip == 0xB3CA20:
            packet.append(arg)
            pop = 4
        elif ip == 0xB3CB00:
            packet.append(machine.mem_read(arg, length).hex())
            pop = 8
        else:
            packet.append("send")
            pop = 0
        machine.reg_write(UC_X86_REG_ESP, sp + 4 + pop)
        machine.reg_write(UC_X86_REG_EIP, ret)

    cpu.hook_add(UC_HOOK_CODE, observe)
    checks = []
    for start, end, value, expected in (
        (0x9B5726, 0x9B5752, 0, [93, "d007", "send"]),
        (0x57AB70, 0x57ABCD, 2, [94, "07", "02", "send"]),
        (0x57AB70, 0x57ABCD, 255, [94, "07", "ff", "send"]),
        (0x57AB70, 0x57ABCD, 0, []),
        (0x4DEA32, 0x4DEA71, 18, [95, "07", "send"]),
        (0x4DEA32, 0x4DEA71, 19, [95, "ff", "send"]),
        (0x9B61D4, 0x9B61FB, 0, [101, "01", "send"]),
    ):
        cpu.reg_write(UC_X86_REG_ESP, stack)
        cpu.reg_write(UC_X86_REG_EBP, stack + 0x40)
        cpu.reg_write(UC_X86_REG_ESI, actor)
        cpu.mem_write(stack, struct.pack("<3I", 0, 7, value))
        cpu.mem_write(actor + 0x2E24, struct.pack("<I", value))
        packet.clear()
        cpu.emu_start(start, end, count=300)
        assert cpu.reg_read(UC_X86_REG_EIP) == end and packet == expected, packet
        checks.append(packet.copy())
    # 以非连续席位验证首席、非控制者离开、控制者离开和分组。止于外部函数调用之前。
    cpu.reg_write(UC_X86_REG_EBP, stack)
    cpu.reg_write(UC_X86_REG_ESP, stack - 0x800)
    cpu.mem_write(room + 0x2C, struct.pack("<8I", 65535, 125, *([65535] * 5), 18))
    cpu.reg_write(UC_X86_REG_EBX, room)
    cpu.emu_start(0x57B19F, 0x57B300, count=120)
    host, = struct.unpack("<I", cpu.mem_read(stack + 8, 4))
    assert host == 1
    cpu.mem_write(actor + 0x28, struct.pack("<I", host))
    for leaving, end in ((7, 0x57AFC4), (1, 0x57AFAA)):
        cpu.reg_write(UC_X86_REG_EAX, actor)
        cpu.reg_write(UC_X86_REG_ESI, leaving)
        cpu.reg_write(UC_X86_REG_EDI, room)
        cpu.emu_start(0x57AF89, end, count=120)
        assert cpu.reg_read(UC_X86_REG_EIP) == end
    successor = cpu.reg_read(UC_X86_REG_EBX)
    assert successor == 7
    groups = []
    for addr, end in zip(words(0x57B3A0, 5), (0x57B322, 0x57B32E, 0x57B33A, 0x57B346, 0x57B346)):
        cpu.reg_write(UC_X86_REG_EDI, successor)
        cpu.reg_write(UC_X86_REG_ECX, actor)
        cpu.emu_start(addr, end, count=8)
        groups.append(struct.unpack("<I", cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP), 4))[0])
    assert groups == [10, 0, 1, 2, 2]

    # 直接执行两个计分分支，初值故意不同，覆盖 32 位加法回绕与席号偏移。
    def counters():
        """只读取第八席的两个累计值。"""
        return [struct.unpack("<I", cpu.mem_read(room + i + 7 * 4, 4))[0] for i in (0x60, 0x80)]

    cpu.mem_write(room + 0x60 + 28, struct.pack("<I", 0xFFFFFFFE))
    cpu.mem_write(room + 0x80 + 28, struct.pack("<I", 12))
    cpu.reg_write(UC_X86_REG_ESI, room)
    cpu.mem_write(stack - 0x35, b"\x07")
    cpu.mem_write(stack - 0x29C, struct.pack("<H", 3))
    cpu.emu_start(0x433512, 0x433540, count=12)
    assert counters() == [1, 15]
    cpu.mem_write(stack - 0x5F4, struct.pack("<I", successor))
    cpu.mem_write(stack - 0x274, struct.pack("<H", 20))
    cpu.mem_write(stack - 0x28, struct.pack("<I", room))
    cpu.emu_start(0x42F068, 0x42F090, count=12)
    assert counters() == [21, 35]
    return {"sha256": SHA, "commands": names, "notifications": dict(enumerate(map(hex, notices), 87)),
            "phases": dict(enumerate(map(hex, actions), -1)), "instructions": len(marks), "writes": checks,
            "control": [host, successor], "groups": groups, "points": counters()}


if __name__ == "__main__":
    print(json.dumps(verify(), indent=2))
