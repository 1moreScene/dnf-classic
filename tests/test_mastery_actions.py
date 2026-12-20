"""对照同版原动作表、隔离执行的列选择和 Citris 客户端图像。"""
import json
import os
import re
import subprocess
import sys
import unittest
from pathlib import Path
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_physics_exe import OriginalPhysics

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from equipment_effect_evidence import Archive, decode
from mastery_actions_evidence import build, OUT
from mastery_action_resources import collect, sha, filename_key, read_index, load_sources


def native_column(machine, stage, count):
    """执行 7950E6..795138 原表选择，夹具只提供角色的段号、段数和栈帧。"""
    base = machine.vector
    machine.cpu.reg_write(UC_X86_REG_EBP, base)
    machine.cpu.reg_write(UC_X86_REG_ESI, machine.obj)
    machine.write_i(machine.obj+0x37b0, stage)
    machine.write_i(machine.obj+0x37b4, count)
    machine.write_i(base-0x18, -1)
    machine.cpu.emu_start(0x7950e6, 0x795138, count=30)
    return machine.read_i(base-0x18)


def native_alternate(machine, sequence):
    """按输入顺序执行原版段号读写片段，跳过外部状态分派和素材挂接。"""
    cpu = machine.cpu
    cpu.reg_write(UC_X86_REG_ESI, machine.obj)
    cpu.reg_write(UC_X86_REG_EBP, machine.vector)
    cpu.emu_start(0x77cff9, 0x77d010, count=10)
    for step, skill in enumerate(sequence):
        if skill == 67:
            cpu.emu_start(0x78fdbf, 0x78fdc9, count=5)
            index = cpu.reg_read(UC_X86_REG_EAX)
        elif step:
            # 交替序列中普攻的上一击必为里鬼，4EDEEF 直接提交 EAX 指向的覆盖值。
            cpu.emu_start(0x4edec2, 0x4edeef, count=6)
            index = machine.read_i(cpu.reg_read(UC_X86_REG_EAX))
        else:
            index = 0
        cpu.emu_start(0x79d039, 0x79d043, count=2)
        cpu.reg_write(UC_X86_REG_EAX, index)
        if skill == 67:
            cpu.emu_start(0x79d2d0, 0x79d2e3, count=6)
        else:
            cpu.emu_start(0x79d702, 0x79d708, count=2)
        yield index, machine.read_i(machine.obj + 0x2ce8)


def entries(path, key):
    """用独立索引读回每张 IMG 并按载荷计算摘要。"""
    result = {}
    with path.open('rb') as stream:
        for entry in read_index(stream, path.stat().st_size, key):
            stream.seek(entry['offset'])
            result[entry['path'].lower()] = sha(stream.read(entry['bytes']))
    return result


class MasteryActions(unittest.TestCase):
    """对比实际安装的动作、攻击列，另测完整输入、对象生命周期与收包。"""

    def test_ashen_fork_sound(self):
        """从 639DF3 取原字符串参数，隔离执行 4AAE9F 的首次更新和再次更新。"""
        m = OriginalPhysics()
        cpu = m.cpu
        cpu.reg_write(UC_X86_REG_ESI, m.obj)
        cpu.reg_write(UC_X86_REG_ESP, m.vector)
        cpu.emu_start(0x639df3, 0x639e0c, count=100)
        self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), m.obj + 0x7c8)
        stack = cpu.reg_read(UC_X86_REG_ESP)
        source, length = m.read_i(stack), m.read_i(stack + 4)
        tag = cpu.mem_read(source, 2 * length).decode('utf-16-le')
        self.assertEqual(tag, 'SAJAHU_SPREAD')
        manifest = json.loads((ROOT / 'dnf-client/swordman-skill-audio.json').read_bytes())
        self.assertIn(tag, manifest['tags'])
        # 仅提供长字符串存储和播放虚函数，保留原版已播放标记及分支。
        m.write_i(m.obj + 0x7cc, source)
        m.write_i(m.obj + 0x7e0, length)
        m.write_i(m.obj, m.table)
        m.write_i(m.table + 0x118, m.stop)
        cpu.emu_start(0x4aae9f, m.stop, count=30)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), m.stop)
        self.assertEqual(m.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4), source)
        cpu.emu_start(0x4aaed1, 0x4aaed8, count=1)
        cpu.emu_start(0x4aae9f, 0x4aaed8, count=30)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x4aaed8)

    def test_draw_weapon_gate(self):
        """隔离执行 78C7F8 到拔刀追击输入或退出。夹具仅供给外部技能、武器和动作字段。"""
        m = OriginalPhysics()
        cpu = m.cpu
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        skills = json.loads(OUT.read_bytes())['skills']
        columns = {}
        for skill in (4, 13, 14):
            text = decode(pvf.read(skills[str(skill)][0]))[1]
            columns[skill] = list(map(int, text.split('[static data]', 1)[1].split('[/static data]', 1)[0].split()))
        m.write_i(m.obj, m.table)
        m.write_i(m.obj + 0xd8, m.owner)
        # 6A0 以编号代替技能指针，562570 按该编号取同版静态列。
        for method, pop in [(0x644, 0), (0x670, 4), (0x6a0, 4)]:
            m.write_i(m.table + method, m.code + method)
            cpu.mem_write(m.code + method, bytes([0xc2, pop, 0]))
        cpu.mem_write(0x562570, bytes([0xc2, 8, 0]))

        def supply(cpu, address, size, data):
            """保留全部原比较与分支，外部读取仅返回测试给定的属性。"""
            if address == 0x78c8ad:
                cpu.emu_stop()
                return
            arg = m.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4)
            if address == m.code + 0x644:
                value = weapon
            elif address == m.code + 0x670:
                value = passive if arg == 27 else rank
            elif address == m.code + 0x6a0:
                value = arg
            else:
                value = columns[cpu.reg_read(UC_X86_REG_ECX)][arg]
            cpu.reg_write(UC_X86_REG_EAX, value)

        for address in (0x78c8ad, m.code + 0x644, m.code + 0x670, m.code + 0x6a0, 0x562570):
            cpu.hook_add(UC_HOOK_CODE, supply, begin=address, end=address)
        for weapon in (0, 1, 2, 3, 5):
            for phase, frame, passive, rank in [(0, 7, 1, 7), (0, 8, 0, 7), (0, 8, 1, 6),
                                                (0, 8, 1, 7), (0, 9, 1, 10), (1, 8, 1, 7)]:
                m.write_i(m.obj + 0x3804, phase)
                m.write_i(m.owner + 0xf8, frame)
                cpu.reg_write(UC_X86_REG_ESI, m.obj)
                cpu.reg_write(UC_X86_REG_EDI, 0)
                cpu.reg_write(UC_X86_REG_ESP, m.vector)
                cpu.emu_start(0x78c7f8, 0x78c982, count=150)
                accepts = weapon in (1, 5) and phase == 0 and frame >= 8 and passive and rank >= 7
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x78c8ad if accepts else 0x78c982)

    def test_actions(self):
        """五种武器逐段执行，包含阈值两侧和重用同一主体的段。"""
        report = build()
        self.assertEqual(json.loads(OUT.read_bytes()), report)
        machine = OriginalPhysics()
        result = subprocess.run(
            ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib',
             'mastery_actions', '--', '--nocapture', '--test-threads=1'],
            cwd=ROOT, env=dict(os.environ, DNF_MASTERY_COMPARE='1'),
            stdout=subprocess.PIPE, text=True, encoding='utf8', check=True)
        actual = [json.loads(x) for x in re.findall(r'combo (\[.*?\])', result.stdout)]
        alternating = [json.loads(x) for x in re.findall(r'alternate (\[.*?\])', result.stdout)]
        for name in ('mastery_actions_alternate', 'mastery_actions_upper_input',
                     'mastery_actions_upper_gate', 'mastery_actions_great_sword_draw',
                     'mastery_actions_ashen'):
            self.assertIn(name + ' ...', result.stdout)
        for weapon in (0, 1, 2, 3, 5):
            for first in (0, 1):
                rows = [(skill, n, override) for w, f, skill, n, override in alternating
                        if (w, f) == (weapon, first)]
                sequence = []
                while sequence.count(-1) < 3 and sequence.count(67) <= report['lengths'][weapon]:
                    sequence.append(67 if (len(sequence) + first) % 2 else -1)
                self.assertEqual([s for s, _, _ in rows], sequence)
                self.assertEqual([(n, override) for _, n, override in rows],
                                 list(native_alternate(machine, sequence)))
        tables = report['combo']
        expected = [[i//4, i % 4, m, tables['0xdea028'][i]]
                    for i, m in enumerate(tables['0xde9fc8']) if m >= 0]
        self.assertEqual(actual, expected)
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')

        def row(skill, level):
            """独立选择地下城技能行，不调用 Rust 的修正函数。"""
            text = decode(pvf.read(report['skills'][str(skill)][0]))[1]
            values = text.split('[level info]', 1)[1].split('[/level info]', 1)[0].split()
            width = int(values[0])
            return list(map(int, values[1+(level-1)*width:1+level*width]))

        observed = [json.loads(x) for x in re.findall(r'triple (\[.*?\])', result.stdout)]
        values = row(8, 1)
        order = []
        for kind, stage, bonus, damage, lift in observed:
            count = 5 if kind in (1, 5) else 3
            col = native_column(machine, stage, count)
            self.assertEqual((bonus, damage), (values[col]-100, values[col+3]*100//values[col]))
            if stage == 4:
                self.assertEqual(lift, row(13, 7)[2] if kind == 1 else row(4, 7)[3])
            order.append((kind, stage))
        self.assertEqual(order, [(k, n) for k, size in [(0, 3), (1, 5), (2, 3), (3, 3), (5, 5)]
                                 for n in range(size)])

    def test_resources(self):
        """按实际脚本枚举所需资源，核对新包和源包条目逐字节一致。"""
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        output = ROOT/'dnf-client'
        source = load_sources()['client']
        for prefix in ('mastery', 'masteryimpact', 'masteryblunt', 'masteryguard', 'masteryrush', 'moonlight', 'illusion', 'hundredsword', 'gorecross', 'wavehop', 'vanekhazan', 'steal'):
            manifest = json.loads((output/(prefix+'-resources.json')).read_bytes())
            needed, paths = collect(prefix)
            self.assertEqual(paths, manifest['scripts'])
            seen = set()
            for pack in manifest['packages']:
                path = output/pack['output']
                original = source/pack['source']
                self.assertEqual(sha(original.read_bytes()), pack['source_sha256'])
                self.assertEqual(sha(path.read_bytes()), pack['sha256'])
                current = entries(path, key)
                previous = entries(original, key)
                self.assertFalse(seen.intersection(current))
                self.assertEqual(current, {name: previous[name] for name in current})
                seen.update(current)
            self.assertEqual(needed, seen)


if __name__ == '__main__':
    unittest.main()
