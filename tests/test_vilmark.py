"""比尔马克帝国试验场原工厂、自然选招、指定动作、生成器和离屏绘制。"""
import json
import os
import posixpath
import re
from pathlib import Path
import subprocess
import tempfile
import unittest

from test_monster_slot_evidence import Archive, Constructors, dispatch, registry
from reference_ani import parse

ROOT = Path(__file__).resolve().parents[1]
CATS = [[1500, 5201, 0, 5005, 51, 0], [1500, 5204, 0, 5007, 52, 0],
        [1500, 5204, 3, 50072, 53, 0], [1500, 5205, 0, 5005, 52, 0]]


def replay(package, *args, **env):
    """仅运行指定的库测试，原目录和开发角色库不参与回放。"""
    subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', package, '--lib', '--', *args],
                   cwd=ROOT, check=True, env={**os.environ, **env})


class Vilmark(unittest.TestCase):
    """以未改动的原版派生类和实际绘制结果为两端核对。"""

    def test_attack_level(self):
        """执行 5113B0 的三条装载循环，保留原加法、空槽分支和整数读取。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_EIP
        from reference_skill_exe import OriginalSkills
        m = OriginalSkills()
        bp = 0x200e000
        for begin, end, offset in [(0x512d6b, 0x512de8, 0x2b8), (0x512ecb, 0x512ef7, 0x648),
                                   (0x513019, 0x51304b, 0x480)]:
            for level in (51, 52):
                m.reset()
                m.write_i(bp + 12, level)
                data = bp - offset
                for i, (kind, delta) in enumerate(((11, 0), (18, 0), (3, -2))):
                    m.write_i(data + 0x48 + 4*i, kind)
                    m.protect(data + 0x6c + 8*i, delta & 0xffffffff)
                m.cpu.reg_write(UC_X86_REG_EBP, bp)
                m.cpu.reg_write(UC_X86_REG_ESP, bp - 0x1000)
                m.cpu.emu_start(begin, end, count=500)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
                result = [m.call(0x402180, [], receiver=data + 0x6c + 8*i) for i in range(3)]
                self.assertEqual(result, [level, 0, level - 2])

    def test_robot_ai(self):
        """仅替换坐标查询、模式写入与后续基础思考，执行 7C9500 和 +648 的原目标选择。"""
        from reference_game_windows_exe import OriginalGameWindows
        m = OriginalGameWindows()
        robot, target, table = m.manager, m.manager + 0x4000, m.manager + 0x5000
        for obj in (robot, target):
            m.write(obj, table)
        for slot in (0x98, 0x9c, 0x618):
            m.write(table + slot, m.stop + slot)
        m.cpu.mem_write(m.stop + 0x98, bytes.fromhex('8b4104c3'))
        m.cpu.mem_write(m.stop + 0x9c, bytes.fromhex('8b4108c3'))
        m.cpu.mem_write(m.stop + 0x618, bytes.fromhex('8b4424048981dc220000c20400'))
        m.cpu.mem_write(0x50b180, b'\xc3')
        m.write(table + 0x648, m.read(0xe2e53c + 0x648))
        m.write(robot + 4, 700, 235)
        m.write(robot + 0x2430, target)
        for x, y, mode, expected in [(710, 250, 13, (380, 299)), (680, 230, 25, (380, 299)),
                                     (680, 230, 13, (1020, 171)), (700, 235, 13, (1020, 171))]:
            m.write(target + 4, x, y)
            m.write(robot + 0x22dc, mode)
            m.call(0x7c9500, robot)
            self.assertEqual(m.read(robot + 0x22dc), 25)
            self.assertEqual((m.read(robot + 0x265c), m.read(robot + 0x2658)), expected)

    def test_classes(self):
        """从原 7C22C0 读取各模板最终的构造类和更新入口。"""
        image = Constructors()
        for index, name, update in [
            (5005, 'CNBloodLugaru', '855680'), (5007, 'CNCiel', '857a30'),
            (50072, 'CNHeart', '859710'), (11, 'CNTauArmy', '83d650'),
            (5006, 'CNGoblinKrazyIvan', '848af0'), (50070, 'CNGoblinKrazyIvan', '848af0'),
            (50071, 'CNTauCaptain', '8403c0'), (60011, 'CNAlarmRobot', '7c9820'),
            (16, 'CNTauArmy', '83d650'), (17, 'CNTauMetaCow', '844150'),
        ]:
            actual = dispatch(image, index)
            self.assertEqual((actual[0], actual[3]), (name, update), index)

    def test_ivan_armor(self):
        """同一张虚表按上校标志分流。核对防御响应、活体受击动作及抓取资格。"""
        from reference_ivan_exe import IvanDefense
        image, ivan = Constructors(), IvanDefense()
        for index, captain in ((5006, 0), (50070, 1), (60101, 0)):
            with self.subTest(index=index):
                table = int(dispatch(image, index)[2], 16)
                self.assertEqual((table, image.read(table + 0x32c)), (0xdfe364, 0x848850))
                self.assertEqual(ivan.select(index, table), captain)
                self.assertEqual(ivan.response(100), (captain, 100))
                self.assertEqual(ivan.response(77), (1, 77) if captain else (0, 100))
                for kind, state in ((1, 3), (2, 4)):
                    self.assertEqual(ivan.reaction(kind, 0), -1 if captain else state)
                    self.assertEqual(ivan.reaction(kind, 1), state)
                self.assertEqual(ivan.can_grab(), 1)
                # 人工开启 4BCF50 的类型 3 分支，区分 848850 直接返回与委托 5067A0。
                ivan.protect(ivan.actor + 0x211c, 1)
                self.assertEqual(ivan.response(77), (1, 77) if captain else (3, 0))
                self.assertEqual(ivan.can_grab(), captain)

    def test_ivan_speed(self):
        """实读三份 MOB，检查基类速度表、派生覆盖及预警、重复追击、退出时的速度和攻击槽。"""
        from reference_ivan_exe import IvanSpeed
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        image, mobs = Constructors(), registry(archive, 'monster')
        for index in (50070, 5006, 60101):
            with self.subTest(index=index):
                raw = archive.read(mobs[index])
                params = list(map(int, raw.split(b'[int data]')[1].split(b'[/int data]')[0].split()))
                move = int(raw.split(b'[move speed]')[1].split()[0])
                attack = int(raw.split(b'[attack speed]')[1].split()[0])
                captain = index == 50070
                self.assertEqual((move, attack, params[2 if captain else 6]),
                                 (800, 600, 1800) if captain else (600, 500, 1500))
                ivan = IvanSpeed(int(dispatch(image, index)[2], 16), index, params, move, attack)
                self.assertEqual([ivan.initial[k] for k in (4, 5, 6, 7, 13)], [100, 350, 500, 500, -30])
                self.assertEqual(ivan.read(ivan.obj + 0x247c), params[2 if captain else 6])
                chase = (1800, 2.8000001907348633, 2240) if captain else (1500, 2.5, 1500)
                expected = {
                    13: (-30, 0.9700000286102295, 776 if captain else 582),
                    4: (100, 1.100000023841858, 880 if captain else 660),
                    5: (350, 1.350000023841858, 1080 if captain else 810),
                    6: (500, 1.5, 1200 if captain else 900),
                    20: (0, 1.0, move),
                    7: chase,
                }
                for mode in (13, 4, 5, 6, 20, 7, 7, 20, 7, 4):
                    slots = (0, 1) if mode == 7 else (1, 0)
                    self.assertEqual(ivan.change_mode(mode), (*expected[mode], attack, slots), mode)
                # 已有倍率与模式增量相加，退出只移除本次增量。
                self.assertEqual(ivan.change_mode(7, 1.25)[2], 2440 if captain else 1650)
                self.assertEqual(ivan.change_mode(20, 1.25)[2], 1000 if captain else 750)

    def test_ivan(self):
        """原构造写入概率，再跑自动判定、受击来源和两批外观的独立边界。"""
        from reference_ivan_exe import Ivan
        from unicorn import UC_HOOK_CODE
        image = Constructors()
        image.cpu.hook_add(UC_HOOK_CODE, image.dispatch, begin=0x610710, end=0x61a03c)
        image.call(0x610710, 0, 21002, 0)
        self.assertEqual(image.selected, (0x613646, 0x5f27e0))
        i = Ivan()
        self.assertEqual(i.m.read(i.obj + 0x3060), 100)
        self.assertEqual(i.m.read(i.obj + 0x3058), 40008)
        auto = [('mode', 20), ('notify', 15, 0, 0, 500)]
        hit = [('mode', 20), ('notify', 15, 0, 0, 1000)]

        def outfit(a, x=100, y=200):
            """AD8760 重画服装时同时提交单色值与透明度。"""
            return ('outfit', x, y, 0, 2, 1, 0xff0000ff, a << 24 | 0xffffff, 0, 0)

        for captain in (False, True):
            self.assertEqual(i.run(captain, hp=50, initialized=False), [])
            for hp, nearby, members, row in [(100, 0, 1, (2, 0)), (51, 0, 1, (2, 0)),
                                              (50, 1, 1, (0, 1)), (50, 2, 1, (0, 2)),
                                              (50, 1, 2, (0, 0)), (50, 0, 1, (0, 0))]:
                events = i.run(captain, hp=hp, nearby=nearby, members=members)
                self.assertEqual(tuple(i.m.read(i.obj + n) for n in (0x261c, 0x2620)), row)
                self.assertEqual(events, auto if row == (0, 0) else [])
            self.assertNotIn(auto[-1], i.run(captain, hp=50, target=False))
            self.assertEqual(i.run(captain, hit=True, hp=50, distance=220, projectile=True,
                                   protected=True), [])
            self.assertEqual(i.run(captain, hp=50, mode=7), [])
            self.assertEqual(i.run(captain, hit=True, hp=51, distance=220, projectile=True), [])
            self.assertEqual(i.run(captain, hit=True, hp=50, distance=220, projectile=True), hit)
            for distance, projectile, fighter in [(0, False, False), (220, False, False),
                                                   (219, True, False), (220, True, True)]:
                self.assertEqual(i.run(captain, hit=True, hp=50, distance=distance,
                                       projectile=projectile, fighter=fighter), hit if captain else [])
            self.assertEqual(i.run(captain, hit=True, hp=50, distance=220, projectile=True,
                                   fighter=True, ball=True), hit)
            jitter = [outfit(200, 103, 196)] if captain else []
            self.assertEqual(i.run(captain, layer=0), jitter)
            self.assertEqual(i.run(captain, mode=20, layer=0), jitter)
            for mode in (20, 7):
                self.assertEqual(i.run(captain, mode=mode, layer=1), [outfit(150)])
            for age, alpha in [(0, 60), (125, 84), (375, 35)]:
                self.assertEqual(i.run(captain, age=age, layer=1), [] if captain else [outfit(alpha)])
            for age, alpha in [(0, 100), (350, 160), (700, 220), (701, 220)]:
                body = ('body', 1, 2, 1, 0xff0000ff, alpha << 24 | 0xffffff, 1, 0)
                self.assertEqual(i.run(captain, mode=7, age=age, layer=0), [body] + jitter)

        self.assertEqual(i.attack_slot(0), [])
        self.assertEqual(i.attack_slot(1), [('notify', 14, 0, 0, 400), ('immediate', 14)])
        for kind in range(9):
            reset = kind in (0, 4, 5)
            self.assertEqual(i.notify(15, 30, kind=kind), [('mode', 7)] * (2 if reset else 1))
            self.assertEqual(i.m.read(i.obj + 0x301c), 1000 if reset else 0)
        for level in (30, 99):
            self.assertEqual(i.notify(14, level),
                             [('create', 40008, level, 50), ('retire',), ('shake', 8, 500), ('retire',)])
            self.assertEqual(i.notify(14, level, local=False), [('shake', 8, 500), ('retire',)])

    def test_consumers(self):
        """锁定原出血查询、台词、换装、附层、延时与被动对象调用，防止只验证类名。"""
        image = Constructors()
        for address, op, operand in (
            (0x85595B, 'push', '0xb'), (0x85595F, 'call', 'dword ptr [edx + 0x430]'),
            (0x855979, 'call', 'dword ptr [edi + 0x568]'), (0x85650B, 'push', '0xe7c10c'),
            (0x85AA10, 'push', '0xe7c2b4'), (0x85AC57, 'push', '0xe7c358'),
            (0x85834B, 'call', 'dword ptr [edi + 0x104]'),
            (0x849B55, 'push', '0x1f4'), (0x849E90, 'call', '0xb48bc0'),
            (0x848E21, 'call', 'dword ptr [edx + 0x2cc]'),
            (0x844668, 'cmp', 'dword ptr [ecx + 0xf8], ebx'),
            (0x7C98C6, 'cmp', 'ecx, 0x258'), (0x7C9771, 'push', '0x9c42'),
        ):
            self.assertEqual(image.code(address)[0], (address, op, operand))

    def test_resources(self):
        """从原 MOB 逐项解析额外动作，检查进图时已挂载的 IMG 和原音效。"""
        root = ROOT / 'dnf-client'
        archive = Archive.open(root / 'Script.pvf')
        mobs = registry(archive, 'monster')
        mounted = set()
        for group in ('monsters', 'monster-equipment', 'monster-objects', 'monster-attacks',
                      'monster-actions', 'monster-height', 'summons', 'special-rooms'):
            manifest = json.loads((root / f'dungeon-{group}-resources.json').read_bytes())
            mounted.update(entry['path'].lower() for pack in manifest['packages']
                           for entry in pack['entries'])
        for index in (5005, 5007, 50072, 50071, 60011, 17):
            owner = mobs[index]
            block = archive.read(owner).split(b'[etc motion]')[1].split(b'[/etc motion]')[0]
            for name in re.findall(rb'`([^`]+[.]ani)`', block, re.I):
                path = posixpath.join(posixpath.dirname(owner), name.decode().lower())
                for ref in parse(archive.read(path))['image_paths']:
                    if ref['text']:
                        self.assertTrue('sprite/' + ref['text'].lower() in mounted, (path, ref['text']))
        sounds = json.loads((root / 'vilmark-audio.json').read_bytes())
        self.assertFalse(sounds.get('missing_roots'))
        self.assertFalse(sounds.get('missing_children'))
        self.assertTrue({'TAU_RUSH_LOOP', 'ROBOT_ALERT_LOOP', 'ROBOT_CLICK_LOOP', 'ROBOT_EX_02', 'BLOODGARU_SLAYER'} <= set(sounds['tags']))

    def test_actions(self):
        """每种猫妖在原房间自行发动飞扑，并逐槽检查双向命中框、位移和结束状态。"""
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            (path / 'cases.json').write_text(json.dumps(CATS))
            replay('dnf-game', 'monster_action_audit', '--ignored', MONSTER_AUDIT=temp)
            rows = [json.loads(line) for line in (path / 'combat.jsonl').read_text().splitlines()]
        self.assertEqual([row['case'] for row in rows], CATS)
        for row in rows:
            self.assertNotIn('error', row)
            self.assertGreater(row['natural']['delta'][2], 0, row['case'])
            self.assertEqual([s['slot'] for s in row['slots']], list(range(5)))
            for slot in row['slots']:
                self.assertEqual(len(slot['plays']), 2)
                for play in slot['plays']:
                    self.assertTrue(play['exited'] and play['attack_boxes'])
                    self.assertGreater(play['delta'][0], 0)
                    self.assertEqual(play['delta'][2] > 0, slot['slot'] != 0)

    def test_cow_choice(self):
        """5206 的 17 取副本基准等级 52 加摆放行的 3。额外距离回放不强制招式。"""
        case = [1500, 5206, 0, 17, 55, 3]
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            (path / 'cases.json').write_text(json.dumps([case]))
            replay('dnf-game', 'monster_action_audit', '--ignored', MONSTER_AUDIT=temp,
                   UNDERFOOT_PROBES='1')
            row = json.loads((path / 'combat.jsonl').read_text())
        self.assertEqual(row['case'], case)
        self.assertTrue(any(4 in probe['states'] for probe in row['probes']))
        grab = next(slot for slot in row['slots'] if slot['slot'] == 4)
        self.assertEqual([play['attack_boxes'] for play in grab['plays']], [True, True])

    def test_rooms(self):
        """运行两席生成器、跨帧交付与真实房间像素、比例检查。"""
        replay('dnf-game', 'vilmark', 'monster_salvo_throw')
        replay('dnf-client', 'vilmark')
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-server',
                        '--bin', 'dnf-server', '--', 'vilmark'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
