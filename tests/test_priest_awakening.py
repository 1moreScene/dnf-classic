"""本地 Citris-60 天启者脚本和隔离 x86 运动、来源、生命值插值差分。"""
import hashlib
import json
import re
import struct
import sys
import unittest

from unicorn.x86_const import UC_X86_REG_EIP

from reference_game_windows_exe import OriginalGameWindows, ROOT, load_pe
from reference_pvf import Archive
from item_script_research import decode, registry

OUT = ROOT / "docs/pvf-script/evidence/priest-awakening.json"


def numbers(section, key):
    """保留脚本原列序，不从技能说明提取数值。"""
    return list(map(int, re.search(r'\[' + key + r'\]([\s\d-]+)', section)[1].split()))


def levels(section):
    """将第一项宽度后的全部行交给 Rust 比较。"""
    width, *body = numbers(section, 'level info')
    assert len(body) % width == 0
    return [body[i:i+width] for i in range(0, len(body), width)]


def original():
    """只映射同版 EXE 和本地 PVF。B3B170 使用完整查段、插值和取整指令。"""
    raw, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
    file = ROOT / 'dnf-client/Script.pvf'
    pvf = Archive.open(file)
    skills = {e['id']: decode(pvf.read(e['path']))[1]
              for e in registry(pvf, 'skill/priestskill.lst') if e['id'] in (84, 86)}
    s, pvp = skills[84].split('[pvp]')
    durations = numbers(s, 'static data')
    machine = OriginalGameWindows()
    root, cpu = machine.manager, machine.cpu
    table = root + 0x1000
    deque = root + 0x2000
    m = machine
    beams = []
    ratio = struct.unpack_from('<f', raw, off(0xdc765c))[0] * durations[4]
    ratio, = struct.unpack('<f', struct.pack('<f', ratio))
    for beam in range(8):
        total = 0
        for i in range(14):
            k = i + beam*14
            delay = int(struct.unpack_from('<i', raw, off(0xdc7480) + k*4)[0] * ratio)
            x, y = struct.unpack_from('<ii', raw, off(0xdc6d80) + k*8)
            dx, dy = struct.unpack_from('<ii', raw, off(0xdc7100) + k*8)
            addr = table + i * 32
            cpu.mem_write(addr, struct.pack('<4i3f', delay, x, y, 0, dx, dy, 0.))
            m.write(deque + 4*i, addr)
            total += delay
        m.write(root, 0, 0, deque, 16, 0, 14, total)

        def point(t):
            """使用虚拟队列调用 B3B170 两次，与 6A0160 的访问次序一致。"""
            result = []
            for axis in (0, 1):
                value = m.call(0xb3b170, root, axis, t)
                assert cpu.reg_read(UC_X86_REG_EIP) == m.stop
                result.append(struct.unpack('<i', struct.pack('<I', value))[0])
            return [t, *result]

        beams.append([point(t) for t in (0, 1, 69, 70, total//4, total//2, total-400, total-3, total, durations[4])])

    # 受体、来源和场地类的虚调用仅注入 +1D0、+400 和生命读数，判定与取整执行原始指令。
    source, recipient, field, vt = root+0x3000, root+0x4000, root+0x5000, root+0x6000
    for obj in (source, recipient, field):
        m.write(obj, vt, 0, 0)
    m.write(root+4, source)
    for i, (slot, field_offset) in enumerate(((0x1d0, 4), (0x400, 8), (0x240, 12), (0x244, 16))):
        stub = m.stop + 0x100 + 16*i
        m.write(vt+slot, stub)
        cpu.mem_write(stub, bytes([0x8b, 0x41, field_offset, 0xc3]))
    teams = []
    for team in (0, 1):
        for excluded in (0, 1):
            m.write(recipient+4, team, excluded)
            teams.append([team, excluded, m.call(0x69fed0, field+0x87c, recipient) & 255,
                          m.call(0x5dbdf0, root+0x70, recipient) & 255])

    # 原数值读取边界用单精度值，场景返回 4，绕开无登记的角色倍率表。
    cpu.mem_write(0x438b60, bytes.fromhex('d901c3'))
    cpu.mem_write(0x402180, bytes.fromhex('b804000000c3'))
    m.write(0x108d90c, 1)
    m.write(0x108d904, 0x3f000000)
    faith = levels(skills[86])
    samples = []
    for rank, row in enumerate(faith, 1):
        for i, raw_value in enumerate(row):
            cpu.mem_write(root+0x7c+i*8, struct.pack('<f', raw_value))
        for hp in (0, 1, 25, 50, 75, 100):
            m.write(source+12, hp, 100)
            values = [m.call(0x5dc080+i*0xa0, root, recipient) for i in range(4)]
            assert cpu.reg_read(UC_X86_REG_EIP) == m.stop
            samples.append([rank, hp, *values])
    # 着色或增加任意其余行均不得影响 578030 的首行比较。只代替 RTTI 类型转换边界。
    cpu.mem_write(0xc5ba03, bytes.fromhex('8b442404c3'))
    previous, rows = root+0x7000, root+0x7100
    m.write(previous+0x74, rows, rows+24)
    keep = []
    for delta in (-1, 0, 1):
        cpu.mem_write(rows+16, struct.pack('<f', values[0]+delta))
        cpu.mem_write(field+0x87c+16, struct.pack('<f', values[0]))
        keep.append([delta, m.call(0x6a1330, field+0x87c, previous, recipient) & 255,
                     m.call(0x5dc960, root+0x70, previous, recipient) & 255])
    # 4BACF0 用 CNPriest 虚表登记两类时长。替换毫秒时钟和数值读取，执行真实的 +584、4BC220 与 +580。
    m = OriginalGameWindows()
    cpu = m.cpu
    m.write(0x108d90c, 1)
    owner = root + 0x9000
    m.write(owner, 0xdf389c)
    cpu.mem_write(0xbc3b90, bytes.fromhex('8b01c3'))
    cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
    gauge = []
    for by_rate in (0, 1):
        for speed in (850, 1000, 1533):
            duration = numbers(s, 'casting time')[0]
            m.write(owner+0x50, 1234)
            m.write(owner+0x1ed4, speed)
            m.call(0x4bacf0, owner, duration, by_rate)
            m.write(owner+0x50, 1754)
            gauge.append([by_rate, speed, duration, m.call(0x4bc220, owner), m.call(0x7a6b30, owner),
                          m.call(0x4bad20, owner)])
            m.call(0x7a6b10, owner)
            assert m.call(0x4bc220, owner) == 0
    ranges = [(0x4a6e70, 0x4a7740), (0x4bacf0, 0x4bad50), (0x4bc220, 0x4bc274), (0x7a6b10, 0x7a6b50), (0x6a1330, 0x6a13b8), (0x578320, 0x57842f), (0x77425c, 0x7747e5), (0x779cd0, 0x779e62), (0x6a0bd0, 0x6a1210),
              (0x6a13c0, 0x6a26ae), (0x5dbda0, 0x5dcae0), (0xb3b170, 0xb3b350),
              (0xdc6d80, 0xdc7640), (0x6a03c0, 0x6a0bd0), (0x5b2714, 0x5b2970)]
    return {
        'exe': hashlib.sha256(raw).hexdigest(), 'pvf': hashlib.sha256(file.read_bytes()).hexdigest(),
        'code': {f'{a:x}-{b:x}': hashlib.sha256(raw[off(a):off(b)]).hexdigest() for a, b in ranges},
        'beams': beams, 'teams': teams, 'keep': keep, 'gauge': gauge, 'samples': samples, 'faith': faith,
        'faith_static': numbers(skills[86], 'static data'), 'static': durations,
        'dungeon': levels(s), 'pvp': levels(pvp), 'start': numbers(pvp, 'start cool time'),
        'items': numbers(s, 'consume item'), 'required': numbers(s, 'pre required skill'),
        'cool': numbers(s, 'cool time'), 'mp': numbers(s, 'consume MP'),
        'cast': numbers(s, 'casting time'),
    }


class PriestAwakening(unittest.TestCase):
    """脚本差异和 EXE 运行结果均需重新复核，不能以新客户端自身结果更新基准。"""

    def test_priest_awakening(self):
        """离线重跑原始指令并逐项比较。"""
        data = original()
        self.assertEqual(data, json.loads(OUT.read_text()))
        for by_rate, speed, duration, registered, elapsed, width in data['gauge']:
            self.assertEqual(registered, duration * 1000 // speed if by_rate else duration)
            self.assertEqual(width, elapsed * 50 // registered)
        self.assertEqual(data['keep'], [[-1, 0, 0], [0, 1, 1], [1, 1, 1]])
        self.assertEqual(data['teams'], [[0, 0, 1, 1], [0, 1, 1, 0], [1, 0, 0, 0], [1, 1, 0, 0]])

    def test_recipient_callbacks(self):
        """6A13C0、5DC9D0 实际执行受体附加、视觉与 A42BD0 下栏选帧，核对自身和队友。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        demo = json.loads(OUT.read_text())
        game = OriginalGameWindows()
        mem, cpu = game.manager, game.cpu
        owner, friend, obj, buff, vt = [mem + i * 0x1000 for i in range(1, 6)]
        game.write(mem + 4, owner)
        game.write(owner, vt)
        game.write(buff, vt)
        game.write(0x108d90c, 1)
        game.write(0x108d904, 0x3f000000)
        game.write(vt+0x240, vt+0x120)
        game.write(vt+0x244, vt+0x120)
        cpu.mem_write(vt+0x120, bytes.fromhex('b864000000c3'))
        game.write(vt+0x98, vt+0x100)
        game.write(vt+0x50, vt+0x110)
        cpu.mem_write(0x438b60, bytes.fromhex('d901c3'))
        cpu.mem_write(0x402180, bytes.fromhex('b804000000c3'))
        result = b'\xb8'+struct.pack('<I', buff)
        cpu.mem_write(0x401e80, result + b'\xc3')
        visuals, rows, installs = [], [], []

        def record(uc, address, size, user):
            """在构造、增加一行及安装的边界取实参，保留原方法压栈顺序。"""
            args = uc.reg_read(UC_X86_REG_ESP)+4
            if address == 0x4f5920:
                visuals.append([game.read(args), game.read(args+4)])
            elif address == vt+0x100:
                rows.append(struct.unpack('<iif', uc.mem_read(args, 12)))
            else:
                installs.append([game.read(args+i*4) for i in range(7)])

        for addr, stub in ((0x4f5920, result+bytes.fromhex('c20800')),
                           (vt+0x100, bytes.fromhex('c20c00')), (vt+0x110, bytes.fromhex('c21c00'))):
            cpu.mem_write(addr, stub)
            cpu.hook_add(UC_HOOK_CODE, record, begin=addr, end=addr)
        for i, val in enumerate(demo['faith'][0]):
            cpu.mem_write(mem+0x7c+8*i, struct.pack('<f', val))
        active = demo['dungeon'][0][:6]
        for i, val in enumerate(active):
            cpu.mem_write(obj+0x88c+8*i, struct.pack('<f', val if i<4 else val/10))
        for entry, this, origin, target, visual, group, kinds, icons in (
                (0x6a13c0, obj+0x87c, obj, friend, 0x37, 0x49, [0,1,5,32,10,11], [1,2,3,4,0x37,0x36]),
                (0x5dc9d0, mem+0x70, owner, owner, 0, 0x4a, [0,1,3,2], [1,2,3,4]),
                (0x5dc9d0, mem+0x70, owner, friend, 0x38, 0x4a, [0,1,3,2], [1,2,3,4])):
            visuals.clear()
            rows.clear()
            installs.clear()
            game.call(entry, this, target)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), game.stop)
            self.assertEqual(visuals, [[0, visual]])
            self.assertEqual(installs, [[target, origin, 0, 0, group, 0xffffffff, 0]])
            self.assertEqual([(k, bool(p)) for k, p, _ in rows], [(k, k in (10,11)) for k in kinds])
            self.assertEqual([game.call(0xa42bd0, mem, k, int(v)) for k, _, v in rows], icons)
            if group == 0x4a:
                self.assertEqual([v for _, _, v in rows], demo['samples'][5][2:])

    def test_resources(self):
        """验证所有挂接的脚本、原资源清单与复用 IMG、WAV，缺失一条依赖就失败。"""
        from priest_awakening_resources import GROUP, resources, parse, animation_sound_tags, hit_wav_tags
        from audio_resources import registered_tags
        root = ROOT/'dnf-client'
        pvf = Archive.open(root/'Script.pvf')
        required, tags = resources(pvf)
        for suffix, key in [('resources', 'output'), ('audio', 'path')]:
            manifest = json.loads((root/f'{GROUP}-{suffix}.json').read_bytes())
            for row in manifest['packages']:
                self.assertEqual(hashlib.sha256((root/row[key]).read_bytes()).hexdigest(), row['sha256'])
        pkg = json.loads((root/f'{GROUP}-resources.json').read_bytes())
        self.assertEqual({row['path'] for row in pkg['scripts']}, required)
        images = set()
        for script in pkg['scripts']:
            raw = pvf.read(script['path'])
            self.assertEqual(hashlib.sha256(raw).hexdigest(), script['sha256'])
            if script['path'].endswith('.ani'):
                for entry in parse(raw)['image_paths']:
                    img = entry['text'].replace(chr(92), '/').lower()
                    if img and '%' not in img:
                        images.add(img if img.startswith('sprite/') else 'sprite/' + img)
        for group in [GROUP, 'equipment-apc', 'crusader-attacks', 'crusader-blessings',
                      'gunner-launcher', 'dungeon-monster-objects', 'nen-skill', 'elementalist']:
            dep = json.loads((root/f'{group}-resources.json').read_bytes())
            for row in dep['packages']:
                images.difference_update(e['path'].lower() for e in row['entries'])
        self.assertEqual(images, set())
        tags.update(animation_sound_tags(pvf, [p for p in required if p.endswith('.ani')]))
        tags.update(hit_wav_tags(pvf, [p for p in required if p.endswith('.atk')]))
        self.assertEqual(tags, set(manifest['roots']))
        wav = set()
        for provider in root.glob('*audio.json'):
            data = json.loads(provider.read_bytes())
            for row in data.get('packages', []):
                wav.update(row['entries'])
        source = registered_tags((root/'audio.xml').read_bytes())
        for tag in tags:
            self.assertIn(tag, source)
            if 'FILE' in source[tag].attrib:
                self.assertIn(source[tag].attrib['FILE'].lower().replace(chr(92), '/'), wav)


if __name__ == '__main__':
    if '--write' in sys.argv:
        OUT.write_text(json.dumps(original(), ensure_ascii=False, separators=(',', ':')) + '\n')
    else:
        unittest.main()
