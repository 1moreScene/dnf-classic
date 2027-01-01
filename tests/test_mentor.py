"""Citris 60 师徒协议、原生名册读取、临时频道与实际客户端的双向回归。"""
from contextlib import closing
import os
from struct import pack, unpack_from
import time
import unittest
from unittest.mock import patch

from mysql_fixture import isolated, connect
import benchmark_mysql as benchmark
import mysql_database
import test_party
from test_characters import ROOT, wire_string as text
from test_pvp import request, until
from test_channel_mysql import guild_players
from test_chat_input import key, text as commit, balloons
from test_chatting import ENTER, lines
from test_hud_navigation import menu, click


def member(channel, level, name, intimacy=1, exp=0, required=3, blocked=False):
    """按参考服 AppendMember 编排，进度为当前亲密度内的相对值。"""
    return bytes([channel, level]) + text(name) + pack('<BBII', blocked, intimacy, exp, required)


def roster(master=None, *students):
    """没有师父也要填完整的一行，人数只统计徒弟。"""
    return b'\1' + (master or b'\xff' + bytes(15)) + bytes([len(students)]) + b''.join(students)


class NativeMentor(unittest.TestCase):
    """对固定哈希的原客户端只运行离线指令，保留读包、原版记录构造和容器插入。"""

    def test_dispatch(self):
        """区分通知和命令，验证决定、经验、疲劳三个不同字宽以及师徒聊天分支。"""
        raw = (ROOT/'raw-exe/DNF.exe').read_bytes()
        for op, target in enumerate((0x431B1C, 0x431BDA, 0x431C3D, 0x431D19, 0x431DB0, 0x431D29), 72):
            self.assertEqual(unpack_from('<I', raw, 0x38438 + 4*op)[0], target)
        for op, target in enumerate((0x41A93D, 0x41AB12, 0x41A890, 0x41A65F), 79):
            self.assertEqual(unpack_from('<I', raw, 0x1FFF0 + 4*raw[0x202B8+op-1])[0], target)
        for address, target in [(0x431BE1, 0xBC8250), (0x431C46, 0xBC8210),
                                (0x431DB7, 0xBC82A0), (0x431DC3, 0xBC8250),
                                (0x431DDC, 0xB3E570), (0x41A712, 0x573540), (0x41A827, 0x573540)]:
            op, relative = unpack_from('<Bi', raw, address-0x400000)
            self.assertEqual((op, address+5+relative), (0xe8, target))
        self.assertEqual(raw[0x6639DC:0x6639E6], bytes.fromhex('83f803 750a bb08000000'))
        self.assertEqual(unpack_from('<4I', raw, 0x668298), (0xA68109, 0xA6818A, 0xA681AC, 0xA681B0))

    def test_member_rows(self):
        """41A675 首行和后续行读取、构造与实际内存布局，执行到重设请求时钟之前。"""
        from reference_physics_exe import OriginalPhysics
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESP

        m = OriginalPhysics()
        m.write_i(0x108C6E0, m.obj)
        m.write_i(0x107F5AC, m.code+0x630)
        # 仅替代宿主线程临时区、代码页、词条、日志和地图检索。
        m.cpu.mem_write(0xB70FE0, b'\xb8'+pack('<I', m.owner_table)+b'\xc3')
        for addr in (m.code+0x630, 0xB2EB90):
            m.cpu.mem_write(addr, b'\xc3')
        m.cpu.mem_write(0x56E200, bytes.fromhex('31c0 c20400'))

        def convert(cpu, address, size, user):
            """B71190 所需的客户端代码页转换，短名保持原版的小字符串布局。"""
            src = m.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)
            name = bytes(cpu.mem_read(src, 30)).split(b'\0')[0].decode('gbk')
            cpu.mem_write(m.owner, name.encode('utf-16le') + bytes(2))
            cpu.reg_write(UC_X86_REG_EAX, m.owner)

        for addr in (0xB71070, 0xB71190):
            m.cpu.mem_write(addr, b'\xc3')
            m.cpu.hook_add(UC_HOOK_CODE, convert, begin=addr, end=addr)

        def consume(data):
            """跳过命令公共成功字节和已完成的清表，确保原读指针用完整个包。"""
            m.cpu.mem_write(m.obj+8, pack('<III', m.vector, m.vector, m.vector+11*0x154))
            m.cpu.mem_write(m.table, data[1:])
            m.write_i(0x118C750, m.table)
            m.write_i(0x118C754, len(data)-1)
            m.cpu.reg_write(UC_X86_REG_EBP, 0x200E000)
            m.cpu.reg_write(UC_X86_REG_ESP, 0x2008000)
            m.cpu.emu_start(0x41A675, 0x41A862, count=150000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x41A862)
            self.assertEqual((m.read_i(0x118C750), m.read_i(0x118C754)), (m.table+len(data)-1, 0))

        def row(index):
            """取名、等级、频道、有无屏蔽、亲密度等级和本级经验进度。"""
            at = m.vector + index*0x154
            self.assertLess(at, m.read_i(m.obj+12))
            name = bytes(m.cpu.mem_read(at+4, 2*m.read_i(at+0x14))).decode('utf-16le')
            return (name, m.read_i(at+0x1c), m.read_i(at+0x30), m.cpu.mem_read(at+0x13c, 1)[0],
                    m.read_i(at+0x144), m.read_i(at+0x148), m.read_i(at+0x14c))

        consume(roster())
        self.assertEqual(row(0), ('', 0, -1, 0, 0, 0, 0))
        consume(roster(member(10, 54, '甲', 2, 3, 3), member(255, 4, '乙', 3, 1, 5, True),
                       member(1, 23, '丙', 10, 400, 412)))
        self.assertEqual(row(0), ('甲', 54, 10, 0, 2, 3, 3))
        self.assertEqual(row(1), ('乙', 4, -1, 1, 3, 1, 5))
        self.assertEqual(row(2), ('丙', 23, 1, 0, 10, 400, 412))

    def test_chat_route(self):
        """实际执行原版频道切换和发言路由，师徒不要求公会，已输入私聊对象则仍优先私聊。"""
        from test_chat_exe import OriginalChat
        from unicorn.x86_const import UC_X86_REG_EBX, UC_X86_REG_EIP, UC_X86_REG_ESI
        m = OriginalChat()
        m.cpu.mem_write(0x4032F0, bytes.fromhex('c2 0c 00'))
        m.cpu.mem_write(0x56E200, bytes.fromhex('31 c0 c2 04 00'))
        for name in ('', '甲'):
            m.cpu.mem_write(m.base+0x1e0, name.encode('utf-16le')+bytes(2))
            m.write_i(m.base+0x1f0, len(name))
            m.write_i(m.base+0x1f4, 7)
            m.call(0xA593A0, [3], receiver=m.base)
            self.assertEqual(m.read_i(m.base+0x1d8), 3)
            m.setup_frame(0)
            m.cpu.reg_write(UC_X86_REG_ESI, m.base)
            m.cpu.emu_start(0xA6398B, 0xA63B4F, count=500)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0xA63B4F)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EBX), 1 if name else 8)


def change_level(t, cur, peer, level):
    """先回选再更新临时库，重登取得一致的会话等级。"""
    assert request(peer, 7) == b'\1\0'
    cur.execute('UPDATE characters SET level=%s WHERE name=%s', (level, peer.name))
    peer.roster()
    t.select(peer, 0)


def enter(sender, target, level):
    """核对发起人的带名回执和邀请者等级的双字节宽度。"""
    assert request(sender, 79, text(target.name)) == b'\1' + text(target.name)
    assert until(target, 0, 73) == pack('<H', level) + text(sender.name)


def speak(peer, message, *recipients):
    """类别 8 只发正文，伪造编号不影响真实发言身份及回送范围。"""
    time.sleep(.13)
    peer.send(17, pack('<BHI', 8, 65535, 0)+text(message))
    for other in recipients:
        assert until(other, 0, 65) == bytes([8, 0])+text(peer.name)+text(message)


@unittest.skipUnless(os.getenv('DNF_MYSQL_TEST') == '1', '仅使用项目临时 MySQL 测试库')
class MentorNetwork(unittest.TestCase):
    """随机端口的真实服务器。客户端独立编排字节，不调用本项目的 Rust 编码器。"""

    def test_cross_channel(self):
        """跨频道拜师、拒绝、断线、换频道、重登、解除，历史非零值不改变任一报文。"""
        from test_whisper import no_chat
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a, b, c = guild_players(t, 1, 10, 1)
            cur.execute('CREATE TABLE character_cof(character_id BIGINT PRIMARY KEY, points BIGINT NOT NULL)')
            cur.execute('INSERT INTO character_cof SELECT character_id,4294967295 FROM characters')
            cur.execute('ALTER TABLE characters ADD COLUMN cof BIGINT NOT NULL DEFAULT 999999')
            change_level(t, cur, a, 18)
            self.assertEqual(a.identity[-11:-7], bytes(4))
            self.assertEqual(request(a, 82), roster())
            speak(b, '尚无师徒')
            no_chat(b)
            no_chat(a)
            enter(a, b, 18)
            self.assertEqual(request(b, 79, text(a.name)), b'\0'+text(a.name)+bytes([41]))
            self.assertEqual(request(c, 79, text(b.name)), b'\0'+text(b.name)+bytes([41]))
            b.send(80, b'\2')
            self.assertEqual(until(a, 0, 74), bytes([2, 0, 1])+text(b.name))
            b.send(82)
            self.assertEqual(b.receive(), (1, 82, roster()))
            enter(b, a, 1)
            self.assertEqual(request(a, 80, b'\1'), bytes([1, 2, 1])+text(b.name))
            self.assertEqual(until(b, 0, 74), bytes([1, 1, 18])+text(a.name))
            self.assertEqual(until(a, 1, 82), roster(None, member(10, 1, b.name)))
            self.assertEqual(until(b, 1, 82), roster(member(1, 18, a.name)))
            self.assertEqual(request(a, 79, text(c.name)), b'\0'+text(c.name)+bytes([55]))
            self.assertEqual(request(b, 80, b'\1'), b'\0')
            cur.execute('SELECT COUNT(*) FROM character_friends')
            self.assertEqual(cur.fetchone(), (0,))
            speak(a, '远程师徒', a, b)
            speak(b, '返回师徒', b, a)
            no_chat(c)
            b.close()
            self.assertEqual(until(a, 0, 72), bytes([0, 10, 2])+text(b.name))
            self.assertEqual(request(a, 82), roster(None, member(255, 1, b.name)))
            b = benchmark.authenticate(1)
            b.name = '远行乙'
            b.roster()
            t.select(b, 0)
            self.assertEqual(until(a, 0, 72), bytes([1, 1, 2])+text(b.name))
            self.assertEqual(request(b, 82), roster(member(1, 18, a.name)))
            self.assertEqual(request(a, 82), roster(None, member(1, 1, b.name)))
            a.send(8, pack('<HB', b.actor, 3))
            details = until(a, 0, 2)
            self.assertEqual((details[0], details[-17:-13]), (3, bytes(4)))
            self.assertEqual(request(b, 7), b'\1\0')
            self.assertEqual(until(a, 0, 72), bytes([0, 1, 2])+text(b.name))
            b.change_channel(10)
            b.roster()
            t.select(b, 0)
            self.assertEqual(until(a, 0, 72), bytes([1, 10, 2])+text(b.name))
            self.assertEqual(request(a, 81, text(b.name)), b'\1'+text(b.name))
            self.assertEqual(until(b, 0, 77), text(a.name))
            for p in (a, b):
                self.assertEqual(until(p, 1, 82), roster())
            speak(a, '已经解除')
            no_chat(a)
            no_chat(b)
            self.assertEqual(request(b, 81, text(a.name)), b'\0')
            self.assertEqual(request(a, 79, text(b.name)), b'\0'+text(b.name)+bytes([55]))
            cur.execute('SELECT points,cof FROM character_cof JOIN characters USING(character_id)')
            self.assertEqual(cur.fetchall(), ((4294967295, 999999),)*3)

    def test_direct_only(self):
        """同门不互通，直接师徒不依赖好友。整服重启后保留身份、进度和正式登记时间。"""
        from test_whisper import no_chat
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a, b, c = guild_players(t, 1, 10, 1)
            change_level(t, cur, a, 30)
            enter(a, b, 30)
            self.assertEqual(request(b, 80, b'\1'), bytes([1, 1, 30])+text(a.name))
            self.assertEqual(until(a, 0, 74), bytes([1, 2, 1])+text(b.name))
            until(a, 1, 82)
            until(b, 1, 82)
            # 将首批登记日期调回前一游戏日，第二名徒弟仍从真正的邀请和应答入口加入。
            cur.execute('UPDATE mentor_activity SET registered_at=registered_at-86400')
            cur.execute('UPDATE mentor_relations SET experience=4')
            enter(c, a, 1)
            self.assertEqual(request(a, 80, b'\1'), bytes([1, 2, 1])+text(c.name))
            self.assertEqual(until(c, 0, 74), bytes([1, 1, 30])+text(a.name))
            first = member(10, 1, b.name, 2, 1, 3)
            second = member(1, 1, c.name)
            self.assertEqual(until(a, 1, 82), roster(None, first, second))
            self.assertEqual(until(c, 1, 82), roster(member(1, 30, a.name)))
            speak(b, '只给师父', b, a)
            no_chat(c)
            speak(a, '两名徒弟', a, b, c)
            cur.execute('SELECT student_id,mentor_id,experience,joined_at FROM mentor_relations ORDER BY student_id')
            saved = cur.fetchall()
            for p in (a, b, c):
                p.close()
            t.stop()
            t.start()
            master = benchmark.authenticate(0)
            master.roster()
            t.select(master, 0)
            self.assertEqual(request(master, 82), roster(None, member(255, 1, b.name, 2, 1, 3), member(255, 1, c.name)))
            cur.execute('SELECT student_id,mentor_id,experience,joined_at FROM mentor_relations ORDER BY student_id')
            self.assertEqual(cur.fetchall(), saved)

    def test_quest_history(self):
        """两名同级角色交付 101，历史最大值和在线师父都不改变任务金币、经验或发点。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            master, normal, student = guild_players(t, 1, 10, 1)
            cur.execute('CREATE TABLE character_cof(character_id BIGINT PRIMARY KEY,points BIGINT NOT NULL)')
            cur.execute('ALTER TABLE characters ADD COLUMN cof BIGINT NOT NULL DEFAULT 0')
            cur.execute('UPDATE characters SET cof=4294967295 WHERE name=%s', (student.name,))
            cur.execute('INSERT INTO character_cof SELECT character_id,cof FROM characters')
            change_level(t, cur, master, 18)
            enter(master, student, 18)
            self.assertEqual(request(student, 80, b'\1'), bytes([1, 1, 18]) + text(master.name))
            until(master, 0, 74)
            until(master, 1, 82)
            until(student, 1, 82)
            cur.execute('UPDATE mentor_relations SET experience=880')
            gains = []
            query = ('SELECT p.gold,p.experience,p.skill_points,c.level FROM character_progress p '
                     'JOIN characters c USING(character_id) WHERE c.name=%s')
            for peer in (normal, student):
                self.assertEqual(request(peer, 7), b'\1\0')
                cur.execute('INSERT INTO character_quests SELECT character_id,101,0 FROM characters WHERE name=%s',
                            (peer.name,))
                peer.roster()
                t.select(peer, 0)
                cur.execute(query, (peer.name,))
                before = cur.fetchone()
                self.assertEqual(request(peer, 36, pack('<HHH', 101, 0, 1))[:3], b'\1' + pack('<H', 101))
                cur.execute(query, (peer.name,))
                delta = tuple(a-b for a, b in zip(cur.fetchone(), before))
                self.assertGreater(delta[0], 0)
                self.assertGreater(delta[1], 0)
                gains.append(delta)
            self.assertEqual(gains[0], gains[1])
            cur.execute('SELECT cof,points FROM characters JOIN character_cof USING(character_id) '
                        'WHERE name=%s', (student.name,))
            self.assertEqual(cur.fetchone(), (4294967295, 4294967295))
            cur.execute('SELECT COUNT(*) FROM mentor_contributions')
            self.assertEqual(cur.fetchone(), (0,))

    def test_stale_invite(self):
        """邀请离线失效、老角色不能代答，新请求提交时重查等级，失败不生成名册。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a, b = guild_players(t, 1, 10)
            for name, code in ((a.name, 49), ('未上线', 49), (b.name, 44)):
                self.assertEqual(request(a, 79, text(name)), b'\0'+text(name)+bytes([code]))
            change_level(t, cur, a, 17)
            self.assertEqual(request(b, 79, text(a.name)), b'\0'+text(a.name)+bytes([46]))
            change_level(t, cur, a, 18)
            for body in (bytes(5), text('坏\0名'), text(a.name)+b'\1', pack('<I', 30)+b'x'*30):
                b.send(79, body)
            b.send(80, b'\5')
            b.send(82)
            self.assertEqual(b.receive(), (1, 82, roster()))
            enter(a, b, 18)
            self.assertEqual(request(a, 7), b'\1\0')
            a.roster()
            t.select(a, 0)
            self.assertEqual(request(b, 80, b'\1'), b'\0')
            enter(a, b, 18)
            cur.execute('UPDATE characters SET level=18 WHERE name=%s', (b.name,))
            self.assertEqual(request(b, 80, b'\1'), b'\0')
            self.assertEqual(until(a, 1, 79), b'\0'+text(b.name)+bytes([44]))
            cur.execute('UPDATE characters SET level=1 WHERE name=%s', (b.name,))
            for decision in (3, 4):
                enter(a, b, 18)
                b.send(80, bytes([decision]))
                self.assertEqual(until(a, 0, 74), bytes([decision, 0, 1])+text(b.name))
            enter(a, b, 18)
            self.assertEqual(request(b, 80, b'\0'), bytes([1, 1, 18])+text(a.name))
            self.assertEqual(until(a, 0, 74), bytes([1, 2, 1])+text(b.name))
            self.assertEqual(until(a, 1, 82), roster(None, member(10, 1, b.name)))
            self.assertEqual(until(b, 1, 82), roster(member(1, 18, a.name)))
            self.assertEqual(request(a, 7), b'\1\0')
            self.assertEqual(until(b, 0, 72), bytes([0, 1, 1])+text(a.name))
            self.assertEqual(request(b, 81, text(a.name)), b'\1'+text(a.name))
            self.assertEqual(until(b, 1, 82), roster())
            a.roster()
            t.select(a, 0)
            self.assertEqual(request(a, 82), roster())


@unittest.skipUnless(os.getenv('DNF_MYSQL_TEST') == '1', '仅使用项目临时 MySQL 测试库')
class MentorClients(unittest.TestCase):
    """两条真实 TLS 连接与两份正式离屏客户端，复用社区页、聊天栏及 854×480 检查。"""
    setUp = test_party.PartyTests.setUp
    start = test_party.PartyTests.start
    stop = test_party.PartyTests.stop
    tearDown = test_party.PartyTests.tearDown
    peer = test_party.PartyTests.peer
    player = test_party.PartyTests.player
    clients = test_party.PartyTests.clients

    def test_street_menu(self):
        """实际点击街道对象，先拒绝再接受，验证重新打开菜单时按最新名册切换增删动作。"""
        names = ['拜师甲', '授业乙']
        accounts = [self.player(name, False) for name in names]
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=18 WHERE name=?', (names[1],))

        def wait(**conditions):
            """双方以原始通知实际呈现为同步点，不改时间戳。"""
            return dict(type='wait_status', **conditions)

        def shot(name):
            """同帧保存社会菜单、弹窗与命中区。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root / f'mentor-{name}.png'))

        street = test_party.gate_events()[:-6]
        open_menu = [test_party.gate_pointer(8), dict(type='mouse', down=True), dict(type='mouse', down=False)]
        add = 'party-mentor-add'
        remove = 'party-mentor-remove'
        student = street + test_party.town.walk('Right', 970) + [wait(town_player=names[1])] + open_menu + [
            shot('street-before'), click(add), wait(chat_last='[授业乙]拒绝与您成为师徒关系'),
        ] + open_menu + [
            click(add), wait(chat_last='[授业乙]已成为您的师父'),
            menu(1), click('community:mentor'), wait(control='game-window:community:member:授业乙:gauge'), key('Escape'),
        ] + open_menu + [
            shot('street-after'), click(remove), wait(control='mentor:confirm'), click('mentor:cancel'),
        ] + open_menu + [
            click(remove), wait(control='mentor:confirm'), click('mentor:confirm'),
            wait(chat_last='已解除与[授业乙]的师徒关系'),
        ]
        master = street + [
            wait(control='mentor:no'), click('mentor:no'), wait(control='mentor:yes'), click('mentor:yes'),
            wait(chat_last='[拜师甲]已解除师徒关系'), shot('street-ended'),
        ]
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)):
            a, b = self.clients(accounts, [student, master], output='mentor')
        before = a['street-before']['control_names']
        after = a['street-after']['control_names']
        for action in ['party-friend-add', 'party-whisper', 'party-block']:
            self.assertIn(action, before)
            self.assertIn(action, after)
        self.assertIn(add, before)
        self.assertNotIn(remove, before)
        self.assertNotIn(add, after)
        self.assertIn(remove, after)
        self.assertIn('[拜师甲]已成为您的徒弟', lines(b['street-ended']))

    def test_restart_channels(self):
        """通过 79/80 建立关系，重启本次测试独占的频道，再由两个正式客户端分线重登、互发消息。"""
        from test_account import WAIT
        names = ['重逢甲', '重逢乙']
        accounts = [self.player(name, False) for name in names]
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=18 WHERE name=?', (names[0],))
        peers = []
        for account, name in zip(accounts, names):
            peer = self.peer(False)
            peer.send(0)
            login = bytes(2) + text(account) + text(test_party.characters.FIXTURE_PASSWORD)
            self.assertEqual(request(peer, 1, login)[0], 1)
            peer.roster()
            test_party.PartyTests.select(self, peer, 0)
            peer.name = name
            peers.append(peer)
        master, student = peers
        enter(student, master, 1)
        self.assertEqual(request(master, 80, b'\1'), bytes([1, 2, 1]) + text(student.name))
        for peer in peers:
            until(peer, 1, 82)
            self.assertEqual(request(peer, 7), b'\1\0')
            peer.close()
        self.stop()
        self.start()

        def show(index):
            """以异频道数字实际出现为同步点，再读取宽屏帧。"""
            row = 'game-window:community:member:' + names[1-index]
            return [menu(1), click('community:mentor'), dict(type='wait_status', control=row+':channel'),
                    dict(type='checkpoint', name='remote',
                         screenshot=str(self.root / f'mentor-remote-{index}.png')), key('Escape')]

        def chat(value):
            """只等待指定的真实收信。"""
            return dict(type='wait_status', chat_last=value)

        first, reply = '重逢乙 : 已换频道', '重逢甲 : 收到'
        teacher = ENTER + show(0) + [chat(first), key(), commit('/m 收到'), key(), chat(reply)]
        change = [WAIT, click('choose-channel'), WAIT, click('channel-slot-10'), click('channel-connect')]
        pupil = change + ENTER + show(1) + [key(), commit('/m 已换频道'), key(), chat(reply)]
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)):
            results = self.clients(accounts, [events + [dict(type='checkpoint', name='chat')]
                                              for events in (teacher, pupil)], output='mentor')
        for i, states in enumerate(results):
            remote = states['remote']
            self.assertEqual(remote['flow']['channel']['number'], (1, 10)[i])
            row = 'game-window:community:member:' + names[1-i]
            self.assertIn(row + ':channel', remote['control_names'])
            self.assertIn(row + ':link', remote['control_names'])
            self.assertEqual(lines(states['chat'])[-2:], [first, reply])
            self.assertEqual(balloons(states['chat']), [])

    def test_pair(self):
        """不预设好友。收徒后检查双向身份、师徒发言、无气泡、主动与被动解除。"""
        from test_town_presence import enter_street
        names = ['师父甲', '徒弟乙']
        accounts = [self.player(name, False) for name in names]
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=18 WHERE name=?', (names[0],))

        def shot(name, i):
            """截图随各客户端状态一同归档，禁止用旧画幅。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root / f'mentor-{name}-{i}.png'))

        def wait(control):
            """通知异步到达，以实际绘制的控件为同步点。"""
            return dict(type='wait_status', control=control)

        def line(value):
            """只在收到服务端回显并完成消息排版后继续。"""
            return dict(type='wait_status', chat_last=value)

        common = ENTER + enter_street() + [dict(type='wait_status', town_players=1)]
        page = [menu(1), click('community:mentor')]
        row = 'game-window:community:member:'
        add = 'game-window:community:action:0'
        remove = 'game-window:community:action:1'
        first = '徒弟乙 : 师父好'
        reply = '师父甲 : 一起出发'
        mentor = common + page + [
            click(add), commit(names[1]), click('mentor:accept'),
            wait(row + names[1] + ':gauge'), shot('roster', 0), key('Escape'),
            line(first), key(), click('chat:input:channel'), click('chat:input:mentor'),
            dict(type='wait_status', control='chat:input:channel', button_frame=61),
            commit('一起出发'), key(), line(reply), shot('chat', 0),
            line('[徒弟乙]已解除师徒关系'),
        ] + page + [shot('removed', 0)]
        student = common + [
            wait('mentor:yes'), shot('invitation', 1), click('mentor:yes'),
            line('[师父甲]已成为您的师父'),
        ] + page + [
            wait(row + names[0] + ':gauge'), shot('roster', 1), key('Escape'),
            key(), commit('/M 师父好'), key(), line(reply), shot('chat', 1),
        ] + page + [
            click(remove), commit(names[0]), click('mentor:accept'),
            wait('mentor:confirm'), shot('confirm', 1), click('mentor:confirm'),
            line('已解除与[师父甲]的师徒关系'), shot('removed', 1),
        ]
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)):
            both = self.clients(accounts, [mentor, student], output='mentor')
        for i, states in enumerate(both):
            before = states['roster']
            controls = dict(zip(before['control_names'], before['ui']['states']))
            member_id = row + names[1-i]
            self.assertIn(member_id + ':link', controls)
            self.assertEqual(controls[member_id + ':name']['text'], f'Lv.{[1, 18][i]}   {names[1-i]}')
            self.assertEqual(lines(states['chat'])[-2:], [first, reply])
            self.assertEqual(balloons(states['chat']), [])
            self.assertIn(add, states['removed']['control_names'])
            self.assertNotIn(member_id, states['removed']['control_names'])
            self.assertNotIn('COF', str(states).upper())
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            for table in ('mentor_relations', 'character_friends'):
                self.assertEqual(db.execute(f'SELECT COUNT(*) FROM {table}').fetchone()[0], 0)


@unittest.skipUnless(os.getenv('DNF_MYSQL_TEST') == '1' and os.getenv('DNF_MENTOR_REAL_TIME') == '1',
                     '真实等待一次共同在线周期和一次随机结算，最长约 16 分钟')
class MentorTimers(unittest.TestCase):
    """以正式时钟验证跨频道两条在线连接的实际推进，无需修改服务端计时。"""

    def test_online_period(self):
        """各自在线十分钟分别推进一点，待结算贡献只发一次并同步师父的金币与疲劳。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            master, student = guild_players(t, 1, 10)
            for peer in (master, student):
                peer.sock.settimeout(45)
            change_level(t, cur, master, 18)
            enter(student, master, 1)
            self.assertEqual(request(master, 80, b'\1'), bytes([1, 2, 1]) + text(student.name))
            until(student, 0, 74)
            until(master, 1, 82)
            until(student, 1, 82)
            cur.execute('SELECT student_id,mentor_id FROM mentor_relations')
            sid, mid = cur.fetchone()
            cur.execute('SELECT gold FROM character_progress WHERE character_id=%s', (mid,))
            before = cur.fetchone()[0]
            cur.execute('INSERT INTO mentor_contributions VALUES(%s,%s,1000,100)', (sid, mid))
            cur.execute('UPDATE characters SET used_fatigue=80 WHERE character_id=%s', (mid,))
            received = {}
            progress = 0
            start = time.monotonic()
            while time.monotonic() - start < 960:
                for peer in (master, student):
                    peer.send(82)
                    while True:
                        kind, opcode, body = peer.receive()
                        if (kind, opcode) == (1, 82):
                            break
                        if kind == 0 and opcode in (76, 14, 36):
                            self.assertIs(peer, master)
                            if opcode == 76:
                                self.assertNotIn(opcode, received)
                            received[opcode] = body
                cur.execute('SELECT experience FROM mentor_relations WHERE student_id=%s', (sid,))
                progress = cur.fetchone()[0]
                self.assertIn(progress, (0, 1, 2))
                if progress == 2 and all(code in received for code in (76, 14, 36)):
                    break
                time.sleep(10)
            self.assertEqual(progress, 2)
            self.assertEqual(received.get(76), pack('<IH', 19, 1) + text(student.name))
            self.assertEqual(unpack_from('<BHHII', received[14]), (0, 1, 0, 0, before + 19))
            self.assertEqual(unpack_from('<H', received[36])[0], 79)
            self.assertEqual(request(master, 82), roster(None, member(10, 1, student.name, 1, 2)))
            self.assertEqual(request(student, 82), roster(member(1, 18, master.name, 1, 2)))
            cur.execute('SELECT COUNT(*) FROM mentor_contributions')
            self.assertEqual(cur.fetchone(), (0,))


if __name__ == '__main__':
    unittest.main()
