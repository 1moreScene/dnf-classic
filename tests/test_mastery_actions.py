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
from reference_pvf import scene_revisions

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


def native_follow_up(machine, skill, stage, limit, frame):
    """隔离执行段号与帧门槛，到达 5619D0 前的技能查找或收招检查就停下。"""
    cpu = machine.cpu
    cpu.reg_write(UC_X86_REG_ESI, machine.obj)
    cpu.reg_write(UC_X86_REG_ESP, machine.vector)
    machine.write_i(machine.obj + 0xd8, machine.owner)
    machine.write_i(machine.owner + 0xf8, frame)
    if skill == 8:
        machine.write_i(machine.obj + 0x37b0, stage)
        machine.write_i(machine.obj + 0x37b4, limit)
        start, allow, skip = 0x78c6c8, 0x78c6f6, 0x78c7ab
    else:
        # 只测试移动段。402180 的两个外部取值在夹具内直接读取。
        cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        machine.write_i(machine.obj + 0x3578, stage)
        machine.write_i(machine.obj + 0x3580, limit)
        start, allow, skip = 0x78ee9a, 0x78eece, 0x78ef71
    cpu.mem_write(skip, b'\xf4')
    cpu.emu_start(start, allow, count=30)
    pc = cpu.reg_read(UC_X86_REG_EIP)
    if pc not in (allow, skip + 1):
        raise AssertionError(hex(pc))
    return pc == allow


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

    def test_blunt_jump(self):
        """原版 782170 执行首击后的技能允许判定，精通等级为角色修正后数值。"""
        import random
        from test_character_skill_availability import OriginalSkillAvailability, context
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        text = decode(pvf.read('skill/swordman/bluntmastery.skl'))[1]
        data = list(map(int, text.split('[static data]')[1].split('[/static data]')[0].split()))
        self.assertEqual(data[2], 5)
        machine = OriginalSkillAvailability()
        for kind, mastery, passive, enabled in (
            (2, 4, 1, True), (2, 5, 1, False), (2, 11, 1, False),
            (2, 11, 0, True), (1, 11, 1, True),
        ):
            c = context(random.Random(0x782170), 6)
            c['state'].update(jump_phase=1, jump_mode=0, jump_attack_count=1,
                              jump_attack_limit=1, cancel_requested=False)
            c['entries'] = list(range(222))
            c['job'].update(weapon_kind=kind, air_attack_override_active=False)
            for skill in c['skills']:
                skill.update(enabled=False, blocked=False, command_enabled=False, level=1)
            c['skills'][15].update(static_data=data, level=mastery)
            c['skills'][27]['level'] = passive
            self.assertEqual(machine.run_availability(c)['skills'][17][1], enabled,
                             (kind, mastery, passive))

    def test_blunt_impact_object(self):
        """执行 781D03 的实参压栈，隔离目标坐标接口及 4FA3A0 工厂。"""
        from unicorn.x86_const import UC_X86_REG_EBX
        from reference_passive_action import PassiveActionMachine
        m = PassiveActionMachine()
        m.write(m.custom, 0xdf48a4)
        m.stub(m.read(0xdf48a4 + 0x98), 0, result=321)
        m.stub(m.read(0xdf48a4 + 0x9c), 0, result=234)
        m.stub(0x4fa3a0, 0, 12)
        m.write(m.obj + 0x33f8, 651)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.reg_write(UC_X86_REG_EBX, m.obj)
        m.cpu.reg_write(UC_X86_REG_ESI, m.custom)
        m.run(0x781d03, 0x781d41)
        self.assertEqual(m.log[-1][0], 0x4fa3a0)
        self.assertEqual(m.log[-1][2][:7], [m.obj, 20059, 651, 321, 234, 0, 4])
        self.assertEqual(m.read(m.obj + 0x33f4) & 255, 1)

    def test_ashen_fork_sound(self):
        """银光落刃冲击波由 639DF3 写入首次更新的音效。"""
        self.check_object_sound(0x639df3, 0x639e0c, 'SAJAHU_SPREAD')

    def test_thrust_beams_sound(self):
        """连突刺的 20020 在 5ECCF8 写入剑气音，走与银光落刃相同的首次更新。"""
        self.check_object_sound(0x5eccf8, 0x5ecd13, 'THRUST_BEAMS')

    def check_object_sound(self, start, assign, expected):
        """提取原版构造器传给字符串赋值的实参，隔离执行 4AAE9F 的首次和再次更新。"""
        m = OriginalPhysics()
        cpu = m.cpu
        cpu.reg_write(UC_X86_REG_ESI, m.obj)
        cpu.reg_write(UC_X86_REG_ESP, m.vector)
        # 5ECCFD 写回的攻击加成使用独立存储，不参与音效选择。
        cpu.reg_write(UC_X86_REG_EAX, m.owner)
        cpu.emu_start(start, assign, count=100)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), assign)
        self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), m.obj + 0x7c8)
        stack = cpu.reg_read(UC_X86_REG_ESP)
        source, length = m.read_i(stack), m.read_i(stack + 4)
        tag = cpu.mem_read(source, 2 * length).decode('utf-16-le')
        self.assertEqual(tag, expected)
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
        # 宽屏只改场景。保留原映像、所有 SKL、SD、OBJ 及指令区间的逐项校验。
        expected = json.loads(OUT.read_bytes())
        self.assertIn(report['pvf_sha256'], scene_revisions(expected['pvf_sha256']))
        self.assertEqual(dict(expected, pvf_sha256=report['pvf_sha256']), report)
        machine = OriginalPhysics()
        result = subprocess.run(
            ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib',
             'mastery_actions', '--', '--nocapture', '--test-threads=1'],
            cwd=ROOT, env=dict(os.environ, DNF_MASTERY_COMPARE='1'),
            stdout=subprocess.PIPE, text=True, encoding='utf8', check=True)
        actual = [json.loads(x) for x in re.findall(r'combo (\[.*?\])', result.stdout)]
        alternating = [json.loads(x) for x in re.findall(r'alternate (\[.*?\])', result.stdout)]
        windows = {tuple(json.loads(x)) for x in re.findall(r'follow_frame (\[.*?\])', result.stdout)}
        self.assertEqual({(skill, limit) for skill, _, limit, _, _ in windows},
                         {(8, 3), (8, 5), (72, 4), (72, 5)})
        follow = OriginalPhysics()
        for skill, stage, limit, frame, enabled in windows:
            self.assertEqual(native_follow_up(follow, skill, stage, limit, frame), bool(enabled),
                             (skill, stage, limit, frame))
        for name in ('mastery_actions_triple_command', 'mastery_actions_rapid_command',
                     'mastery_actions_alternate', 'mastery_actions_upper_input',
                     'mastery_actions_objects',
                     'mastery_actions_upper_gate', 'mastery_actions_great_sword_draw',
                     'mastery_actions_ashen', 'mastery_actions_jump_light', 'mastery_actions_landing',
                     'mastery_actions_blunt_battle'):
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
