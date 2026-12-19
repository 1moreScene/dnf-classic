"""从同版本 PVF 独立生成套装与穿戴组合的期望值，交给客户端实际组行函数核对。"""
import json
import os
import re
import struct
import subprocess
import tempfile
import unittest
from collections import defaultdict
from pathlib import Path

from reference_pvf import Archive
from test_pvf import ROOT, decode, TOKEN_RE
from reference_game_windows_exe import OriginalGameWindows
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_EBX, UC_X86_REG_ESP,
                               UC_X86_REG_ECX, UC_X86_REG_ESI, UC_X86_REG_EIP)

CLIENT = ROOT / 'dnf-client'


def value(body, tag):
    """按独立词法器划分的段读取单值，空的说明段没有正文。"""
    return next(iter(body.get(tag, [])), '')


def parse(text):
    """独立扫描顶层声明和逐档说明，不用客户端导出的套装关系。"""
    root = defaultdict(list)
    bonuses = []
    section = root
    for token in TOKEN_RE.finditer(text):
        kind, s = token.lastgroup, token.group()
        if kind == 'tag':
            tag = s.lower()[1:-1]
            if tag in ('set ability', 'piece set ability'):
                section = defaultdict(list)
                bonuses.append(section)
                section[tag] = []
            elif tag in ('/set ability', '/piece set ability'):
                section = root
        elif kind in ('quoted', 'atom'):
            section[tag].append(s[1:-1] if kind == 'quoted' else s)
    return root, bonuses


def strings(path):
    """读取客户端实际挂载的 GBK 文本，保留空值。"""
    return {k: v.replace('\\n', '\n') for line in (CLIENT/path).read_text('gbk').splitlines()
            if '>' in line and not line.startswith('//') for k, v in [line.split('>', 1)]}


def reference():
    """按列表、主件指针和部位索引分别建表，保留引用同一成员清单的不同来源。"""
    archive = Archive.open(CLIENT/'Script.pvf')
    labels = strings('Strings/equipment.txt')
    numbered = strings('native/ui-numbered-zh.str')
    evidence = json.loads((ROOT/'docs/pvf-script/evidence/equipment-exe.json').read_bytes())
    slots = {s['name']: s['slot'] for s in evidence['slots']}

    def read(path):
        """独立解码每个原始条目。"""
        return decode(archive.read(path.replace('\\', '/').lower()))[1]

    def label(s):
        """解析 EQU 原文或中文表引用，缺失的必需文本不能被跳过。"""
        return labels[s[4:-1]] if s.startswith('<3::') else s

    cpu = OriginalGameWindows()

    def aura(args):
        """8D718A 的三个实有整套属性枚举，执行 9D2690 到语言表调用并读取参数。"""
        name, op, amount, radius = args
        kind = {'hp max': 0x0d, 'dark element': 0x16, 'hit recovery': 0x1e}[name]
        assert op == '+'
        cpu.write(cpu.stack, cpu.stop, kind, 0, int(amount), int(radius), cpu.manager)
        cpu.cpu.reg_write(UC_X86_REG_ESP, cpu.stack)
        cpu.cpu.emu_start(0x9d2690, 0x9d281d, count=1000)
        sp = cpu.cpu.reg_read(UC_X86_REG_ESP)
        return numbered[str(cpu.read(sp))] % (cpu.read(sp+4), cpu.read(sp+8), '')

    def definition(source, members, script):
        """每个效果保留脚本件数与两种正文，整套效果对应键零。"""
        doc, bonuses = script
        effects = []
        for row in bonuses:
            n = int(value(row, 'piece set ability') or 0)
            prefix = 'parameter' if n else 'fullset'
            fixed = value(row, 'fullset explain')
            brief = label(fixed or value(row, prefix + ' basic explain'))
            detail = label(fixed or value(row, prefix + ' detail explain')) or brief
            title = f"[{n}]" + numbered[str(0x4a6c)] if n else ''
            blank = not (brief or detail or any(v for k, v in row.items() if k != 'piece set ability'))
            extra = ''
            if row.get('item aura'):
                extra = aura(row['item aura'])
            if row.get('room list move speed rate'):
                rate = float(value(row, 'room list move speed rate'))
                extra = (numbered[str(0x4e36)] % (0, rate * 100)).replace('%%', '%')
            # 此版整套与计件的负向数值均为抗性，按脚本计行，说明文字不参与。
            negative = sum(k.endswith(' resistance') and float(v[0]) < 0
                           for k, v in row.items() if len(v) == 1)
            effects.append([n, title, brief, detail, blank, extra, negative])
        assert effects and len({b[0] for b in effects}) == len(effects)
        assert len(members) == len({m[0] for m in members})
        return dict(source=source, title=label(value(doc, 'set name')), members=members,
                    effects=sorted(effects), targets=[])

    docs, regular, part, excluded = {}, {}, {}, []
    parts = read('etc/equipmentpartset.etc')
    for block in re.findall(r'(?is)\[equipment part set\](.*?)\[/equipment part set\]', parts):
        row = [m.group().strip(chr(96)) for m in TOKEN_RE.finditer(block) if m.lastgroup in ('atom', 'quoted')]
        index = int(row[0])
        assert index not in part and (len(row) - 2) % 4 == 0
        members = [[slots[row[i+1]], label(row[i]), []] for i in range(2, len(row), 4)]
        part[index] = definition(f'part {index}', members, parse(read('equipment/' + row[1])))
        if all(slot < 9 for slot, _, _ in members):
            # 同版 Strings/equipment.txt 保留装扮套装中文名，按 EQU 文件名独立核对。
            key = row[1].split('/')[-1].split('.')[0] + '_set_name'
            part[index]['title'] = labels.get(key, part[index]['title'])
    listing = re.findall(r'(\d+)\s+\x60([^\x60]+)\x60', read('equipment/equipment.lst'))
    for number, path in listing:
        body = read('equipment/' + path)
        if re.search(r'\[(part set index|set item(?: master)?)\]', body, re.I):
            docs[int(number)] = parse(body)

    # 用独立中文表中的英文名、图标和部位核对两代成员，不用生产代码的路径配对结果。
    def identity(doc):
        """同一套装内各代对应件必须具有相同的名称、图标和部位资料。"""
        return label(value(doc, 'name2')), doc['icon'], doc['equipment type']

    replacements = {}
    for item, (doc, abilities) in docs.items():
        ids = doc.get('set item')
        if not ids or str(item) in ids:
            continue
        old, old_abilities = docs[int(ids[0])]
        assert ids == old['set item'] and abilities == old_abilities
        assert identity(doc) == identity(old)
        paired = [str(item)]
        for member in ids[1:]:
            original = docs[int(member)][0]
            assert value(original, 'set item master') == ids[0]
            if value(original, 'equipment type') == '[title name]':
                paired.append(member)
                continue
            candidate, = [n for n, (other, _) in docs.items()
                          if str(n) not in ids and value(other, 'set item master') == ids[0]
                          and identity(other) == identity(original)]
            assert candidate not in replacements
            replacements[candidate] = item
            paired.append(str(candidate))
        doc['set item'] = paired
    assert len(replacements) == 66 and len(set(replacements.values())) == 24
    for member, master in replacements.items():
        docs[member][0]['set item master'] = [str(master)]

    def gear(item):
        """用脚本部位和最大耐久决定合法替代件，不按物品编号段推断。"""
        doc = docs[item][0]
        return [item, slots[value(doc, 'equipment type')], int(value(doc, 'durability') or 0)]

    for item, (doc, abilities) in docs.items():
        if doc.get('set item'):
            members = [[gear(i)[1], label(value(docs[i][0], 'name')), [gear(i)]]
                       for i in map(int, doc['set item'])]
            regular[item] = definition(f'EQU {item}', members, (doc, abilities))
    for item, (doc, _) in docs.items():
        target = gear(item)
        idx = int(value(doc, 'part set index') or -1)
        master = int(value(doc, 'set item master') or -1)
        if idx != -1:
            group = part[idx]
            for slot, _, variants in group['members']:
                if slot == target[1]:
                    variants.append(target)
        elif item in regular or master != -1:
            group = regular[item if item in regular else master]
        else:
            excluded.append(item)
            continue
        group['targets'].append(target)
    groups = [*regular.values(), *part.values()]
    assert all(g['targets'] and all(row[2] for row in g['members']) for g in groups)
    return dict(groups=groups, excluded=excluded, equipment=len(listing))


class ItemSets(unittest.TestCase):
    """验证本地安装的 Citris 数据和真实客户端输出。"""

    def test_all_sets(self):
        """逐件逐件数核对简详说明，并对每个定义遍历全部成员子集。"""
        fixture = reference()
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)/'sets.json'
            path.write_text(json.dumps(fixture, ensure_ascii=False), encoding='utf8')
            result = subprocess.run(['cargo', 'test', '-p', 'dnf-client', '--lib',
                                     'verify_set_windows', '--', '--ignored', '--nocapture'],
                                    cwd=ROOT, env=dict(os.environ, DNF_SET_REFERENCE=str(path)),
                                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=600)
            output = result.stdout.decode('utf8', 'replace')
            self.assertEqual(result.returncode, 0, output)
            self.assertIn('1 passed', output)
            print(output, flush=True)

    def test_native_activation(self):
        """隔离执行原版计数、损坏、整套标志和计件标题颜色分支。"""
        m = OriginalGameWindows()
        actor, table, group, count = 0x2020000, 0x2021000, 0x2022000, 0x2023000
        first, second, third = 0x2030000, 0x2031000, 0x2032000
        ids = group + 0x800
        m.write(0x10dc134, actor)
        m.write(actor, table)
        m.write(table + 0x44c, m.stop + 0x10)
        m.write(table + 0x18, m.stop + 0x30)
        m.write(table + 0x118, 0x4f7a10)
        # 仅在隔离映像中用数组代替穿戴查询，原始物品编号由 +18 返回的记录提供。
        code = m.cpu.mem_write
        code(m.stop + 0x10, bytes.fromhex('8b442404 8b448104 c20400'))
        code(m.stop + 0x30, bytes.fromhex('8bc1 c3'))
        code(0x402180, bytes.fromhex('8b01 c3'))
        # 原 map 的键零查询返回 end（计件）或一个有效节点（整套）。
        code(0x4974d0, bytes.fromhex('8b442404 8b11 8910 c20800'))
        m.write(ids, 1, 2, 3)
        m.write(group + 0x674, ids, ids+12)
        m.write(group + 0x680, 0, 0, 0)
        for i, item in enumerate((first, second, third), 1):
            m.write(item, table, 0, i)
            m.write(item+0x130, 10)
            m.write(item+0x700, 10)
            m.write(item+0x760, ids, ids+12, 0, group+0x680)
            m.write(item+0x780, -1)
            m.write(item+0x790, actor)
            m.write(actor+4*i, item)
        m.write(second+0x700, 0)
        self.assertEqual(m.call(0x4f7a10, second), 1)
        for part in (False, True):
            for item in (first, second, third):
                m.write(item+0x780, 7 if part else -1)
            for same in (False, True):
                m.write(third+8, 3 if same else 4)
                m.write(third+0x780, (7 if same else 8) if part else -1)
                m.write(count, 0)
                m.call(0x9d3a40, 0, count, first, group)
                self.assertEqual(m.read(count), 3 if same else 2)
        # 只替换“是否为整套主件”和“是否为部位主件”的识别。保留 4669D0 的成员循环。
        code(0x466800, bytes.fromhex('b001 c3'))
        code(0x4668f0, bytes.fromhex('30c0 c3'))
        m.write(group+0x680, 1)
        for durability, third_id, expected in ((0, 3, 0), (1, 3, 1), (1, 4, 0)):
            m.write(second+0x700, durability)
            m.write(third+8, third_id)
            m.call(0x4669d0, first)
            self.assertEqual(m.read(first+0x77c) & 255, expected)
        # 主件标志为真时仍须指针命中本人穿戴；同编号副本会清除整套亮色。
        for equipped in (0, 1):
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.write(m.stack - 0x29, equipped)
            m.cpu.emu_start(0x9d6c1a, 0x9d6c29, count=10)
            self.assertEqual(m.read(m.stack + 0xb) & 255, equipped)
        for n in range(1, 10):
            for equipped in range(10):
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.cpu.reg_write(UC_X86_REG_EDI, n)
                m.write(m.stack+0xc, 0xffedd568)
                m.write(m.stack+0x28, equipped)
                m.cpu.emu_start(0x9d696c, 0x9d6983, count=20)
                self.assertEqual((m.read(m.stack-0x14), m.cpu.reg_read(UC_X86_REG_EBX)),
                                 (0xff1eff96, 0xffedd568) if equipped >= n else (0xff808080, 0xff808080))

    def test_stuck_colors(self):
        """从两处原始浮点比较执行至加行虚调用，仅代替属性读取、取词和格式化。"""
        m = OriginalGameWindows()
        m.cpu.mem_write(0x438b60, bytes.fromhex('d901 c3'))
        for fn in (0x44a260, 0xb2eb90, 0xc5da93, 0xc5d40b):
            m.cpu.mem_write(fn, b'\xc3')
        for full, start in [(False, 0x9c6e1a), (True, 0x9d5924)]:
            for normal in (0xffedd568, 0xff808080):
                for value in (-2., 1.):
                    m.write(m.manager, m.manager + 0x800)
                    m.write(m.manager + 0x850, m.stop)
                    m.write(m.stack + 8, m.manager, 0, normal)
                    m.cpu.mem_write(m.manager + 0x2fc, struct.pack('<f', value))
                    for reg, val in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x1000),
                                     (UC_X86_REG_ESI, m.manager), (UC_X86_REG_EDI, m.manager),
                                     (UC_X86_REG_ECX, m.manager), (UC_X86_REG_EBX, normal if full else m.manager)]:
                        m.cpu.reg_write(reg, val)
                    m.cpu.emu_start(start, m.stop, count=100)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
                    self.assertEqual(m.read(m.cpu.reg_read(UC_X86_REG_ESP) + 16),
                                     0xffac8faf if value > 0 else normal)
