"""用现有 PVF 和隔离原指令核验转职前学习范围、钢筋铁骨、蹲伏和分身。"""
import hashlib
import json
import re
import struct
import subprocess
import sys
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EIP,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_fighter_skills_exe import FighterEntryOracle, Archive, ROOT, dungeon_data
from reference_fighter_availability_exe import collect


class FighterOracle(FighterEntryOracle):
    """EXE 自己选择技能列、附加属性类别、召唤参数。边界只提供角色和技能输入。"""

    def __init__(self):
        """原 BD3000 构造整度三角函数表。虚表的 +2DC 和 +98 仅记实参。"""
        super().__init__()
        m = self.m
        for slot, count in [(0x98, 0), (0x9C, 0), (0xA0, 0), (0x1D0, 0), (0x1DC, 0), (0x2DC, 16)]:
            stub = m.stop + 0x100 + slot
            self.virtual[stub] = (slot, count)
            m.write(self.table + slot, stub)
            m.cpu.mem_write(stub, b'\xc2' + struct.pack('<H', count * 4))
        m.cpu.mem_write(0x402180, b'\x8b\x01\xc3')
        self.buff = m.manager + 0x9000
        m.write(self.actor + 0x3950, self.buff)
        m.write(self.buff, self.buff + 0x200)
        for slot, count in [(0x98, 3), (0x9C, 0)]:
            stub = m.stop + 0x3000 + slot
            self.virtual[stub] = (slot + 0x1000, count)
            m.write(self.buff + 0x200 + slot, stub)
            m.cpu.mem_write(stub, b'\xc2' + struct.pack('<H', count * 4))
        m.write(0x1291AF0, *(m.manager + 0x10000 + 0x1000 * i for i in range(6)))
        self.run_block(0xBD2FD5, 0xBD3060, eax=m.read(0x1291AF8),
                       esi=m.read(0x1291AF0), edi=m.read(0x1291AF4))

    def record(self, cpu, address, size, user):
        """原角色坐标、队伍和等级接口；时钟和实际绘制由 Rust 场景测试核验。"""
        super().record(cpu, address, size, user)
        slot = self.virtual.get(address, (None,))[0]
        values = {0x98: 380, 0x9C: 180, 0xA0: 0, 0x1D0: 3, 0x1DC: 32}
        if slot in values:
            cpu.reg_write(UC_X86_REG_EAX, values[slot])

    def run_block(self, start, end, eax=0, esi=None, edi=0, ebx=0):
        """入口及结束地址固定，计数上限防止错误的跳转被当作完整执行。"""
        m = self.m
        self.calls.clear()
        self.columns.clear()
        for register, value in [(UC_X86_REG_ESI, self.actor if esi is None else esi),
                                (UC_X86_REG_EDI, edi), (UC_X86_REG_EBX, ebx),
                                (UC_X86_REG_EAX, eax), (UC_X86_REG_EBP, m.stack + 0x400),
                                (UC_X86_REG_ESP, m.stack)]:
            m.cpu.reg_write(register, value)
        m.cpu.emu_start(start, end, count=30000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end

    def summon(self, level, values, right, controls):
        """6F783D 是出手阶段，+2CFC 的技能号 8 与转职后的幻影爆碎 69 区分。"""
        self.values, self.level, self.controls, self.facing = values, level, controls, int(right)
        self.m.write(self.actor + 0x2CF0, 1)
        self.m.write(self.actor + 0x2CFC, 8)
        self.run_block(0x6F783D, 0x6F79F7, edi=self.actor + 0x2CFC)
        return [args for slot, args in self.calls if slot == '2DC']

    def defense(self, level, values):
        """复用已分配的 +3950，跳过外部分配，记录原 6DD227 赋值顺序。"""
        self.values = values
        self.run_block(0x6DD227, 0x6DD555, edi=level)
        return [[kind, flag, int(struct.unpack('<f', struct.pack('<I', bits))[0])]
                for slot, args in self.calls if slot == '1098' for kind, flag, bits in [args]]

    def crouch(self, level, values, speed, controls):
        """6EDC3A 到 6EDD49 实际读取浮点速度，在原执行器读取 +4B0 的两次实参。"""
        m = self.m
        self.level, self.values, self.controls = level, values, controls
        velocity = self.buff + 0x400
        m.write(self.actor + 0xC8, velocity)
        m.write(velocity, velocity + 0x100)
        m.cpu.mem_write(velocity + 4, struct.pack('<f', speed))
        m.write(velocity + 0x108, m.stop + 0x3400)
        m.cpu.mem_write(0x423160, bytes.fromhex('8bc1c3'))
        m.cpu.mem_write(m.stop + 0x3400, bytes.fromhex('d94104c20400'))
        m.write(self.actor + 0x335C, 0)
        self.run_block(0x6EDC3A, 0x6EDD49)
        axes = [list(map(lambda x: struct.unpack('<i', struct.pack('<I', x))[0], args))
                for slot, args in self.calls if slot == '4B0']
        assert len(axes) == 2 and axes[1] == [1, 0, 0, 0, 0, 0]
        return dict(level=level, speed=speed, controls=controls, horizontal=axes[0],
                    duration=self.m.read(self.actor + 0x335C))


def evidence():
    """按 SKL 首列和职业分类确定范围，不以当前可施放的技能号反推。"""
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    oracle = FighterOracle()
    skills = {}
    for number, path in re.findall(rb'(\d+)\s+\x60([^\x60]+)\x60', pvf.read('skill/fighterskill.lst')):
        body = pvf.read('skill/' + path.decode('ascii'))
        maximum = int(re.search(rb'\[growtype maximum level\]\s+(\d+)', body)[1])
        category = int(re.search(rb'\[skill class\]\s+(\d+)', body)[1])
        if maximum > 0 and category < 4:
            skills[number.decode()] = [path.decode(), maximum]
    width, values, _ = dungeon_data(pvf, 'skill/fighter/kensin.skl')
    casts = []
    for level in range(1, len(values) // width + 1):
        row = values[(level - 1) * width:level * width]
        for right in (False, True):
            assert not oracle.summon(level, row, right, False)
            calls = oracle.summon(level, row, right, True)
            assert len(calls) == row[0]
            assert all(a[:3] == [60001, 3, 32] and a[5:] == [0, int(right), 0, 0, 0, 65535, 0, 1, 0, 0, 0] for a in calls)
            casts.append(dict(level=level, right=right, positions=[a[3:6] for a in calls]))
    width, values, _ = dungeon_data(pvf, 'skill/fighter/physicaldefenseup.skl')
    passive = [oracle.defense(i // width + 1, values[i:i + width]) for i in range(0, len(values), width)]
    width, values, _ = dungeon_data(pvf, 'skill/fighter/crouch.skl')
    crouch = [oracle.crouch(i // width + 1, values[i:i + width], speed, controls)
              for i in range(0, len(values), width) for speed in (-217.75, 0.0, 100.5)
              for controls in (False, True)]
    return dict(exe=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                pvf=hashlib.sha256(pvf.data).hexdigest(), skills=skills, passive=passive, casts=casts,
                crouch=crouch)


def render_report(rows):
    """将正式 Canvas 的同阶段左右帧并排，不调整游戏像素。"""
    out = ROOT / 'artifacts/fighter-skills/render'
    pages = ['''<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>格斗家技能离屏回放</title>
<style>body{background:#17191d;color:#f2efe8;font:16px/1.7 system-ui;margin:2em auto;max-width:1300px;padding:0 1em}
h1{font-size:1.6em}a{color:#f4c479}nav{display:flex;gap:2em;position:sticky;top:0;padding:.5em;background:#17191d}
section{scroll-margin-top:4em}article{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:1em}
img{display:block;width:100%;image-rendering:pixelated}figure{margin:0}figcaption,p{font-size:14px;color:#bbc3cb}
@media(max-width:720px){article{grid-template-columns:1fr}}</style>
<h1>格斗家 · 场景对象与粒子</h1><p>地下城一级技能，默认武器。差异像素来自同一帧隐藏技能附层、被动对象、粒子和召唤物前后的比较。点击画面查看原图。</p>''']
    names = {8: '分身', 12: '念气波', 13: '抛沙', 86: '金刚碎'}
    pages.append('<nav>' + ''.join(f'<a href="#s{i}">{name}</a>' for i, name in names.items()) + '</nav>')
    for i, name in names.items():
        pages.append(f'<section id="s{i}"><h2>{name}</h2>')
        for phase, title in [('start', '起手'), ('active', '持续'), ('end', '消失'), ('clean', '回收后')]:
            pages.append(f'<h3>{title}</h3><article>')
            for r in (r for r in rows if r['skill'] == i and r['phase'] == phase):
                side, label = ('right', '向右') if r['right'] else ('left', '向左')
                img = f'{i}-{side}-{phase}.png'
                pages.append(f'<figure><a href="{img}"><img loading="lazy" src="{img}" alt="{name}{label}{title}"></a>'
                             f'<figcaption>{label} · {r["time"]} ms · OBJ {r["objects"]} · 粒子 {r["particles"]} · '
                             f'存活分身 {r["illusions"]} · 差异像素 {r["pixels"]}</figcaption></figure>')
            pages.append('</article>')
        pages.append('</section>')
    (out / 'index.html').write_text('\n'.join(pages) + '</html>', encoding='utf8')


class FighterCommon(unittest.TestCase):
    """原入口和项目实际消费者分开断言。"""

    def test_original(self):
        """匹配当前归档、等级表和原虚表调用。"""
        data = evidence()
        self.assertEqual(data, json.loads((ROOT / 'docs/pvf-script/evidence/fighter-common.json').read_text('utf8')))
        self.assertEqual(sorted(map(int, data['skills'])), [2, 5, 6, 7, 8, 9, 12, 13, 17, 23, 27, 46, 47, 84, 86])
        for row in collect():
            if row['controls'] and row['skill_input_allowed']:
                self.assertTrue({2, 5, 6, 8, 9, 12, 13, 46, 86} <= {i for i, value in row['enabled'] if value})

    def test_runtime(self):
        """执行实际角色、房间、原对象和两席回归。"""
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-game', '--lib', 'fighter_'],
                       cwd=ROOT, check=True)

    def test_resources(self):
        """按正式挂载的图包核对脚本引用、增量 IMG、声音入口和重打后的包摘要。"""
        sys.path.insert(0, str(ROOT / 'tools'))
        try:
            from fighter_skill_resources import collect as resources
        finally:
            sys.path.pop(0)
        folder = ROOT / 'dnf-client'
        images, scripts, sounds = resources(folder)
        graphics = json.loads((folder / 'fighter-skill-resources.json').read_text('utf8'))
        audio = json.loads((folder / 'fighter-skill-audio.json').read_text('utf8'))
        self.assertEqual(scripts, graphics['scripts'])
        self.assertEqual(images, set(graphics['image_candidates']))
        self.assertEqual(sounds, set(audio['roots']))
        for pack in graphics['packages'] + audio['packages']:
            name = pack.get('output') or pack['path']
            self.assertEqual(hashlib.sha256((folder / name).read_bytes()).hexdigest(), pack['sha256'], name)

    def test_client(self):
        """离屏实绘覆盖左右各四阶段，保留差分和对象数量供复核。"""
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-client', '--lib',
                        'fighter_skill_render_stages'], cwd=ROOT, check=True)
        rows = json.loads((ROOT / 'artifacts/fighter-skills/render/frames.json').read_text('utf8'))
        for skill in (8, 12, 13, 86):
            for right in (False, True):
                self.assertEqual([r['phase'] for r in rows if r['skill'] == skill and r['right'] == right],
                                 ['start', 'active', 'end', 'clean'])
        render_report(rows)


if __name__ == '__main__':
    unittest.main()
