"""悲鸣洞穴普通路线的原版指令、整房战斗、消息回放和离屏绘制。"""
import json
import subprocess
import unittest
from pathlib import Path

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_passive_action import PassiveActionMachine
from reference_npk import filename_key, read_index, sha256
from town_area_resources import load_sources

ROOT = Path(__file__).resolve().parents[1]


def proc_count(entry, hp):
    """原 AE5320 / AE6890 运行无 MOTION 的 HP <= 1% 组，截获 AFDB50，不执行网络。"""
    m = PassiveActionMachine()
    row = m.obj + 0x11000
    record = row + 0x200
    head = m.obj + 0x14000
    m.write(m.obj + 0x128, m.action)
    m.write(m.action + 0x20, 0)
    m.write(m.action + 0x90, row, row + 0x1c, row + 0x1c)
    m.write(row, 0, record, record + 5 * 0x34, record + 5 * 0x34, 0, 1, 1)
    for code, *args in [(0x19, 0), (0x1a,), (0x17, 4, 1, 7), (0x1a,), (0x32, 6, 0, 1)]:
        m.write(record, code)
        ptr = record + 0x1000
        m.write(record + 0x28, ptr, ptr + 4 * len(args))
        m.write(ptr, *args)
        record += 0x34
    # 只替换外部对象接口、清理、分配和行为提交。WHICH、生命比较和 LIMIT 使用原指令。
    m.write(head, head, head, head)
    m.write(m.action + 0x2b0, head)
    m.stub(0x4ae4a0, 1)
    m.stub(0xae3f10, 0)
    m.stub(0x4a8e70, 0, result=1)
    m.stub(0xc5ba03, 0, result=m.obj)
    m.stub(0xafdb50, 4, 4)
    m.stub(0xc5b6da, 0, result=m.obj + 0x13000)
    table = head + 0x200
    m.write(m.obj, table)
    for offset, count, result in [(0x2c, 1, {0x11: 1, 0x21: 0}),
                                  (0x114, 0, m.action), (0x240, 0, hp), (0x244, 0, 125326)]:
        address = m.stop + 0x1000 + offset
        m.write(table + offset, address)
        m.stub(address, count, count, result=result)
    for _ in range(2):
        m.call(entry, m.action, m.obj, 0, 0)
    return [args[3] for pc, _, args in m.log if pc == 0xafdb50]


class ScreamingCave(unittest.TestCase):
    """隔离运行用户提供的 Citris-60 映像及项目测试。"""

    def test_spit_choice(self):
        """以两份喷射动作的原随机表运行 AE34A0，包含重复槽和取余回绕。"""
        for slot in (10, 11):
            for draw, expected in enumerate((slot, slot, 13, slot)):
                m = PassiveActionMachine()
                row = m.obj + 0x10000
                ptr, cursor = row + 0x100, row + 0x200
                m.write(row + 0x28, ptr, ptr + 20)
                m.write(ptr, 2, 3, slot, slot, 13)
                m.write(cursor, 0)
                m.stub(0x92b830, 0, result=draw)
                self.assertEqual(m.call(0xae34a0, m.action, row, cursor), expected)
                self.assertEqual(m.read(cursor), 5)

    def test_think_gate(self):
        """原 545A60、545A20 分别在检查状态前计时，攻击中不更新落点或执行选招。"""
        for state in (8, 3, 0):
            for elapsed in (499, 500):
                with self.subTest(state=state, elapsed=elapsed):
                    m = PassiveActionMachine()
                    ai = m.obj + 0x12000
                    m.write(m.obj, 0xdf48a4)
                    m.write(m.obj + 0x3008, ai)
                    m.write(ai + 8, 500, 1000)
                    m.stub(0x402180, 0, result=500)
                    m.stub(0xbc3b90, 0, result=elapsed)
                    m.stub(0xbc3c70, 0)
                    m.stub(0xbc3bf0, 2, 2)
                    m.stub(0x7a6df0, 0, result=state)
                    m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                    m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                    # 两个计时器的当前阈值均模拟为 500，重新计时时分别读取 1000 和 500。
                    m.run(0x7ac937, 0x7ac970 if elapsed == 500 and state == 0 else 0x7ac977)
                    m.run(0x7ac99a, 0x7ac9d1 if elapsed == 500 and state == 0 else 0x7acaa8)
                    self.assertEqual([(this, args) for pc, this, args in m.log if pc == 0xbc3bf0],
                                     [(ai + 0x284, [1000, 0]), (ai + 0x254, [500, 0])] if elapsed == 500 else [])

    def test_loop_end(self):
        """原末帧分支和 ACT 的 END 提交条件，比较十帧循环与非循环动画。"""
        for looping in (False, True):
            m = PassiveActionMachine()
            ani, frames, base = m.obj + 0x8000, m.obj + 0x10000, m.stack - 0x100
            m.write(ani + 0x168, 2 if looping else 0)
            m.write(base - 0xc, ani + 0x168)
            m.write(ani + 0x60, frames, frames + 10 * 0x8c)
            for reg, value in [(UC_X86_REG_EBP, base), (UC_X86_REG_ESP, base - 0x500),
                               (UC_X86_REG_ESI, ani), (UC_X86_REG_EDI, ani + 0x5c),
                               (UC_X86_REG_EBX, 9), (UC_X86_REG_EAX, 10)]:
                m.cpu.reg_write(reg, value)
            m.run(0xadab4b, 0xadab8f if looping else 0xadabd0)
            if looping:
                self.assertEqual(m.read(m.cpu.reg_read(UC_X86_REG_ESP)), 0)
            self.assertEqual(bool(m.read(ani + 0x168) & 0x20), not looping)
            m.write(m.action + 0x20, ani)
            m.write(m.action + 0xad, 1)
            m.cpu.reg_write(UC_X86_REG_ESI, m.action)
            m.run(0xae78f7, 0xae7a6f if looping else 0xae792e)

    def test_state_recovery(self):
        """状态 8 使用 ACT 时没有普通 ANI，状态 3 仅在硬直到期时请求回到 0。"""
        for state, elapsed, reset in [(8, 500, False), (3, 499, False), (3, 500, True)]:
            m = PassiveActionMachine()
            m.write(m.obj, 0xdf48a4)
            m.write(m.obj + 0xd8, 0)
            m.write(m.obj + 0x11c, m.action)
            m.stub(0x402180, 0, result=500)
            m.stub(0xbc3b90, 0, result=elapsed)
            m.stub(0x4fc5b0, 5, 5)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.cpu.reg_write(UC_X86_REG_EDI, state)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.run(0x4cc225, 0x4cd007)
            self.assertEqual([args for pc, _, args in m.log if pc == 0x4fc5b0],
                             [[0] * 5] if reset else [])

    def test_proc(self):
        """不带 ON 的处理动作响应受击和自身注销，同组只允许触发一次。"""
        self.assertEqual(proc_count(0xae5320, 1254), [])
        self.assertEqual(proc_count(0xae5320, 1253), [1])
        self.assertEqual(proc_count(0xae6890, 0), [1])
        self.assertEqual(proc_count(0xae5820, 0), [])

    def test_captain(self):
        """7DF820 保留致死拦截和取整，隔离登记表和基类赋值。"""
        for captain, value, expected in [(1, -10, 4177), (1, 1, 1), (0, 0, 0)]:
            m = PassiveActionMachine()
            m.stub(0x7df660, 0, result=captain)
            m.write(m.obj, m.obj + 0x10000)
            m.write(m.obj + 0x10244, m.stop + 0x1000)
            m.stub(m.stop + 0x1000, 0, result=41775)
            m.stub(0x507180, 3, 3)
            m.call(0x7df820, m.obj, value, 0, 1)
            self.assertEqual([args[0] for pc, _, args in m.log if pc == 0x507180], [expected])
            self.assertEqual(m.read(m.obj + 0x3140), int(captain and value <= 0))

    def test_resources(self):
        """独立读取增量包和原 NPK 的目录，逐项比较 IMG 和音效正文。"""
        client = load_sources()['client']
        root = ROOT / 'dnf-client'
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        indices = {}

        def contents(path):
            """按 EXE 文件名表解出索引，读取时只选取本房引用的条目。"""
            if path not in indices:
                with path.open('rb') as stream:
                    rows = read_index(stream, path.stat().st_size, key)
                indices[path] = {row['path'].lower().replace(chr(92), '/'): row for row in rows}
            return indices[path]

        def body(path, name):
            """依据当前包自己的起始偏移和长度取出原始数据。"""
            entry = contents(path)[name]
            with path.open('rb') as stream:
                stream.seek(entry['offset'])
                return stream.read(entry['bytes'])

        for manifest in ['dungeon-screaming-cave-resources.json', 'screaming-cave-audio.json']:
            data = json.loads((root / manifest).read_bytes())
            if manifest == 'screaming-cave-audio.json':
                self.assertTrue({'R_ROBBER_ATK', 'R_ROBBER_HOE', 'ROBBER_HOE_STUCK'} <= set(data['roots']))
            else:
                base = 'passiveobject/actionobject/monster/screamingcave/comein/'
                for script in ('action/buffalo_stay1.act', 'action/buffalo_sit.act',
                               'particle/flash.ptl', 'animation/flash.ani'):
                    self.assertIn(base + script, data['scripts'])
                self.assertIn('sprite/common/commoneffect/status_effect/hpre.img', data['image_candidates'])
            for package in data['packages']:
                if 'output' in package:
                    path = root / package['output']
                    sources = {e['path']: client / 'ImagePacks2' / e['source']
                               for e in package['entries']}
                else:
                    path = root / package['path']
                    sources = {e: client / package['source'] for e in package['entries']}
                    self.assertEqual(sha256(client / package['source']), package['source_sha256'])
                self.assertEqual(sha256(path), package['sha256'])
                self.assertEqual(set(contents(path)), set(sources))
                for name, source in sources.items():
                    self.assertEqual(body(path, name), body(source, name), name)

    def test_replay(self):
        """使用原地图、脚本和本地资源，不修改角色库。"""
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-game',
                        '-p', 'dnf-client', '-p', 'dnf-server', '--lib', '--bin', 'dnf-server',
                        '--', 'screaming_cave', 'mob_ai_control', 'mob_destination', 'monster_act_', 'noirpera_proc', 'noirpera_fatal_proc',
                        'last_actions_', 'noirpera_destroy_peer', 'noirpera_audio_',
                        'native_behavior_reflection', 'monster_salvo_conditionals', 'breakable_fairy', 'reflect_guard_mark',
                        'monster_salvo_burrow', 'noirpera_ghoul_combination',
                        'breakable_change_action_file', 'breakable_map_creatures',
                        'summon_template_parameters', 'town::draw_order::'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
