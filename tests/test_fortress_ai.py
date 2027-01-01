"""陌路者要塞先前未自然触发的 31 槽。核对请求入口、外部换招和原房间更新。"""
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_passive_action import PassiveActionMachine
from audit_fortress import Archive, load_sources

ROOT = Path(__file__).resolve().parents[1]
CLIENT = ROOT / 'dnf-client'
# 四难度的 AI 与动作图在 fortress_ai_attack_graph 中独立枚举。这里保留原槽总数。
UNUSED = {56301: (8, [3]), 61708: (17, [4, 5, 6, 7, 8]), 56034: (11, [8])}


def request_machine(count, *, elapsed=2000, local=True, state=0, current=-1):
    """保留 CNAIMonster 的实际虚表、槽范围检查和参数向量写入。在取时、控制权和提交处隔离。"""
    m = PassiveActionMachine()
    vt = 0xdf48a4
    m.write(m.obj, vt)
    m.write(m.obj + 0x3018, 1)
    m.write(m.obj + 0x2610, m.slots, m.slots + count * 0x60)
    m.write(m.obj + 0x3008, m.obj + 0x10000)
    for offset, argc, value in [(0x23c, 0, state), (0x4dc, 0, current), (0x2a0, 5, 0), (0x2a4, 0, 0)]:
        m.stub(m.read(vt + offset), argc, argc, result=value)
    m.stub(0xbc3b90, 0, result=elapsed)
    m.stub(0x4a8e70, 0, result=int(local))
    m.stub(0x557bf0, 0)  # 释放前保留 407070 生成的参数。
    m.log.clear()
    return m


def submitted(m):
    """读取 +2A0 的状态和一项整数向量，并验证其后实际调用 +2A4。"""
    calls = [(pc, args) for pc, _, args in m.log if pc in (0x4fc5b0, 0x4fd040)]
    if not calls:
        return None
    (request, (state, vector, *flags)), (commit, _) = calls
    assert (request, commit, flags) == (0x4fc5b0, 0x4fd040, [0, 0, 0])
    start = m.read(vector + 4)
    assert m.read(vector + 8) == start + 4
    return state, m.read(start)


class FortressAI(unittest.TestCase):
    """指定槽提交只用于证明原槽有效。实际触发单独调用游戏更新。"""

    def test_admission(self):
        """直接执行 7AC3F0、7ABBC0，核对七个槽、上界、未选、入场、控制权和同招重入。"""
        for mob, (count, indices) in UNUSED.items():
            m = request_machine(count)
            for index in [-1, count, *indices]:
                m.write(m.obj + 0x300c, 0)
                m.log.clear()
                result = m.call(0x7ac3f0, m.obj, index) & 255
                self.assertEqual(result, int(index in indices), (mob, index))
                self.assertEqual(submitted(m), (8, index) if result else None, (mob, index))
                self.assertEqual(m.read(m.obj + 0x300c) & 255, result)
        # 61305 的事件脚本有返回 2 的分支，但原 MOB 只有两项。
        for index, options in [(2, {}), (1, dict(elapsed=1999)), (1, dict(local=False)),
                               (1, dict(state=14)), (1, dict(state=8, current=1))]:
            m = request_machine(2, **options)
            self.assertEqual(m.call(0x7ac3f0, m.obj, index) & 255, 0)
            self.assertIsNone(submitted(m))

    def test_bunker_cooldown(self):
        """从 53B707 的整数实参进入原冷却分支。槽 2 不存在时直接返回真，不读取虚构的开关。"""
        for slot, cooling in [(0, 0), (1, 0), (2, 1)]:
            m = request_machine(2)
            m.stub(0x402180, 0, result=1)  # 已存在的两项均启用。
            m.write(m.stack, 0, 0, 0, 0, m.stop)
            for reg, value in [(UC_X86_REG_EAX, slot), (UC_X86_REG_EDI, 0), (UC_X86_REG_ESI, m.obj),
                               (UC_X86_REG_ESP, m.stack), (UC_X86_REG_EBP, m.stack + 12)]:
                m.cpu.reg_write(reg, value)
            m.run(0x53b707, m.stop)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX) & 255, cooling)
            reads = [this for pc, this, _ in m.log if pc == 0x402180]
            self.assertEqual(reads, [] if cooling else [m.slots + slot * 0x60])

    def test_cube_dispatch(self):
        """7ACB80 在控制席传递来源、实际数量和二次转职标志。事件树及敌我查询用单独输入隔离。"""
        for local, enemy, choice, expected in [(1, 1, 1, (8, 1)), (1, 1, -1, None),
                                                (0, 1, 1, None), (1, 0, 1, None)]:
            m = request_machine(6, local=local)
            source = m.obj + 0x12000
            m.stub(m.read(0xdf48a4 + 0x38), 0, result=1)
            m.stub(0x4fb700, 1, 1, result=enemy)
            m.stub(0x546030, 4, 4, result=choice)
            m.stub(0x92b830, 0, result=0)
            m.write(m.obj + 0x2fa8, 100)
            m.call(0x7acb80, m.obj, source, 1, 0)
            events = [args for pc, _, args in m.log if pc == 0x546030]
            self.assertEqual(events, [[0, source, 1, 0]] if local and enemy else [])
            self.assertEqual(submitted(m), expected)

    def test_decision_result(self):
        """从 7AC9D1 执行到 7ACA25。隔离脚本求值和随机源，核实不另抽一个攻击槽。"""
        # 麦吉的 [intelligence] 首项为 90，正常攻击树可返回 4。
        for choice, roll, expected in [(-1, 0, None), (4, 89, (8, 4)), (4, 90, None)]:
            m = request_machine(8)
            m.write(m.obj + 0x2fa8, 90)
            m.stub(0x547560, 0)
            m.stub(0x546140, 1, 1, result=choice)
            m.stub(0x92b830, 0, result=roll)
            for reg, value in [(UC_X86_REG_ESI, m.obj), (UC_X86_REG_EBX, 0),
                               (UC_X86_REG_EBP, m.stack + 32), (UC_X86_REG_ESP, m.stack)]:
                m.cpu.reg_write(reg, value)
            m.run(0x7ac9d1, 0x7aca25)
            self.assertEqual([args for pc, _, args in m.log if pc == 0x546140], [[2]])
            self.assertEqual(submitted(m), expected)

    def test_external_actions(self):
        """检查原归档与项目挂载的房间、AI 及全部 ACT，防止漏算其他怪物或物件发出的攻击命令。"""
        scripts = json.loads((CLIENT / 'dungeon-fortress-resources.json').read_bytes())['scripts']
        source = Archive.open(load_sources()['client'] / 'Script.pvf')
        project = Archive.open(CLIENT / 'Script.pvf')
        # 直接扫描原文，和 Rust 解析的完整决策树交叉检查。目标点和移动脚本不返回攻击编号。
        owners = {'macgee': 56301, 'rocketman': 61708, 'poltergeistbookshelf': 56034}
        returns = {mob: set() for mob in UNUSED}
        types = Counter()
        placements = Counter()
        messages, replacements = [], set()
        jumps = 0
        for path, digest in scripts.items():
            suffix = Path(path).suffix
            if suffix not in ('.map', '.ai', '.mob', '.act'):
                continue
            types[suffix] += 1
            raw = project.read(path)
            self.assertEqual(hashlib.sha256(raw).hexdigest(), digest, path)
            original = source.read(path)
            if suffix == '.map':
                # 项目宽屏改过地图坐标。两份 MAP 都校验实际出现的怪物及其原 AI 类型。
                matches = rb'\b(?:56301|61708|56034)\b'
                ids = re.findall(matches, original)
                self.assertEqual(re.findall(matches, raw), ids, path)
                placements.update(map(int, ids))
                if ids:
                    for body in (original, raw):
                        ai = re.search(rb'\[monster specific ai\](.*?)\[/monster specific ai\]', body, re.S | re.I)
                        self.assertIsNotNone(ai, path)
                        self.assertEqual(set(re.findall(rb'`([^`]+)`', ai[1].lower())), {b'[normal]'}, path)
                continue
            self.assertEqual(original, raw, path)
            owner = Path(path).parts[-3] if suffix in ('.act', '.ai') else None
            if suffix == '.ai' and owner in owners and Path(path).name not in ('destinationselect.ai', 'movemethod.ai'):
                self.assertNotIn(b'[return str]', raw.lower(), path)
                values = re.findall(rb'\[return\]\s+(-?\d+)', raw, re.I)
                returns[owners[owner]].update(n for n in map(int, values) if n >= 0)
            if suffix != '.act':
                continue
            act = ' '.join(raw.decode('cp949', 'replace').upper().split())
            self.assertNotIn('[ATTACK_COMMAND]', act, path)
            if '[SEND MESSAGE]' in act:
                self.assertEqual(act.count('[SEND MESSAGE]'), act.count('[SEND MESSAGE] [ETC_COMMAND]'))
                messages.append((owner, act.split('[SEND MESSAGE] [ETC_COMMAND] ')[1].split(' [')[0]))
            if '[CHANGE ACTION FILE]' in act:
                replacements.add((owner, Path(path).name))
            if '[SET ACTION] [ATTACK]' in act:
                jumps += act.count('[SET ACTION] [ATTACK]')
                targets = re.findall(r'\[DO BEHAVIOR\] (\[[A-Z ]+\])', act)
                self.assertTrue(targets and set(targets) <= {'[ME]', '[CHECKUP OBJECT]'}, path)
                if '[CHECKUP OBJECT]' in targets:
                    self.assertEqual(set(re.findall(r'\[WHICH\] (\[[A-Z ]+\])', act)), {'[ME]'}, path)
        self.assertEqual(types, {'.map': 58, '.ai': 107, '.mob': 20, '.act': 271})
        self.assertEqual(placements, {56301: 2, 61708: 1, 56034: 2})
        self.assertEqual(returns, {56301: {0, 1, 2, 4, 5, 7}, 61708: {0, 9, 10, 11, 12, 13},
                                   56034: {0, 1, 2, 3, 4, 5, 6, 7, 9, 10}})
        self.assertEqual(jumps, 18)
        self.assertEqual(sorted(messages), [('darkcrow', '1 1 1000'), ('rod_boss', '1 1 5000')])
        self.assertEqual(replacements, {('launcher', 'break.act'), ('bunkertank', 'break.act')})

    def test_rooms(self):
        """单人控制席从地图行建房，逐帧运行 AI、受击、动作、号令和技能使用通知。"""
        tests = [
            'fortress_ai_attack_graph', 'odesa_rocket_ai', 'odesa_street_ai_ladder',
            'odesa_street_ai_order', 'odesa_street_ai_revenge', 'odesa_street_ai_broken',
            'grozni_natural_darkcrow', 'grozni_natural_cube', 'grozni_cube_event_boundary',
            'grozni_natural_bookshelf',
            'grozni_stonefly_difficulty', 'grozni_natural_melee',
        ]
        result = subprocess.run(
            ['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
             'test', '--offline', '--locked', '-p', 'dnf-game', '--lib', '--',
             '--nocapture', '--test-threads=1', *tests],
            cwd=ROOT, env={**os.environ, 'RUST_MIN_STACK': str(16 << 20)},
            stdout=subprocess.PIPE, text=True,
        )
        print(result.stdout, end='')
        result.check_returncode()
        passed = re.findall(r'^test .*::(\w+) \.\.\. ok$', result.stdout, re.M)
        self.assertCountEqual(passed, tests)


if __name__ == '__main__':
    unittest.main()
