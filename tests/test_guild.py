"""公会成员关系、聊天隔离、账号黑名单与原始客户端分发表。"""
import os
from struct import pack, unpack_from
import time
import unittest

from mysql_fixture import isolated, connect
from test_channel_mysql import blocked, text, guild_players, player
from test_pvp import request, until
from test_characters import ROOT


def chat(peer, message, channel=6):
    """发言人编号故意与会话不符，服务器必须使用持有租约的角色名。"""
    peer.send(17, pack('<BHI', channel, 65535, 0) + text(message))


def create(cur, peer):
    """只提供起始金币，名称查重、建会和扣费均通过正式会话。"""
    cur.execute('UPDATE character_progress SET gold=700000')
    peer.send(168)
    for op, body in [(166, text('同盟')), (71, b'')]:
        assert request(peer, op, body) == b'\1'
    assert until(peer, 0, 71)[4:] == text('同盟')
    identity = until(peer, 0, 2)
    assert text('同盟') in identity
    assert until(peer, 0, 139) == b'\1'
    assert until(peer, 0, 70).startswith(text('同盟') + b'\1')
    return identity


def join(master, other):
    """两条连接的邀请、应答和成员身份，使用真实频道协议。"""
    assert request(master, 161, text(other.name)) == b'\1'
    assert until(other, 0, 159) == text('同盟') + text(master.name)
    assert request(other, 162, b'\1') == b'\1'
    assert until(master, 0, 160) == b'\1' + text(other.name)
    assert until(other, 0, 139) == b'\0'
    assert until(other, 0, 70).startswith(text('同盟') + b'\0')


def barrier(peer):
    """查询本人黑名单作为同一连接的命令边界，期间不得收到其他公会的消息或公告。"""
    peer.send(130)
    for _ in range(256):
        kind, op, body = peer.receive()
        if (kind, op) == (1, 130):
            return body
        if kind == 0 and op in (59, 61, 64, 65, 153, 161, 162):
            raise AssertionError((kind, op, body))
    raise AssertionError('missing blacklist response')


class NativeGuild(unittest.TestCase):
    """锁定同版通知入口，防止把同号命令和通知混用。"""

    def test_notifications(self):
        """本版 PE 的 .text 段原始偏移与 RVA 相同。"""
        raw = (ROOT / 'raw-exe/DNF.exe').read_bytes()
        self.assertEqual(raw[0x2368A:0x23691], bytes.fromhex('ff24bd38844300'))
        cases = {59: 0x430E75, 61: 0x431058, 64: 0x430D71, 65: 0x427594,
                 70: 0x431499, 71: 0x43184F, 139: 0x431172, 152: 0x431217,
                 153: 0x43133C, 159: 0x431914, 160: 0x4319B2,
                 161: 0x431AB2, 162: 0x431B11, 205: 0x437A4B, 211: 0x43790D}
        for op, va in cases.items():
            self.assertEqual(unpack_from('<I', raw, 0x38438 + 4*op)[0], va, op)
        for at, op in [(0x572BC7, 128), (0x572C2B, 129), (0x57227F, 130), (0xB20958, 130), (0x9E5993, 238)]:
            self.assertEqual(raw[at-0x400000:at-0x400000+5], b'\x68' + pack('<I', op))
        self.assertEqual(unpack_from('<I', raw, 0x1FFF0 + 4*raw[0x202B8 + 237])[0], 0x41EB22)

    def test_public_guild_fields(self):
        """直接核对 USERINFO 0 字段读取调用。保留本版点数前五字节，防止误并其他版本钻石位。"""
        raw = (ROOT / 'raw-exe/DNF.exe').read_bytes()
        for va, target in [
            (0x424A93, 0xBC8210), (0x424ACE, 0xBC82A0), (0x424AF7, 0xBC8210),
            (0x424B24, 0xBC82A0), (0x424B4F, 0xB3E570), (0x424B5D, 0xBC8210),
            (0x424B9B, 0xBC8210), (0x424BC9, 0xBC82A0), (0x424BF5, 0xBC82A0),
            (0x424C30, 0xBC8210), (0x424C49, 0xB3E570), (0x424C71, 0x576FD0),
        ]:
            opcode, displacement = unpack_from('<Bi', raw, va - 0x400000)
            self.assertEqual((opcode, va + 5 + displacement), (0xE8, target), hex(va))


    def test_blacklist_query_clock(self):
        """运行 572230 的两个计时分支，替换时钟、封包和发送边界。"""
        from reference_skill_exe import OriginalSkills
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP

        m = OriginalSkills()
        obj = m.allocate(0x90)
        sent = []

        def send(cpu, address, size, user):
            """记录原函数传给写包入口的命令号。"""
            sent.append(m.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4))

        for addr, pop in [(0xB3CA20, 4), (0xB3DB10, 0), (0xBC3C70, 0), (0xBC3BF0, 8)]:
            m.cpu.mem_write(addr, bytes([0xC2, pop, 0]))
        m.cpu.hook_add(UC_HOOK_CODE, send, begin=0xB3CA20, end=0xB3CA20)
        for offset, elapsed, force, expected in [(0x14, 2999, 0, []), (0x14, 3000, 0, [130]),
                                                  (0x18, 9999, 0, []), (0x18, 10000, 0, [130]),
                                                  (0x18, 0, 1, [130])]:
            sent.clear()
            m.cpu.mem_write(obj, bytes(0x90))
            m.write_i(obj + offset, 1)
            m.write_i(0x20C7020, elapsed)
            m.call(0x572230, [force], obj)
            self.assertEqual(sent, expected)
            if sent:
                self.assertEqual(m.read_i(obj + 0x14), 1)


@unittest.skipUnless(os.getenv('DNF_MYSQL_TEST') == '1', '需显式选择专用 MySQL 测试')
class GuildNetwork(unittest.TestCase):
    """每例独占随机库，消息由 1、10 两个频道的 TLS 连接收取。"""

    def test_member_clock(self):
        """实际进入街道和退回选角各登记一次。名册末尾校验在线、离线、旧数据和时钟回拨。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            master, member = guild_players(t, 1, 10)
            create(cur, master)
            join(master, member)
            select = ('SELECT p.character_id,login_at,logout_at FROM character_presence p '
                      'JOIN characters USING(character_id) WHERE name=%s')
            cur.execute(select, (member.name,))
            cid, login, logout = cur.fetchone()
            self.assertGreater(login, 0)
            self.assertEqual(logout, 0)
            def status(page):
                """用角色名定位记录。新成员品级 0 会排在会长之前，不能读取页尾。"""
                key = text(member.name) + text('')
                start = page.index(key) + len(key)
                return unpack_from('<4xB3xI', page, start)

            self.assertEqual(status(request(master, 150)), (10, 0))
            self.assertEqual(request(member, 7), b'\1\0')
            self.assertEqual(until(master, 0, 64), bytes([0, 10]) + text(member.name))
            self.assertEqual(status(until(master, 1, 150))[0], 255)
            cur.execute(select, (member.name,))
            self.assertGreaterEqual(cur.fetchone()[2], login)
            cur.execute('UPDATE character_presence SET login_at=UNIX_TIMESTAMP()-90000,'
                        'logout_at=UNIX_TIMESTAMP()-86401 WHERE character_id=%s', (cid,))
            page = request(master, 150)
            self.assertIn(text(member.name), page)
            self.assertIn(status(page)[1], range(86401, 86411))
            cur.execute('UPDATE character_presence SET logout_at=UNIX_TIMESTAMP()+90000 WHERE character_id=%s',
                        (cid,))
            self.assertEqual(status(request(master, 150)), (255, 0))
            cur.execute('DELETE FROM character_presence WHERE character_id=%s', (cid,))
            self.assertEqual(status(request(master, 150)), (255, 0))

    def test_account_capacity(self):
        """登记对象可以离线。换角色重登同一账号后保留名单，解除一个名额才允许添加。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            first = t.peer()
            first.roster()
            for name in ('角色甲', '角色乙'):
                self.assertEqual(first.create(name)[0], b'\1')
            t.select(first, 0)
            names = ['离线' + s for s in '甲乙丙丁戊己庚辛壬癸子']
            other = player(t, 1)
            cur.execute('SELECT account_id FROM characters WHERE name=%s', (other.name,))
            account, = cur.fetchone()
            cur.executemany('INSERT INTO characters(account_id,slot_index,name,job) VALUES(%s,%s,%s,0)',
                            [(account, i, name) for i, name in enumerate(names, 1)])
            for name in names[:10]:
                self.assertEqual(request(first, 128, text(name)), b'\1' + text(name))
            full = request(first, 130)
            self.assertEqual(full[:2], bytes([1, 10]))
            self.assertTrue(all(text(name) in full for name in names[:10]))
            self.assertEqual(request(first, 128, text(names[0])), bytes([0, 74]))
            self.assertEqual(request(first, 128, text(names[10])), bytes([0, 78]))
            self.assertEqual(request(first, 7), b'\1\0')
            second = t.peer()
            second.change_channel(10)
            second.roster()
            t.select(second, 1)
            self.assertEqual(request(second, 130), full)
            self.assertEqual(request(second, 129, text(names[0])), b'\1' + text(names[0]))
            self.assertEqual(request(second, 128, text(names[10])), b'\1' + text(names[10]))
            final = request(second, 130)
            self.assertEqual(final[:2], bytes([1, 10]))
            self.assertNotIn(text(names[0]), final)
            self.assertIn(text(names[10]), final)

    def test_membership_session(self):
        """账号锁、双向黑名单、邀请中拉黑、重新入会、发言、公告与解散共用三条长连接。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            master, member, gm = guild_players(t, 1, 10, 1)
            # 同频道一条连接阻塞在账号行上，另一条仍可查询。
            with connect(database=t.database, autocommit=False) as lock, lock.cursor() as cursor:
                cursor.execute("SELECT account_id FROM characters WHERE name=%s", (master.name,))
                account, = cursor.fetchone()
                with blocked(lock, cursor, 'SELECT account_id FROM accounts WHERE account_id=%s', account,
                             lambda: master.send(128, text(gm.name))):
                    self.assertEqual(request(gm, 130), b'\1\0')
                self.assertEqual(until(master, 1, 128), b'\1' + text(gm.name))
                self.assertEqual(request(master, 129, text(gm.name)), b'\1' + text(gm.name))
            create(cur, master)
            cur.execute('UPDATE accounts SET gm_enabled=1 WHERE account_id=(SELECT account_id FROM characters WHERE name=%s)', (gm.name,))
            self.assertEqual(request(master, 128, text(gm.name)), bytes([0, 90]))
            self.assertEqual(request(master, 128, text(master.name)), bytes([0, 76]))
            self.assertEqual(request(master, 128, text('不存在')), bytes([0, 76]))
            self.assertEqual(request(master, 130), b'\1\0')
            for a, b in [(master, member), (member, master)]:
                name = text(b.name)
                a.send(128, name)
                self.assertEqual(until(a, 1, 64), b'\1' + name)
                self.assertEqual(until(a, 1, 128), b'\1' + name)
                self.assertEqual(request(a, 128, name), bytes([0, 74]))
                raw = request(a, 130)
                self.assertEqual(raw[:-3], b'\1\1' + name)
                # 按参考服 LocalDateTime 独立转换，覆盖 UTC 与本地日期分属两日的时刻。
                cur.execute('SELECT created_at FROM account_blacklist')
                created, = cur.fetchone()
                for stamp in [created, 978307200 - 1, 978307200]:
                    if stamp != created:
                        cur.execute('UPDATE account_blacklist SET created_at=%s', (stamp,))
                    date = time.localtime(stamp)
                    self.assertEqual(request(a, 130), b'\1\1' + name + bytes(
                        [date.tm_year - 1900, date.tm_mon - 1, date.tm_mday]))
                self.assertEqual(request(master, 161, text(member.name)), bytes([0, 77]))
                self.assertEqual(request(a, 129, name), b'\1' + name)
                self.assertEqual(request(a, 129, name), bytes([0, 75]))
                self.assertEqual(request(a, 130), b'\1\0')
            self.assertEqual(request(master, 161, text(member.name)), b'\1')
            until(member, 0, 159)
            self.assertEqual(request(member, 128, text(master.name)), b'\1' + text(master.name))
            self.assertEqual(request(member, 162, b'\1'), bytes([0, 77]))
            self.assertEqual(until(master, 0, 160), bytes([77]))
            cur.execute('SELECT SUM(black_point-offset_point) FROM character_blacklist_reputation')
            self.assertEqual(cur.fetchone(), (1,))
            self.assertEqual(request(member, 129, text(master.name)), b'\1' + text(master.name))
            join(master, member)
            chat(member, '跨频道')
            for peer in (master, member):
                self.assertEqual(until(peer, 0, 65), b'\6\0' + text(member.name) + text('跨频道'))
            self.assertEqual(request(master, 164, text('集合')), b'\1')
            for peer in (master, member):
                self.assertEqual(until(peer, 0, 153), text('集合'))
            self.assertEqual(barrier(gm), b'\1\0')
            time.sleep(.13)
            chat(member, '/guilddisband')
            self.assertEqual(until(member, 0, 12), bytes(3) + text('只有公会会长才能解散公会。'))
            chat(master, '/解散公会', 3)
            for peer in (master, member):
                self.assertEqual(until(peer, 0, 61), b'')
                self.assertEqual(until(peer, 0, 139), b'\5')
            self.assertEqual(barrier(gm), b'\1\0')
            cur.execute('SELECT COUNT(*) FROM guild_members')
            self.assertEqual(cur.fetchone(), (0,))
            time.sleep(.13)
            chat(member, '离会后')
            for peer in (member, master):
                self.assertEqual(barrier(peer), b'\1\0')


@unittest.skipUnless(os.getenv('DNF_MYSQL_TEST') == '1', '需显式选择专用 MySQL 测试')
class GuildDesktop(unittest.TestCase):
    """使用真实客户端进城、点击博肯和社区窗口，数据库只预置到达条件及费用。"""

    from test_npc import NpcSession as _base
    setUp, tearDown = _base.setUp, _base.tearDown
    start, stop, peer, seed, ui = _base.start, _base.stop, _base.peer, _base.seed, _base.ui

    def test_rank_medal(self):
        """首级公会在所属阵营第 6 名，实际进城、换区与等级切换均由正式角色流程触发。"""
        from contextlib import closing
        import mysql_database
        import test_npc
        from test_power import GuildServices
        from test_town_presence import enter_street

        GuildServices.setup_master(self)
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE guild_state SET level=0 WHERE guild_id=1")
            db.execute("UPDATE guild_power SET power=2 WHERE guild_id=1")
            db.execute("INSERT INTO power_war_ranking VALUES(1,1,0,0,0,X'00')")
            db.execute("INSERT INTO power_war_guild_ranks(channel,guild_id,place) VALUES(1,1,6)")

        def snap(name):
            """保留姓名、文字与勋章的同帧坐标。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root / (name + '.png')))

        tick = dict(type='tick', milliseconds=6000)
        events = test_npc.ENTER + [snap('room'), tick, snap('room-next')]
        # 过街插图结束当帧只重建街景，下一轮 update 才运行 sync_options 追上连续的会话时钟。
        events += enter_street() + [dict(type='tick', milliseconds=0), snap('street'), tick, snap('street-next')]
        shots = self.ui(events, 'rank-medal')[0]['checkpoints']
        self.assertNotEqual(shots['room']['town']['map_path'], shots['street']['town']['map_path'])
        for area in ('room', 'street'):
            visible = []
            for key in (area, area + '-next'):
                scene = shots[key]
                controls = dict(zip(scene['control_names'], scene['ui']['states']))
                show = 'town-player-rank' in controls
                visible.append(show)
                self.assertEqual('town-player-guild' in controls, show)
                self.assertEqual('town-player-guild-rank' in controls, show)
                if show:
                    left, top = controls['town-player-guild-rank']['position']
                    label = controls['town-player-guild']
                    self.assertEqual(label['text'], '[Citris]')
                    # 6..10 对应裁切宽度 8 的图 2，官方字号之前空 3 像素。
                    self.assertEqual(label['position'], [left + 11, top + 1])
            self.assertEqual(sorted(visible), [False, True])

    def test_blacklist_window(self):
        """社区名单真实增删。解除前核对选中的名字，并确认取消不会误删。"""
        from contextlib import closing
        import mysql_database
        import test_npc

        self.seed([]).close()
        config = self.root / 'characters.json'
        with closing(mysql_database.Session(config)) as db, db:
            db.execute("INSERT INTO characters(account_id,slot_index,name,job) "
                       "SELECT account_id,1,'离线乙',0 FROM characters WHERE character_id=1")

        def hit(name):
            """通过社区按钮和模态框的实际命中区域提交操作。"""
            return dict(type='click', control=name)

        page = 'game-window:community:'
        wait = dict(type='wait_server')
        accept = hit('blacklist:accept')
        events = test_npc.ENTER + [wait, hit('hud:navigation:1'), hit('community:block'), wait,
                                   hit(page + 'action:0'), hit('blacklist:name'),
                                   dict(type='text', text='离线乙'), accept, wait,
                                   dict(type='checkpoint', name='added'), hit(page+'row:0')]
        events += [dict(type='checkpoint', name='row-menu'), hit('friends:party-unblock'),
                   hit('blacklist:cancel'), dict(type='checkpoint', name='cancelled'),
                   hit(page+'action:1'), accept, accept, wait]
        report, _ = self.ui(events, 'blacklist')
        menu = report['checkpoints']['row-menu']['control_names']
        self.assertIn('friends:party-unblock', menu)
        self.assertNotIn('friends:party-whisper', menu)
        self.assertIn(page+'row:0:date', report['checkpoints']['added']['control_names'])
        for step in ['added', 'cancelled']:
            shot = report['checkpoints'][step]
            self.assertIn(page+'row:0', shot['control_names'])
            self.assertIn('离线乙', [r.get('text') for r in shot['ui']['states']])
        self.assertNotIn(page+'row:0', report['control_names'])
        with closing(mysql_database.Session(config)) as db:
            self.assertEqual(db.execute("SELECT COUNT(*) FROM account_blacklist").fetchone(), (0,))
            self.assertEqual(db.execute("SELECT black_point FROM character_blacklist_reputation "
                                        "JOIN characters USING(character_id) WHERE name='离线乙'").fetchone(), (0,))

    def test_registration_window(self):
        """通过原有的社区、登记输入和频道应答形成会长身份，核实名册和金币落库。"""
        from contextlib import closing
        import mysql_database
        import test_npc
        from test_town_presence import enter_street, walk

        self.seed([]).close()
        config = self.root / 'characters.json'
        with closing(mysql_database.Session(config)) as db, db:
            db.execute("INSERT IGNORE INTO character_completed_quests(character_id,quest_id) VALUES(1,101)")
            db.execute("INSERT INTO character_area SELECT character_id,2,0,474,234,5 FROM characters")
            db.execute("INSERT INTO dungeon_permissions SELECT character_id,2,1 FROM characters")
            db.execute("UPDATE characters SET level=20")
            db.execute("UPDATE character_progress SET gold=700000")

        def hit(name):
            """通过控件命中走完整的窗口事件队列。"""
            return dict(type='click', control=name)

        tick, wait = dict(type='tick', milliseconds=6000), dict(type='wait_server')
        events = test_npc.ENTER + enter_street() + walk('Down', 550) + walk('Left', 1300) + walk('Down', 640)
        events += [tick] + walk('Down', 650) + walk('Right', 3100) + walk('Down', 1400)
        events += [tick] + walk('Down', 600) + walk('Right', 5200) + test_npc.click(404, 217)
        events += [hit('npc:guild'), hit('guild:yes'), wait]
        events += [dict(type='checkpoint', name='registration', screenshot=str(self.root / 'registration.png'))]
        events += [hit('guild:name'), dict(type='text', text='同盟'), hit('guild:check-name'),
                   wait, dict(type='key', key='Enter')]
        events += [hit('guild:create'), wait, dict(type='key', key='Enter')]
        events += [hit('hud:navigation:1'), hit('community:guild'), wait]
        report, _ = self.ui(events, 'guild-register')
        registration = report['checkpoints']['registration']['control_names']
        self.assertTrue({'guild:name', 'guild:check-name', 'guild:create'}.issubset(registration))
        self.assertFalse({'guild:address', 'guild:check-address', 'guild:domain'}.intersection(registration))
        # 新公会的经验为零，没有填充图层。通过公会资料、名册和头顶身份核验实际登记结果。
        data = report['game_ui']['data']['guild']
        self.assertEqual((data['name'], data['master'], data['members'], data['experience']),
                         ('同盟', True, 1, 0))
        self.assertIn('guild:row:0', report['control_names'])
        self.assertIn('town-player-guild', report['control_names'])
        self.assertNotIn('guild:home', report['control_names'])
        with closing(mysql_database.Session(config)) as db:
            self.assertEqual(db.execute("SELECT name,master,grade,gold FROM guilds "
                                        "JOIN guild_state USING(guild_id) JOIN guild_members USING(guild_id) "
                                        "JOIN character_progress USING(character_id)").fetchall(),
                             [('同盟', 1, 1, 400000)])

    @staticmethod
    def birken_route():
        """从赫顿玛尔地图入口走到博肯，用于核对同一菜单的多个公会动作。"""
        import test_npc
        from test_town_presence import enter_street, walk
        tick = dict(type='tick', milliseconds=6000)
        events = test_npc.ENTER + enter_street() + walk('Down', 550) + walk('Left', 1300) + walk('Down', 640)
        events += [tick] + walk('Down', 650) + walk('Right', 3100) + walk('Down', 1400)
        events += [tick] + walk('Down', 600) + walk('Right', 5200)
        return events

    def test_birken_donation(self):
        """会长从博肯捐出全部战点，取消后重新确认，核对界面刷新、个人资产和重复捐赠。"""
        from contextlib import closing
        import mysql_database
        import test_npc
        from test_chatting import lines
        from test_power import GuildServices

        GuildServices.setup_master(self)
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE guild_power SET points=123 WHERE guild_id=1')

        def snap(name):
            """保存该步骤的离屏画面及客户端已收到的公会资料。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root / (name + '.png')))

        npc = test_npc.click(404, 217)
        donate = [dict(type='click', control='npc:donate-power')]
        events = self.birken_route() + npc + [snap('donor')] + donate + [snap('donate')]
        events += [dict(type='click', control='service:cancel'), snap('declined')]
        events += npc + donate + [dict(type='click', control='service:accept'), dict(type='wait_server'),
                                  snap('donated')]
        events += npc + donate + [snap('empty')]
        checkpoints = self.ui(events, 'guild-donation')[0]['checkpoints']
        menu = checkpoints['donor']
        idx = menu['control_names'].index('npc:donate-power')
        self.assertEqual(menu['ui']['states'][idx]['text'], '捐赠')
        self.assertIn('service:accept', checkpoints['donate']['control_names'])
        self.assertIn('已经将123公会势力战点数捐赠为公会经验值。', ''.join(lines(checkpoints['donated'])))
        self.assertEqual(checkpoints['empty']['flow']['modal']['message'], '没有可以捐赠的公会势力战点数。')
        self.assertNotIn('service:accept', checkpoints['empty']['control_names'])
        for key, expected in [('declined', (123, 0)), ('donated', (0, 4920)), ('empty', (0, 4920))]:
            info = checkpoints[key]['game_ui']['data']['guild']
            self.assertEqual((info['points'], info['experience']), expected)
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT points FROM guild_power').fetchone(), (0,))
            self.assertEqual(db.execute('SELECT experience,level FROM guild_state').fetchone(), (4920, 5))
            self.assertEqual(db.execute('SELECT gold FROM character_progress').fetchone(), (3000000,))

    def test_birken_storage(self):
        """真实客户端走到博肯，升级基地、购买仓库、金币存取、材料拆堆及查看流水。"""
        from contextlib import closing
        import mysql_database
        import test_npc
        from test_equipment import right_click
        from test_power import GuildServices

        GuildServices.setup_master(self)
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("INSERT INTO guild_agit VALUES(1,1)")
            db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional) "
                       "VALUES(1,0,74,3171,20)")

        def hit(control):
            """用硬件命中路径点击当前窗口中有名称的控件。"""
            return dict(type='click', control=control)

        def snap(name):
            """每个检查点保留对应宽屏像素和收到的协议快照。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root / (name + '.png')))

        wait = dict(type='wait_server')
        npc = test_npc.click(404, 217)
        events = self.birken_route()
        events += npc + [snap('facilities'), hit('npc:upgrade-agit'), hit('service:accept'), wait]
        events += npc + [hit('npc:guild-storage'), wait, snap('open'), hit('storage:upgrade'),
                         snap('confirm'), hit('service:accept'), wait, snap('upgraded')]
        for action, number in [('deposit', 500), ('withdraw', 300)]:
            events += [hit('storage:gold-' + action), dict(type='text', text=str(number)),
                       hit('stack-number:ok'), wait, snap(action)]
        events += [hit('inventory:page:2')] + right_click(378, 220)
        events += [dict(type='text', text='12'), hit('stack-number:ok'), wait, snap('placed')]
        events += right_click(70, 238) + [dict(type='text', text='4'), hit('stack-number:ok'), wait, snap('taken')]
        events += [hit('storage:history'), wait, snap('log'), hit('storage:back'),
                   hit('game-window:storage:close'), snap('closed')]
        points = self.ui(events, 'guild-storage')[0]['checkpoints']

        def cargo(name):
            """从客户端确认快照取值，独立于下方的持久化核验。"""
            return points[name]['game_ui']['data']['guild_storage']

        self.assertIn('npc:upgrade-agit', points['facilities']['control_names'])
        self.assertIn('npc:guild-storage', points['facilities']['control_names'])
        self.assertEqual(points['open']['game_ui']['data']['guild_agit_stage'], 2)
        self.assertEqual(cargo('open')['stage'], 0)
        self.assertIn('service:accept', points['confirm']['control_names'])
        self.assertEqual(cargo('upgraded')['capacity'], 16)
        self.assertEqual((cargo('deposit')['gold'], cargo('withdraw')['gold']), (500, 200))
        self.assertEqual(cargo('placed')['items']['0']['additional'], 12)
        self.assertEqual(cargo('taken')['items']['0']['additional'], 8)
        self.assertIn('storage:log:3:0', points['log']['control_names'])
        self.assertNotIn('storage:slot:0', points['closed']['control_names'])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT stage FROM guild_agit').fetchone(), (2,))
            self.assertEqual(db.execute('SELECT stage,gold FROM guild_storage').fetchone(), (1, 200))
            self.assertEqual(db.execute('SELECT points FROM guild_power').fetchone(), (3001,))
            self.assertEqual(db.execute('SELECT gold FROM character_progress').fetchone(), (2969800,))
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE item_id=3261').fetchone(), (3497,))
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE item_id=3171').fetchone(), (12,))
            self.assertEqual(db.execute('SELECT deposit,item_id,amount FROM guild_storage_log ORDER BY revision').fetchall(),
                             [(1, 0, 500), (0, 0, 300), (1, 3171, 12), (0, 3171, 4)])
