"""热血八番街原工厂、AI、动作及物件的双席回放。"""
import json
import os
import struct
from pathlib import Path
import subprocess
import tempfile
import unittest

from test_monster_slot_evidence import Constructors, dispatch

ROOT = Path(__file__).resolve().parents[1]
CASES = [
    [60, 11100, 0, 61300, 55, 0], [60, 11103, 2, 61301, 55, 0],
    [60, 11103, 5, 56303, 55, 0], [60, 11107, 0, 61303, 55, 0],
    [60, 11111, 0, 61306, 55, 0], [60, 11118, 4, 56301, 55, 0],
    [60, 11122, 3, 61305, 55, 0], [60, 11123, 3, 61708, 58, 3],
]


def replay(*args, **env):
    """从正式库测试入口加载原图及脚本。"""
    subprocess.run(['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
                    'test', '--locked', '--offline', '-p', 'dnf-game', '--lib',
                    '--', *args], cwd=ROOT, env={**os.environ, **env}, check=True)


class Odesa(unittest.TestCase):
    """原指令与 Rust 运行结果分别核对。"""

    def test_guard_vision(self):
        """原 547560 从单人候选表索敌，再检查护卫的追击和退避落点。"""
        from test_monster_control import OriginalMaster
        from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP

        m = OriginalMaster()
        target, ai = 0x2020000, 0x2060000
        m.write(m.obj + 0x3008, ai)
        m.write(ai, m.obj)
        m.write(ai + 0x248, 400, 1500, 1)  # rod_aradman.mob 的视野及缺省后视、换目标许可
        m.write(ai + 0x6c, 50)
        m.write(m.obj + 0x47c, 100)
        m.write(target, m.table, 130, 315, 0x111)
        m.write(target + 0x1e0, 45)
        m.write(m.world + 0x90, m.arr, m.arr + 4)
        m.write(m.arr, target)
        # 在公共夹具之外隔离异常状态查询和选敌语音。距离、视野、选敌和落点都走原指令。
        for offset, code in [(0x434, '31c0c20400'), (0x56c, 'c20800')]:
            m.write(m.table + offset, m.stop + offset)
            m.cpu.mem_write(m.stop + offset, bytes.fromhex(code))

        # MAP 11100 六个原始坐标，追加两组同纵深边界。玩家依次位于 (130,315) 和 (220,315)。
        guards = [(620, 229), (551, 237), (718, 259), (206, 261), (565, 278), (692, 321)]
        for px, distances in [(130, [572, 499, 618, 200, 453, 562]),
                              (220, [497, 425, 534, 186, 367, 472])]:
            m.write(target + 4, px)
            points = guards + [(px + 559, 315), (px + 560, 315)]
            for (x, y), distance in zip(points, distances + [559, 560], strict=True):
                with self.subTest(guard=(x, y), player_x=px):
                    m.write(m.obj + 4, x, y)
                    m.write(ai + 0x2d0, 0)
                    self.assertEqual(m.call(0x408580, m.obj, target, 0), distance)
                    # 目的地检查之后、思考时钟之前，无命令和旧目标时 7AC995 调用 547560。
                    m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                    m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                    m.cpu.emu_start(0x7ac977, 0x7ac99a, count=10000)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x7ac99a)
                    self.assertEqual(m.read(ai + 0x2d0), target if distance <= 559 else 0)
                    m.call(0x546520, ai, 0)
                    self.assertEqual(m.call(0x547660, ai) & 255, distance <= 559)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
                    if distance <= 559:
                        self.assertEqual(m.read(ai + 0x440), px + (22 if x >= px else -22))
                        self.assertEqual(m.read(ai + 0x444), 315)
                    # 7ACAA1 另可提交模式 2。横距大于 400 时，已有目标也会选择自己的位置。
                    if distance <= 559 and abs(x - px) > 400:
                        m.call(0x546520, ai, 2)
                        self.assertEqual(m.call(0x547660, ai) & 255, 1)
                        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
                        self.assertEqual((m.read(ai + 0x440), m.read(ai + 0x444)), (x, y))

    def test_dispatch(self):
        """从 7C22C0 和 610710 读取本区实际构造器及更新槽。"""
        from unicorn import UC_HOOK_CODE
        image = Constructors()
        for _, _, _, index, *_ in CASES:
            self.assertEqual(dispatch(image, index)[:4],
                             ['CNAIMonster', '7acf30', 'df48a4', '7ad8a0'], index)
        image.cpu.hook_add(UC_HOOK_CODE, image.dispatch, begin=0x610710, end=0x61A03C)
        for index in (8000, 8001, 8002, 8003, 8005, 8030, 8031, 8048, 8169, 8170, 8171, 8173, 8174):
            image.selected = None
            image.call(0x610710, 0, index, 0)
            self.assertEqual(image.selected[1], 0x439EA0, index)
        for index in (8172, 30423, 22205):
            image.selected = None
            image.call(0x610710, 0, index, 0)
            self.assertEqual(image.selected[1], 0x5F3E80)
        self.assertEqual([image.read(0xD61974 + n) for n in (0x168, 0x194, 0x2B4)],
                         [0x663200, 0x663410, 0x43EE00])

    def test_drop_motion(self):
        """原构造器在 +C 写入 Z 初速，随后把第二项整数装入运动体 +24。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP
        m = OriginalGameWindows()
        bomb, data, motion, table = (m.manager + i*0x1000 for i in range(4))
        m.write(bomb + 0x208, data)
        m.write(bomb + 0xC8, motion + 0x100)
        m.write(motion + 0x100, motion)
        m.write(motion, table)
        m.write(table + 12, m.stop)
        # +C 的测试替身保存原调用传入的运动轴和单精度速度。
        m.cpu.mem_write(m.stop, bytes.fromhex('8b4424048941048b442408894108c20800'))
        for speed, acceleration in [(-100, -1700), (-100, -1500)]:
            m.write(data, speed, acceleration)
            m.cpu.reg_write(UC_X86_REG_ESI, bomb)
            m.cpu.reg_write(UC_X86_REG_ECX, motion)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.emu_start(0x663572, 0x66359F, count=80)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x66359F)
            self.assertEqual(m.read(motion + 4), 2)
            self.assertEqual(struct.unpack('<f', m.cpu.mem_read(motion + 8, 4))[0], speed)
            self.assertEqual(m.read(motion + 0x24), acceleration & 0xFFFFFFFF)

    def test_drop_bomb(self):
        """运行原注销分派至粒子调用之前。替换控制席、位置和 4FA3A0，归属沿用原 +2B4。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP
        m = OriginalGameWindows()
        bomb, monster, table = m.manager, m.manager + 0x1000, m.manager + 0x2000
        m.write(bomb, table, 300, 400, 12, 1, monster)
        m.write(monster, table, 0, 0, 0, 0, 0)
        m.write(table + 0x2B4, m.read(0xD61974 + 0x2B4))
        for i, slot in enumerate((0x98, 0x9C, 0xA0, 0xCC, 0x198), 1):
            m.write(table + slot, m.stop + slot)
            m.cpu.mem_write(m.stop + slot, bytes((0x8B, 0x41, 4*i, 0xC3)))
        m.cpu.mem_write(0x4FA3A0, b'\xc3')
        created = []

        def capture(cpu, address, size, user):
            """保存调用点传入的十二项参数。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            created.append([m.read(sp + 4*i) for i in range(1, 13)])

        m.cpu.hook_add(UC_HOOK_CODE, capture, begin=0x4FA3A0, end=0x4FA3A0)
        for index, child in [(8172, 8175), (30423, 30424), (22205, None)]:
            for control in (True, False):
                created.clear()
                m.write(bomb + 0x1D8, index)
                m.cpu.mem_write(0x4A8E70, bytes((0xB0, int(control), 0xC3)))
                m.cpu.ctl_remove_cache(0x4A8E70, 0x4A8E73)
                m.write(m.stack, m.stop, bomb)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.cpu.reg_write(UC_X86_REG_ECX, bomb)
                m.cpu.emu_start(0x663200, 0x6632EC, count=300)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x6632EC)
                self.assertEqual(created, [[monster, child, 0, 300, 400, 32, 1] + [0]*5]
                                 if child and control else [])

    def test_battle(self):
        """自然思考与特定连招分开，包含机制触发和被动对象 33/15/17 往返。"""
        with tempfile.TemporaryDirectory() as folder:
            base = Path(folder)
            (base / 'cases.json').write_text(json.dumps(CASES))
            replay('--include-ignored', 'monster_action_audit', 'odesa_',
                   'mob_destination_evade', 'ai_map_evade_direction', 'monster_script_search_',
                   'monster_act_random_target', 'monster_act_targeting',
                   'monster_salvo_rocket_mark', 'monster_salvo_bunker_layers',
                   MONSTER_AUDIT=folder, UNDERFOOT_PROBES='1')
            rows = [json.loads(line) for line in (base / 'combat.jsonl').read_text().splitlines()]
            self.assertEqual([row['case'] for row in rows], CASES)
            for row in rows:
                self.assertEqual(len(row['probes']), 6, row['case'])
                self.assertTrue(row['natural']['states'] or any(p['states'] for p in row['probes']), row['case'])
                for slot in row['slots']:
                    self.assertEqual(len(slot['plays']), 2)
                    self.assertTrue(slot['body'])
            self.assertEqual(sum(len(row['slots']) for row in rows), 42)


if __name__ == '__main__':
    unittest.main()
