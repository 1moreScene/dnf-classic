"""Citris-60 破魔符、脉轮、苍龙、黑暗切割与群鸟的独立脚本和原客户端差分。"""
import hashlib
import json
import re
import struct
import sys
import unittest
import zlib
from pathlib import Path

from unicorn.x86_const import UC_X86_REG_EIP
from reference_game_windows_exe import OriginalGameWindows, ROOT, load_pe
from reference_pvf import Archive
from reference_ani import parse
from item_script_research import decode, registry
from exorcist_magic_resources import declarations
from at_spitfire_evidence import load_sources

OUT = ROOT / "docs/pvf-script/evidence/exorcist-dragon.json"


def samples():
    """883A6D 建立三轴关键点。以真实 B3B170 执行查段、插值、负数取整和边界判断。"""
    raw, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert hashlib.sha256(raw).hexdigest() == '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'
    machine = OriginalGameWindows()
    root = machine.manager
    table, queue = root + 0x1000, root + 0x2000
    output = []
    for path in range(8):
        total, moments = 0, {0, 1, 99, 100, 101, 200, 400}
        for i in range(13):
            k = 13 * path + i
            delay, = struct.unpack_from('<i', raw, off(0xe805d0) + 4*k)
            xyz = struct.unpack_from('<3i', raw, off(0xe7f730) + 12*k)
            slope = struct.unpack_from('<3d', raw, off(0xe7fc10) + 24*k)
            ptr = table + i * 32
            machine.cpu.mem_write(ptr, struct.pack('<4i3f', delay, *xyz, *slope))
            machine.write(queue + 4*i, ptr)
            moments.update([total, total+delay//2])
            total += delay
        machine.write(root, 0, 0, queue, 16, 0, 13, total)
        moments.update([total-400, total-1, total])
        rows = []
        for t in sorted(moments):
            row = [t]
            for axis in range(3):
                v = machine.call(0xb3b170, root, axis, t)
                assert machine.cpu.reg_read(UC_X86_REG_EIP) == machine.stop
                row.append(struct.unpack('<i', struct.pack('<I', v))[0])
            rows.append(row)
        output.append(rows)
    return output


class ExorcistMagic(unittest.TestCase):
    """只用项目内的同版 EXE、运行 PVF 和本地测试虚拟机。"""

    def test_cutting_charge_input(self):
        """锁定原技能匹配、起算和松手时钟、静态时限及满蓄对象创建调用，触控只映射到原按键组。"""
        m = OriginalGameWindows()
        for site, target in [(0x7678F0, 0x56B360), (0x766E2B, 0xBC3B90), (0x767A19, 0xBC3B90),
                             (0x774B2C, 0x562570)]:
            self.assertEqual(bytes(m.cpu.mem_read(site, 5)), b"\xe8" + struct.pack("<i", target - site - 5))
        for site, binary in [(0x7679B7, "ff925c070000"), (0x7679C8, "ff5238"), (0x767AF0, "68e15d0000"),
                             (0x767AF7, "ff93cc020000")]:
            self.assertEqual(bytes(m.cpu.mem_read(site, len(binary)//2)), bytes.fromhex(binary))

    def test_dragon(self):
        """控制端与接收端共用八组连续曲线。"""
        self.assertEqual(samples(), json.loads(OUT.read_text()))

    def test_chakra_hit_time(self):
        """执行 D20144 的 +8。三种输入分别核对非 35 行、固定行和百分比行的顺序。"""
        m = OriginalGameWindows()
        obj, rows, attack, bank = [m.manager + 0x1000*i for i in range(4)]
        m.write(obj, 0xd20144)
        m.write(obj + 0x74, rows, rows + 3*24, rows + 3*24)
        m.write(0x1298bc8, bank, 0)
        m.write(bank+0x44, bank+0x1000, bank+0x2000)

        def slot(address, index, number):
            """沿用 tests/test_fighter_armor_room.py 的原数值槽及镜像区。"""
            bits = number if isinstance(number, int) else struct.unpack('<I', struct.pack('<f', number))[0]
            m.write(address, address+index, index)
            for base in (bank+0x1000, bank+0x2000):
                dst = base + index*4
                m.write(dst, bits ^ dst)

        slot(attack + 0x188, 0, 2.0)
        for i, (kind, percent, value) in enumerate([(33, 0, -3.0), (35, 0, 0.5), (35, 1, 20.0)]):
            for j, x in enumerate((kind, percent, value)):
                slot(rows + i*24 + j*8, 1 + i*3 + j, x)
        m.call(m.read(0xd20144+8), obj, attack)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
        for base in (bank+0x1000, bank+0x2000):
            self.assertEqual(struct.unpack('<f', struct.pack('<I', m.read(base) ^ base))[0], 3.0)

    def test_shikigami_rate(self):
        """直接执行接收侧 6AF400 子号零，输入取同版 S1、S2 而非预先给定的周期。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        path = next(row['path'] for row in registry(archive, 'skill/priestskill.lst') if row['id'] == 101)
        row = decode(archive.read(path))[1]
        _, slow, fast, *_ = map(int, re.search(r'\[static data\]([\s\d-]+)', row)[1].split())
        exe = OriginalGameWindows()
        obj, data = exe.manager, exe.manager + 0x2000
        exe.write(obj + 0x87c, slow, fast)
        for rate in range(101):
            exe.write(data, rate)
            exe.call(0x6af400, obj, 0, data, 1)
            self.assertEqual(exe.cpu.reg_read(UC_X86_REG_EIP), exe.stop)
            self.assertEqual(exe.read(obj + 0x890), rate)
            self.assertEqual(exe.read(obj + 0x894), int(slow + (fast - slow) * rate / 100))
            self.assertEqual(exe.read(obj + 0x8a8), int(50 - 25 * rate / 100))

    def test_data_sources(self):
        """六份 SKL 在地下城与决斗场使用有效列数，声明的 ANI、PTL、ATK 和 OBJ 可定位。"""
        p = Archive.open(ROOT / 'dnf-client/Script.pvf')
        sk = {row['id']: row['path'] for row in registry(p, 'skill/priestskill.lst')}
        for key, statics, width in [(38, 4, 8), (47, 0, 4), (48, 0, 3), (93, 6, 2), (100, 1, 3), (101, 5, 2)]:
            data = decode(p.read(sk[key]))[1]
            self.assertGreaterEqual(len(re.search(r'\[static data\]([\s\d-]*)', data)[1].split()), statics)
            for block in data.split('[pvp]'):
                columns, *values = map(int, re.search(r'\[level info\]([\s\d-]+)', block)[1].split())
                self.assertEqual((columns, len(values) % columns), (width, 0))
                self.assertGreater(len(values), columns)
        for motion in (
                "buff deliver1 deliver2 throwtalisman1 throwtalisman2 "
                "bluedragon1 bluedragon2 bluedragon3 cuttingdarknesscharge "
                "cuttingdarknesssmash cuttingdarknessfullsmash").split():
            frames = parse(p.read("character/priest/animation/" + motion + ".ani"))["frames"]
            damage_type = [next((x["value"]["value"] for x in f["parameters"]
                                 if x["code"] == 13), 0) for f in frames]
            self.assertEqual(set(damage_type), {int(motion.startswith("bluedragon"))}, motion)
            if motion.startswith("bluedragon"):
                self.assertEqual(len(frames), (24, 3, 3)[int(motion[-1]) - 1])
        paths, sounds = declarations(p)
        raw = Archive.open(load_sources()['client'] / 'Script.pvf')
        checked = set(paths) | {sk[i] for i in [38, 47, 48, 93, 100, 101]} | {
            'skill/priestskill.lst', 'character/priest/priest.chr',
            'passiveobject/passiveobject.lst', 'data/skill/priest.sd',
            'common/commoneffect/animation/heal.ani',
            'common/commoneffect/animation/mpup.ani',
            'common/commoneffect/particle/healparticle.ptl'}
        for path in sorted(checked):
            self.assertEqual(raw.read(path), p.read(path), path)
        self.assertTrue({'PR_CHA_HOT', 'PR_CHA_COLD', 'PR_SCHUN', 'DRAGONSPEAR_DRAGON'} <= sounds)
        self.assertTrue(all(path in p.by_path for path in paths))
        self.assertEqual(sum(path.endswith('.ptl') for path in paths), 5)
        audio = json.loads((ROOT / "dnf-client/recovery-audio.json").read_text())
        self.assertTrue({"HP_RECOVERED", "MP_RECOVERED"} <= set(audio["tags"]))
        exe = OriginalGameWindows()
        for key, code in [(24009, 0x615ad9), (24030, 0x615f67), (24033, 0x616015), (24034, 0x61604f)]:
            self.assertEqual(exe.read(0x61adfc + (key - 0x5dc2)*4), code)
        self.assertEqual([exe.read(0xe80770 + 4*i) for i in range(8)], [3, 3, 8, 8] + [23]*4)


def frames(root):
    """按画布检查实际 PNG 的色深、行跨度、阶段覆盖和连续截图；像素裁剪对照由客户端测试执行。"""
    expected = {38: (854, [2, 3]), 48: (1067, []), 93: (1067, [2, 3]), 100: (854, [2]), 101: (1067, [2, 3, 4, 5])}
    count = 0
    for skill, (width, states) in [*expected.items(), (100, (1067, [2])), ("100-button", (1067, [2]))]:
        images = {}
        for path in root.glob(f"{width}-*-magic-{skill}-*.png"):
            stage = path.stem.split(f"-magic-{skill}-")[1]
            if skill == 100 and stage.startswith('button-'):
                continue
            raw = path.read_bytes()
            assert raw[:8] == bytes.fromhex('89504e470d0a1a0a'), path
            assert struct.unpack_from(">IIBBBBB", raw, 16) == (width, 480, 8, 2, 0, 0, 0), path
            offset, chunks = 8, []
            while offset < len(raw):
                size, name = struct.unpack_from(">I4s", raw, offset)
                end = offset + 8 + size
                assert zlib.crc32(raw[offset+4:end]) == struct.unpack_from(">I", raw, end)[0], path
                if name == b"IDAT":
                    chunks.append(raw[offset+8:end])
                offset = end + 4
            data = zlib.decompress(b"".join(chunks))
            assert len(data) == (width*3 + 1)*480, path
            images[stage] = hashlib.sha256(data).hexdigest()
        if skill == 48:
            assert "start" in images
            count += len(images)
            continue
        assert {"start", "gone", *map(str, states)} <= images.keys(), (skill, sorted(images))
        assert images["start"] != images["gone"], skill
        assert all(images[str(s)] != images["gone"] for s in states), skill
        assert any(s.endswith("-mid") for s in images), (skill, sorted(images))
        if skill == 93:
            assert "dragon" in images
        count += len(images)
        print(skill, width, sorted(images))
    print("verified", count)


if __name__ == '__main__':
    if len(sys.argv) == 3 and sys.argv[1] == '--frames':
        frames(Path(sys.argv[2]))
    elif sys.argv[1:] == ['--record']:
        OUT.write_text(json.dumps(samples(), separators=(',', ':')) + '\n')
    else:
        unittest.main()
