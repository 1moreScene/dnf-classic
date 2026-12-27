"""在本地 Citris-60 进程映像上执行武神强踢的三个入口、定点对象缩放和速度回调。"""
import hashlib
import json
import re
import struct
import sys
import unittest

from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP
from test_fighter_common import FighterOracle, Archive, ROOT, dungeon_data


def floating(bits):
    """以 x87 写回 f32 后的原值读取，避免把缩放误作整数除法。"""
    return struct.unpack('<f', struct.pack('<I', bits))[0]


class StrongestOracle(FighterOracle):
    """场景动画与安全字段使用已有边界，直接执行本地阶段分派和参数运算。"""

    def __init__(self):
        """实例已缓存；4BA080、ADDAC0 记录最终动画接口实参。"""
        super().__init__()
        for offset in (0x339C, 0x33A8, 0x33B8, 0x337C):
            self.m.write(self.actor + offset, self.animation)
        for address in (0x4BA080, 0xADDAC0):
            self.virtual[address] = (address, 1)
            self.m.cpu.mem_write(address, bytes.fromhex('c20400'))

    def run_stage(self, stage):
        """40E9D0 返回参数零之后进入；蓄力在光环分配之前截取。"""
        self.m.cpu.reg_write(UC_X86_REG_ECX, stage)
        self.m.write(self.m.stack + 0x400 - 0x18, self.level)
        self.run_block(0x6F58AC, 0x6F5A2A if stage == 1 else 0x6F5D64, edi=self.skill)
        assert self.calls[2] == ['4BC', [3, 3, 1000, 1000, 0x3F800000, 0x3F800000]]
        assert self.calls[3] == ['4C4', [4, 4, 0]]
        assert self.calls[4] == ['3B0', [28 + stage]]
        assert self.columns == [[['562690', 1], ['562570', 0], ['4D9B00', 0]][stage]]

    def speed_packet(self, rate):
        """6E2251 读取 WORD 并重设四个周期，6D9085 通过真实的取整指令生成 5AC4A0 实参。"""
        m = self.m
        m.write(m.stack + 0x40C, self.skill)
        m.write(self.skill, rate)
        m.cpu.reg_write(UC_X86_REG_ECX, self.actor)
        self.run_block(0x6E2251, 0x6E22CB, edi=71)
        periods = [m.read(self.actor + 0x340C + 20 * i) for i in range(4)]
        mult = self.calls[0][1][-1]
        m.write(m.stack + 0x408, rate)
        self.run_block(0x6D9085, 0x6D9125)
        sp = m.cpu.reg_read(UC_X86_REG_ESP)
        assert self.columns == [['562570', 3], ['562690', 3], ['562690', 2]]
        assert m.read(sp + 20) == self.static[3]
        pull = [int(floating(m.read(sp + i))) for i in (0, 4)]
        return dict(speed=rate, multiplier_bits=mult, periods=periods, pull=pull)

    def row(self, rank, values):
        """按等级取真实地下城表，记录半径、光环和 21022 的帧倍率。"""
        self.level, self.values = rank, values
        m = self.m
        for phase in (0, 1, 2):
            self.run_stage(phase)
        assert ['1A4', [20]] in self.calls
        radius = m.read(self.actor + 0x3370)
        self.run_block(0x6F5ACE, 0x6F5B5A, edi=self.skill)
        sp = m.cpu.reg_read(UC_X86_REG_ESP)
        slow = [m.read(sp)] + [floating(m.read(sp + i * 4)) for i in range(1, 5)]
        assert self.columns == [['562570', 7], ['562570', 6], ['562570', 5], ['562690', 4], ['562570', 4]]
        m.write(m.stack + 4, radius)
        m.cpu.reg_write(UC_X86_REG_ECX, self.actor)
        self.run_block(0x655160, 0x65518B)
        assert self.calls[0] == ['4BA080', [3]] and self.calls[1][0] == 'ADDAC0'
        return dict(rank=rank, damage=int(floating(m.read(self.actor + 0x234))), radius=radius,
                    scale_bits=self.calls[1][1][0], limit=m.read(self.actor + 0x3378), slow=slow,
                    speeds=[self.speed_packet(n) for n in (100, 141, 300)])


def evidence():
    """覆盖全部可学等级，EXE 查询边界只提供动作缓存、角色和当前技能表。"""
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    oracle = StrongestOracle()
    width, values, oracle.static = dungeon_data(pvf, 'skill/fighter/strongestlowkick.skl')
    return dict(exe=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                pvf=hashlib.sha256(pvf.data).hexdigest(),
                rows=[oracle.row(i + 1, values[width*i:width*(i+1)]) for i in range(20)])


class TestStrongestKick(unittest.TestCase):
    """固定同版本原始码和本地运行 PVF，证据文件由 Rust 回归独立消费。"""

    def test_equipment(self):
        """逐条检查 EQU 直接声明的格斗家 71 等级加成，和 Rust 穿脱用例使用同一物品表。"""
        from fighter_skill_resources import registry
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        items = registry(pvf, 'equipment/equipment.lst')
        self.assertEqual(len(items), 24332)
        bonuses = {}
        for item in items:
            raw = pvf.read(item['path'])
            for block in re.findall(rb'\[skill levelup\](.*?)\[/skill levelup\]', raw, re.S):
                for count in re.findall(rb'`\[fighter\]`\s+71\s+(-?\d+)', block):
                    bonuses[item['id']] = int(count)
        self.assertEqual(bonuses, dict.fromkeys([19657, 19673, 29101, 29350, 29699, 29998, 30268], 1))

    def test_equipment_pause(self):
        """实际执行装备、未精通板甲、攻击安装三个原入口，按保护字段的位模式逐段交接。"""
        from fighter_skill_resources import registry
        from reference_attributes_exe import OriginalAttributes
        from reference_mastery_exe import OriginalMastery
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        paths = {r['id']: r['path'] for r in registry(pvf, 'equipment/equipment.lst')}
        armor = pvf.read('skill/fighter/armormasteryplate.skl')
        table = list(map(int, re.search(rb'\[static data\](.*?)\[/static data\]', armor, re.S)[1].split()))
        atk = pvf.read('character/fighter/attackinfo/strongestlowkick.atk')
        hit = re.search(rb'\[hit info\](.*?)\[hit wav\]', atk, re.S)[1].split()
        self.assertEqual(hit[-2:], [b'50', b'1.5'])
        equipment = OriginalAttributes()
        mastery = OriginalMastery()
        kick = StrongestOracle()
        weapons = [29000, 29001, 29300, 29600, 29900, 30200, 29101, 29350, 29699, 29998, 30268]
        for weapon, shoe in [(i, 0) for i in weapons] + [(30268, 19657), (29000, 19673)]:
            rate = 1.
            worn = [None] * 5
            for slot, item in [(9, weapon), (14, shoe)]:
                if not item:
                    continue
                fields = dict(re.findall(rb'\[(sub type|grade|attack speed)\]\s+(-?\d+)', pvf.read(paths[item])))
                amount = int(fields.get(b'attack speed', 0))
                equipment.equipment_rates([1.] * 4, [[0, 0, amount, 0]], slot, rate)
                base = equipment.call(0x402180, [], equipment.attributes + 0x358) & 0xFFFFFFFF
                rate = floating(base)
                if slot == 9:
                    self.assertEqual(rate, 1., weapon)
                else:
                    worn[slot - 11] = (int(fields[b'sub type']), int(fields[b'grade']), 0, False)
                    self.assertEqual((amount, worn[3][:2]), (20, (4, 55)))
            mastery.evaluate(1, {174: table}, [], worn)
            mastery.protect(mastery.attributes + 0x358, base)
            mastery.call(0x5BE160, [mastery.attributes], mastery.appendage)
            bits = mastery.call(0x402180, [], mastery.attributes + 0x358) & 0xFFFFFFFF
            kick.m.write(kick.actor + 0x358, bits)
            kick.m.write(kick.actor + 0x3B4, int(hit[-2]))
            kick.run_block(0x4DEE82, 0x4DEECC, eax=kick.buff + 0x400, edi=kick.actor)
            self.assertEqual((bits, kick.m.cpu.reg_read(UC_X86_REG_EAX)),
                             (0x3F71EB85, 52) if shoe else (0x3F800000, 50), (weapon, shoe))

    def test_repeat_packet(self):
        """仅将 4E4970 作为速率边界，实际执行截断、取列、插值和 5C37C0 的参数压栈。"""
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        oracle = StrongestOracle()
        _, _, oracle.static = dungeon_data(pvf, 'skill/fighter/strongestlowkick.skl')
        m = oracle.m
        m.cpu.mem_write(0x4E4970, bytes.fromhex('d98188380000c3'))
        for rate, expected in [(0., 100), (1., 140), (1.03125, 141), (4., 260), (5., 300), (6., 300)]:
            m.cpu.mem_write(oracle.actor + 0x3888, struct.pack('<f', rate))
            oracle.run_block(0x6E9162, 0x6E91C4, ebx=oracle.actor)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(oracle.columns, [['562570', 1], ['562570', 2]])
            self.assertEqual([m.read(sp), m.read(m.read(sp + 4)), m.read(sp + 8), m.read(sp + 12)],
                             [71, expected, 2, 1])

    def test_quality_and_ready(self):
        """按三个画质值和第 5/6 帧验证原附层顺序、首检周期和循环音组。"""
        oracle = StrongestOracle()
        m = oracle.m
        for q in (0, 1, 2):
            m.write(0x114F90C, q)
            oracle.run_block(0x6E58AC, 0x6E5915, ebx=oracle.actor, edi=1)
            self.assertTrue(all(a[9] == 1 for s, a in oracle.calls if s == '104'))
            self.assertEqual([(a[0], a[2], a[5]) for s, a in oracle.calls if s == '104'],
                             [(0xFFFFFFFE, 20, 1), (0xFFFFFFFF, 20, 1)] + [(1, 20, 0)] * (q > 0))
            oracle.run_block(0x6F5C24, 0x6F5D64)
            self.assertEqual([a[0] for s, a in oracle.calls if s == '104'], [1] * (q > 1) + [0xFFFFFFFE])
            for frame in (5, 6):
                m.write(oracle.animation + 0xF8, frame)
                oracle.run_block(0x6E5980, 0x6E5A31, esi=6, edi=1, ebx=oracle.actor)
                if frame == 5:
                    self.assertEqual(oracle.calls, [])
                    continue
                self.assertEqual([a[0] for s, a in oracle.calls if s == '104'], [2] + [0xFFFFFFFF] * (q > 1))
                self.assertTrue(all((a[6], a[9]) == (0, 1) for s, a in oracle.calls if s == '104'))
                self.assertIn(['118', [0xDD1800, 26, 0, 0]], oracle.calls)
                self.assertEqual([m.read(oracle.actor + 0x340C + i * 20) for i in range(4)],
                                 [300, 80, 400, 400])

    def test_speed_inheritance(self):
        """4C91BE 的主体与两个附层，只给 +1B 非零的附层传递 ADE170 速度。"""
        oracle = StrongestOracle()
        m = oracle.m
        m.cpu.mem_write(0xADE170, bytes.fromhex('c20400'))
        oracle.virtual[0xADE170] = (0xADE170, 1)
        head = oracle.buff + 0x400
        m.write(oracle.actor + 0xE0, head)
        m.write(head, head + 0x100)
        m.write(head + 0x100, head + 0x200)
        m.write(head + 0x200, head)
        m.write(head + 0x400, 1500)
        for flags in [(False, False), (False, True), (True, True)]:
            for i, enabled in enumerate(flags, 1):
                node = head + 0x100 * i
                m.write(node + 0x0C, oracle.animation)
                m.cpu.mem_write(node + 0x1B, bytes([enabled]))
            oracle.run_block(0x4C91BE, 0x4C9252, ebx=head + 0x400)
            self.assertEqual([floating(a[0]) for slot, a in oracle.calls if slot == 'ADE170'],
                             [150.] * (1 + sum(flags)))

    def test_stamp_lifetime(self):
        """比较完整虚表、执行默认条件写入和早退，防止人为制造动画末尾的销毁消息。"""
        from common_skill_resources import parse
        oracle = StrongestOracle()
        m = oracle.m
        self.assertEqual(bytes(m.cpu.mem_read(0x655140, 1)), b'\xc3')
        self.assertEqual(m.cpu.mem_read(0xD6942C + 4, 0x390), m.cpu.mem_read(0xD11AD4 + 4, 0x390))
        self.assertEqual(m.read(0xD6942C + 0x194), 0x4AAE90)
        m.cpu.reg_write(UC_X86_REG_ECX, oracle.skill + 0xE4)
        oracle.run_block(0x90DB30, 0x90DB3B)
        oracle.run_block(0x4AD2EE, 0x4AD2FA, edi=oracle.skill)
        self.assertEqual(m.read(oracle.actor + 0x554), 0xFFFFFFFF)
        oracle.run_block(0x4AAB7F, 0x4AAE89)
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        self.assertNotIn(b'[object destroy condition]', pvf.read('passiveobject/character/fighter/strongestlowkicksub.obj'))
        frames = parse(pvf.read('passiveobject/character/fighter/animation/strongestlowkicksub.ani'))['frames']
        self.assertEqual([len(f['boxes']) for f in frames], [3, 0])
        self.assertEqual(frames[-1]['parameters'][0]['value']['value'], [255, 255, 255, 0])

    def test_original(self):
        """按实际读出的每一级数据和 x87 输出逐项比对。"""
        expected = ROOT / 'docs/pvf-script/evidence/striker-kick.json'
        self.assertEqual(evidence(), json.loads(expected.read_text('utf8')))


def check_frames():
    """独立读取客户端离屏记录与原 PNG 文件，按相同阶段并列左右朝向。"""
    out = ROOT / 'artifacts/striker/kick-frames'
    phases = {'start': '起手', 'stamp': '踩地', 'charge': '蓄力', 'impact': '接触',
              'zoom': '推近', 'return': '回程开始', 'clean': '收尾'}
    rows = json.loads((out / 'frames.json').read_text('utf8'))
    by_phase = {(r['quality'], r['right'], r['phase']): r for r in rows}
    assert len(by_phase) == len(rows) == 3 * 2 * len(phases)
    for q in range(3):
        for right in (False, True):
            group = {phase: by_phase[q, right, phase] for phase in phases}
            times = [row['ms'] for row in group.values()]
            assert all(t < u for t, u in zip(times, times[1:]))
            assert group['start']['objects'] == group['start']['backs'] == 0
            assert group['stamp']['layers'] == 2 + (q > 0)
            assert group['charge']['layers'] == by_phase[0, right, 'charge']['layers'] + (q > 1)
            assert group['stamp']['pixels'] > 0 and group['charge']['pixels'] > 0
            assert group['impact']['backs'] == 3
            assert group['zoom']['backs'] == 2 and group['return']['backs'] == 1
            assert group['impact']['pixels'] + group['zoom']['pixels'] > 0
            assert group['zoom']['ms'] - group['impact']['ms'] == 100
            assert group['return']['ms'] - group['impact']['ms'] == 700
            assert group['zoom']['zoom'] == 1.5
            assert group['clean']['zoom'] is None
            assert group['clean']['layers'] == group['clean']['backs'] == group['clean']['pixels'] == 0
            for phase, row in group.items():
                assert row['objects'] == int(phase != 'start')
                assert row['file'] == f"{q}-{'right' if right else 'left'}-{phase}.png"
                with (out / row['file']).open('rb') as f:
                    header = f.read(24)
                assert header[:8] == b'\x89PNG\r\n\x1a\n' and struct.unpack('>II', header[16:24]) == (854, 480)
    parts = ['''<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>武神强踢 · 左右朝向与画质</title><style>
body{background:#111519;color:#e9eef6;font:16px/1.6 system-ui;margin:auto;max-width:1708px;padding:0 2vw}
nav{position:sticky;top:0;background:#111519;padding:8px 0}a{color:#f7d481;margin-right:1em}
section{scroll-margin-top:3em}article{display:grid;grid-template-columns:repeat(2,1fr);gap:1em}
figure{margin:0}img{width:100%;image-rendering:pixelated}figcaption{font-size:14px;color:#bdc6d2}
@media(max-width:800px){article{display:block}}</style>
<h1>武神强踢 · 左右朝向与画质</h1>
<p>854 × 480 离屏回放。接触与推近时只隐藏命中背板，其余阶段隐藏全部技能层、闪屏和物件。
差异像素来自同一帧前后对比。透明末帧的 21022 保留身份，收尾时无残留像素。</p>
<nav><a href="#q0">低画质</a><a href="#q1">中画质</a><a href="#q2">高画质</a></nav>''']
    for q, name in enumerate(['低', '中', '高']):
        parts.append(f'<section id="q{q}"><h2>{name}画质</h2>')
        for phase, title in phases.items():
            parts.append(f'<h3>{title}</h3><article>')
            for right, side in [(False, '向左'), (True, '向右')]:
                row = by_phase[q, right, phase]
                parts.append(f'<figure><a href="{row["file"]}"><img loading="lazy" src="{row["file"]}" '
                             f'alt="{title}{side}"></a><figcaption>{side} · {row["ms"]} ms · '
                             f'OBJ {row["objects"]} · 附层 {row["layers"]} · 背板 {row["backs"]} · '
                             f'差异像素 {row["pixels"]}</figcaption></figure>')
            parts.append('</article>')
        parts.append('</section>')
    parts.append('</html>')
    (out / 'index.html').write_text('\n'.join(parts), encoding='utf8')
    print(f"{len(rows)} 帧通过，报告位于 {out / 'index.html'}")


if __name__ == '__main__':
    if sys.argv[1:] == ['--frames']:
        check_frames()
    else:
        unittest.main()
