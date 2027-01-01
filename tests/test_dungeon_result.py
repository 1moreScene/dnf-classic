"""离屏击杀洛兰领主，验证两排翻牌、余额和 EPLP 三条正常入口。"""
from viewport import INSET, check_frame
import json
import os
import mysql_database
import subprocess
import time
import unittest
from contextlib import closing
import test_dungeon_battle as battle
import test_dungeon_session as session
import test_characters as characters
from reference_physics_exe import ROOT
from test_ui_runtime import png


class Result(unittest.TestCase):
    """从临时账号登录并通过客户端真实输入操作。"""
    base = battle.DungeonBattle
    setUp, tearDown = base.setUp, base.tearDown
    start, stop, peer, create = base.start, base.stop, base.peer, base.create

    def test_town(self):
        """付费后返回原城镇门点。"""
        self.play(2)

    def test_retry(self):
        """再次入场生成新的怪物、分数和卡牌状态。"""
        self.play(0)

    def test_select(self):
        """重新打开当前门点的地下城选择。"""
        self.play(1)

    def play(self, action):
        """创建足额金币角色；领取前后分别读取临时数据库。"""
        self.create()
        with closing(self.peer()) as p:
            p.roster()
            p.send(4, bytes(1))
            self.assertEqual(p.receive()[:2], (1, 4))
            p.read_player_sync()
        db_path = self.root / 'characters.json'
        with closing(mysql_database.Session(db_path)) as db, db:
            db.execute("UPDATE character_progress SET gold=100000")
            if action == 0:
                db.execute("INSERT INTO character_items(character_id,space,slot,item_id) "
                           "SELECT character_id,3,0,39000 FROM characters")
            if action == 2:
                db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) "
                           "SELECT character_id,0,3,27001,911,10 FROM characters")
        actions = session.gate_events() + [
            dict(type='click', control='worldmap-start'), dict(type='wait_server'),
            dict(type='tick', milliseconds=1000), dict(type='wait_server'),
            dict(type='tick', milliseconds=2400), dict(type='stream_inputs'),
            dict(type='wait_server')]
        if action == 0:
            actions.extend([dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                            dict(type='tick', milliseconds=2400)])
        path = self.root / 'events.json'
        path.write_text(json.dumps(actions), encoding='utf8')
        command = [str(characters.CLIENT), '--characters', '--account', 'test', '--server',
                   f'{self.address[0]}:{self.address[1]}', '--events', str(path), '--inspect']
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                              encoding='utf8', cwd=ROOT, env=dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD)) as client:
            try:
                self.clear(client, action, db_path)
                output, _ = client.communicate('null\n', timeout=20)
                self.assertEqual(client.returncode, 0)
                final = json.loads(output)
                self.assertEqual(final['worldmap'] is not None, action == 1)
                self.assertEqual(final['dungeon'] is not None, action == 0)
                if action == 0:
                    self.assertFalse(final['dungeon']['battle']['clear'])
                    self.assertIsNone(final['dungeon']['battle']['reward'])
                else:
                    self.assertEqual(final['flow']['page'], 'town')
            finally:
                if client.poll() is None:
                    client.kill()
                    client.wait()

    def clear(self, client, action, db_path):
        """按正式阶段点击免费第三张、黄金第二张和所选通关按钮。"""
        folder = self.root
        folder.mkdir(parents=True, exist_ok=True)

        class Cleared(Exception):
            """已经收到 35，交给结算输入。"""

        def frame(step):
            """通过标准输入与标准输出同步一个实际帧。"""
            client.stdin.write(json.dumps(step) + '\n')
            client.stdin.flush()
            line = client.stdout.readline()
            self.assertTrue(line, 'client exited')
            return json.loads(line)

        def drive(step):
            """击杀后结束共用寻路循环。"""
            result = frame(step)
            if result['battle']['reward']:
                raise Cleared()
            return result

        def gold():
            """只读角色当前实际余额。"""
            with closing(mysql_database.Session(db_path)) as db:
                return db.execute('SELECT gold FROM character_progress').fetchone()[0]

        with self.assertRaises(Cleared):
            # 五个房间的路线在第 4400 帧仍可能与领主交战。沿用组队回放的上限，
            # 只给前置战斗留出时间，仍须由真实结算通知结束，翻牌计时单独验证。
            self.base.fight(self, client, 1, pair=drive, frame_limit=7000)
        if action == 1:
            # 在评分出现前打开系统菜单，黄金牌第二列会盖住菜单的“返回城镇”。
            state = frame(dict(ms=32, click=[356, 457], screenshot=str(folder/'result-menu-open.png')))
            self.assertEqual(state['battle']['result_stage'], 'waiting')
        before = gold()
        stages = set()
        # 离屏帧可远快于频道轮询。等待 72、73 时让出 CPU，不消耗动画帧预算。
        previous = None
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            state = frame(dict(ms=160))
            b = state['battle']
            stage = b['result_stage']
            if stage in ('experience', 'deal') and b['result_ms'] == previous:
                time.sleep(.01)
            previous = b['result_ms']
            # 如果有评级经验，装扮在评级的下一项出现。避开鼠标原来悬停的频道说明。
            sample = (10600 + 1000 * bool(b['reward'] and b['reward'][1])) * 4 // 5
            if stage == 'experience' and b['result_ms'] >= sample and stage not in stages:
                frame(dict(ms=0, click=[60, 90], down=False, screenshot=str(folder/'result-experience.png')))
                stages.add(stage)
            if stage == 'deal' and b['result_ms'] >= b['chest']['start'] + 480 and stage not in stages:
                self.assertTrue(b['chest']['boss'])
                self.assertEqual(b['chest']['ready'] - b['chest']['start'],
                                 3440 + 100 * len(b['chest']['champions']))
                self.assertEqual(b['avatar_exp'], max(1, b['reward'][0] * 2 // 100) if action == 0 else 0)
                frame(dict(ms=0, screenshot=str(folder/'result-chest.png')))
                frame(dict(ms=1120, screenshot=str(folder/'result-glitter.png')))
                stages.add(stage)
            if stage == 'cards':
                frame(dict(ms=32, screenshot=str(folder/'result-cards.png')))
                break
        else:
            self.fail(b['result_stage'])
        self.assertIn('experience', stages)
        self.assertIn('deal', stages)
        if action == 1:
            # 先点重叠区，再选免费牌，避免先在菜单外点击将其收起。
            frame(dict(ms=32, click=[290, 390]))
            frame(dict(ms=32, click=[396, 150]))
        else:
            frame(dict(ms=32, click=[396, 150]))
            frame(dict(ms=32, click=[240, 390]))
        for _ in range(100):
            time.sleep(.02)
            state = frame(dict(ms=16))
            self.assertIsNotNone(state, '选牌点击穿透到系统菜单，提前离开副本')
            b = state['battle']
            if b['claimed'] and b['paid_owners'][1] == 0:
                break
        self.assertEqual(b['owners'], [255, 255, 0, 255])
        self.assertEqual(b['paid_owners'], [255, 0, 255, 255])
        self.assertGreater(b['card_cost'], 0)
        # 末次 74 已确认，前 400 毫秒完成两半翻转，500 毫秒即允许 75。
        at = b['chest']['complete']
        self.assertIsNotNone(at)
        self.assertLess(at - b['chest']['ready'], 4000)
        revealed = frame(dict(ms=at + 400 - b['result_ms'], screenshot=str(folder/'result-revealed.png')))
        self.assertEqual(revealed['battle']['result_stage'], 'revealed')
        self.assertEqual(gold(), before + b['reward'][2] + b['paid_gold'] - b['card_cost'])
        self.assertEqual(frame(dict(ms=99))['battle']['result_stage'], 'revealed')
        state = frame(dict(ms=1, screenshot=str(folder/'result-eplp.png')))
        self.assertEqual(state['battle']['result_stage'], 'finished')
        self.assertEqual(len(state['field_npcs']), 1)
        if action == 1:
            # 全屏结算结束后底栏重新接收点击，收起原来的菜单。
            frame(dict(ms=32, click=[356, 457]))
            # EC06E4 每列相隔 158。重叠点的牌面应与第一列相同，不能仍显示菜单文字。
            menu = png(folder/'result-menu-open.png')[2][390]
            cards = png(folder/'result-cards.png')[2][390]
            overlap = slice((INSET + 285) * 3, (INSET + 295) * 3)
            self.assertNotEqual(cards[overlap], menu[overlap])
            self.assertEqual(cards[overlap], cards[(INSET + 285 - 158) * 3:(INSET + 295 - 158) * 3])
        if action == 2:
            # 按当前镜头和真实角色位置点击德利拉，经过菜单、全修和确认再回城。
            _, (x, y, z), _ = state['field_npcs'][0]
            cx, cy = session.camera(state)
            x -= cx
            y += 120 - z - cy - 40
            before = gold()
            for name, point in [('menu', [x,y]), ('shop', [min(548,x)+45,min(438,y)+30]),
                                ('repair', [277,400]), ('accept', [275,402])]:
                frame(dict(ms=32, click=point))
                frame(dict(ms=32, screenshot=str(folder/f'result-{name}.png')))
            for _ in range(100):
                time.sleep(.02)
                frame(dict(ms=32))
                if gold() != before:
                    break
            frame(dict(ms=32, click=[300,154]))
            frame(dict(ms=32, screenshot=str(folder/'result-close.png')))
        target = ROOT / 'artifacts/dungeon'
        target.mkdir(parents=True, exist_ok=True)
        for path in folder.glob('result-*.png'):
            check_frame(path)
            (target / path.name).write_bytes(path.read_bytes())
        if action == 0:
            (target / 'result-avatar.png').write_bytes((folder / 'result-experience.png').read_bytes())
        if action == 1:
            (target / 'result-menu-cards.png').write_bytes((folder / 'result-cards.png').read_bytes())
        if action == 2:
            self.assertEqual(gold(), before-96)
            with closing(mysql_database.Session(db_path)) as db:
                row = db.execute('SELECT additional,durability FROM character_items WHERE space=0 AND slot=3').fetchone()
                self.assertEqual(row, (911, 35))
        frame(dict(ms=32, click=[485, 86+30*action]))
        for _ in range(160):
            time.sleep(.02)
            state = frame(dict(ms=32))
            if state is None or not state['battle']['clear']:
                return
        self.fail('EPLP did not leave cleared room')

class NativeResult(unittest.TestCase):
    """验证本地 EXE 的卡牌结束条件、EPLP 控件表和发送参数。"""

    def test_experience_fields(self):
        """执行 35 的头部读取与 AA0A50 的总数计算，外部读包、日志、贴图、计时及音效用桩。"""
        import struct
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EIP, UC_X86_REG_ESP

        m = OriginalGameWindows()
        score = m.manager + 0x2000
        m.write(0x108C6F0, m.manager)
        m.write(m.manager + 0x1904, score)
        m.write(0x107F5AC, m.manager + 0x5000)
        for addr in (0xBC8210, 0xBC82A0, m.manager + 0x5000, 0x4498C0, 0xBA9E40, 0xBA9EB0):
            m.cpu.mem_write(addr, b'\xc3')
        m.cpu.mem_write(0xBC3B90, bytes.fromhex('b8 f4010000 c3'))
        m.cpu.mem_write(0xBAC6E0, bytes.fromhex('c20400'))
        m.cpu.mem_write(0xBCBAF0, bytes.fromhex('c20c00'))

        def read(cpu, pc, size, _):
            """仅替换字节流入口，保留调用顺序与写入地址。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            n = m.read(sp + 8) if pc == 0xBC8210 else 4
            cpu.mem_write(m.read(sp + 4), bytes(body[:n]))
            del body[:n]

        for addr in (0xBC8210, 0xBC82A0):
            m.cpu.hook_add(UC_HOOK_CODE, read, begin=addr, end=addr)
        for event, potion, expected_type in [(40, 50, 1), (0, 50, 3), (40, 0, 1)]:
            m.cpu.mem_write(score, bytes(0x200))
            body = bytearray(struct.pack('<B4IB7I', 0, 1000, 10, 20, 30, int(bool(event)), event,
                                         potion, 60, 70, 80, 90, 100))
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x1000)
            m.cpu.reg_write(UC_X86_REG_EBX, 0)
            m.cpu.emu_start(0x42BC8A, 0x42BEAF, count=1000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x42BEAF)
            self.assertEqual(len(body), 0)
            self.assertEqual(m.read(score + 0x124), 980)
            self.assertEqual(struct.unpack('<8I', m.cpu.mem_read(score + 0xF8, 32)),
                             (10, 20, 90, 30, 100, event or potion, 130, 80))
            self.assertEqual(m.read(score + 0x11C), expected_type)
            self.assertEqual(m.read(score + 0x118), potion if event else 0)
            self.assertEqual(m.read(0x106A520 + 4 * 12), 188)
            self.assertEqual(m.read(0x106A520 + 4 * 13), 187)
            m.write(score + 0x16C, 500)
            m.call(0xAA0A50, score)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
            self.assertEqual(m.read(score + 0x128), 1440 + event + potion)

    def test_selection_replies(self):
        """在应答分支执行原阶段写入，替换评分窗口关闭和外部计时器。"""
        m = session.DungeonMachine()
        m.write_i(0x108c6f0, m.vector)
        m.write_i(m.vector + 0x1908, m.owner)
        m.cpu.mem_write(0xaa0f90, bytes.fromhex('c20400'))
        for start, stage, elapsed in [(0x419f8a, 2, 15200), (0x419fb4, 6, 19500)]:
            m.fixed_clock(elapsed)
            m.run(start, 0xaa74f3)
            self.assertEqual(m.read_i(m.owner + 4), stage)
            self.assertEqual(m.read_i(m.owner + 0xa8 + 4 * stage), elapsed)

    def test_tables_and_completion(self):
        """直接执行 AA3680，四张牌中只计算实际占用数，两个席位都选完两排才提前结束。"""
        import struct
        from reference_skill_exe import OriginalSkills
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EAX
        m = OriginalSkills()
        self.assertEqual(struct.unpack('<6i', m.cpu.mem_read(0xec0708, 24)), (360, 76, 360, 106, 360, 136))
        self.assertEqual(struct.unpack('<12i', m.cpu.mem_read(0xec0720, 48)), tuple(range(1, 13)))
        window = m.allocate(0x400)
        m.write_i(window + 0x19c, 4)
        m.write_i(window + 0x1a0, 2)
        for n, expected in [(1, 0), (2, 1)]:
            m.cpu.mem_write(window + 0x2b8, struct.pack('<4i', -1, 0, -1, 2))
            m.cpu.mem_write(window + 0x2f0, struct.pack('<4i', 2, -1, 0 if n == 2 else -1, -1))
            sp = 0x200e000
            m.write_i(sp, 0xaa36cf)
            m.cpu.reg_write(UC_X86_REG_ECX, window)
            m.cpu.reg_write(UC_X86_REG_ESP, sp)
            m.cpu.emu_start(0xaa3680, 0xaa36cf, count=200)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), expected)
