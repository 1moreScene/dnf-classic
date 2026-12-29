"""使用临时账号、真实 Rust 频道和离屏客户端检查放弃地下城。"""
from viewport import INSET, WIDTH
from contextlib import closing
from reference_attributes_exe import OriginalAttributes
import mysql_database
import struct
import time
import unittest

import test_characters as characters
import test_dungeon_session as session
import test_party as party
import test_town_presence as town


def native_disabled_rows(mode):
    """独立执行原 EXE 的全开循环和模式分支，读取六个按钮 +11 的实际结果。"""
    from reference_skill_exe import OriginalSkills
    from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESP
    exe = OriginalSkills()
    base = exe.allocate(0x1B00)
    for offset, count in [(0x1A44, 8), (0x1A48, 9), (0x1A4C, 3), (0x1A50, 4), (0x1A54, 6)]:
        panel = exe.allocate(0xC0)
        exe.write_i(base + offset, panel)
        buttons = [exe.allocate(0xC4) for _ in range(count)]
        exe.write_vector(panel + 0xAC, buttons, 4, exe.write_i)
    # 43FDE0 使用普通城镇的 +4E8。跳过与系统菜单无关的队伍状态查询。
    exe.write_i(0x108BDD8, exe.allocate(0x500))
    stack = 0x200F000
    exe.write_i(stack + 12, mode)
    exe.cpu.reg_write(UC_X86_REG_EBP, stack)
    exe.cpu.reg_write(UC_X86_REG_ESP, stack - 0x80)
    exe.cpu.reg_write(UC_X86_REG_EDI, base)
    for start, end in [(0x95039B, 0x9503EB), (0x95051E, 0x950C8A)]:
        exe.cpu.emu_start(start, end, count=2000)
        assert exe.cpu.reg_read(UC_X86_REG_EIP) == end
    return {i for i, button in enumerate(buttons) if not exe.cpu.mem_read(button + 0x11, 1)[0]}


class StaminaInstructions(unittest.TestCase):
    """使用原虚拟机的四维和城镇当前资源写入接口。"""

    def test_truncation(self):
        """保留非整数十分位，覆盖虚弱、恢复、接近满值和满值。"""
        exe = OriginalAttributes()
        tags = ['[physical attack]', '[physical defense]', '[magical attack]', '[magical defense]']
        stored = [379, 478, 599, 641]
        values = {tag: n / 10 for tag, n in zip(tags, stored)}
        for stamina in (10, 19, 37, 99, 100):
            actual = exe.initial(values, stamina=stamina)
            self.assertEqual([actual[tag] for tag in tags], [n * stamina // 1000 for n in stored])
            self.assertEqual(exe.town_current(537, 283, stamina), (537 * stamina // 100, 283 * stamina // 100))


class ReturnTown(unittest.TestCase):
    """保持原生入场条件，单独调整临时角色的等级和权益。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui
    create = session.DungeonSession.create
    select = town.TownPresence.select
    gate = party.PartyTests.gate
    read = party.PartyTests.read
    command = party.PartyTests.command
    player = party.PartyTests.player
    invite = party.PartyTests.invite
    update = party.PartyTests.update
    loading = party.PartyTests.loading

    def db(self):
        """每次断言都读取已提交的数据。"""
        return mysql_database.Session(self.root / 'characters.json')

    def enter(self, level, diamond=0, stamina=100):
        """从选角进入洛兰首房，返回原连接。"""
        p = self.peer()
        p.roster()
        p.create('回城测试')
        with closing(self.db()) as db, db:
            db.execute('UPDATE characters SET level=?', (level,))
            db.execute('UPDATE character_progress SET stamina=?', (stamina,))
            if diamond:
                db.execute('INSERT INTO account_premiums SELECT account_id,256,? FROM characters',
                           (int(time.time()) + diamond,))
        self.select(p, 0)
        self.gate(p)
        self.start_room(p)
        return p

    def start_room(self, p):
        """使用当前门点，不重复选角。"""
        self.command(p, 15)
        self.read(p, 27)
        self.command(p, 16, struct.pack('<HBB', 1, 0, 0))
        self.read(p, 28)
        self.read(p, 29)

    def back(self, p, used=1, maximum=156, weak=None):
        """逐帧核对门点、本人区域、状态、疲劳及单字节体力。"""
        p.send(45)
        area = town.area(p.actor, 2, 650, 241, 6)
        self.assertEqual(p.receive(), (0, 23, area))
        self.assertEqual(p.receive(), (0, 24, town.users(area)))
        self.assertEqual(p.receive(), (0, 3, p.activity))
        self.assertEqual(p.receive(), (0, 36, struct.pack('<4H', used, maximum, used - (12 if maximum == 188 else 0), 0)))
        if weak:
            self.assertEqual(p.receive(), (0, weak[0], bytes([weak[1]])))
            self.assertEqual(p.receive()[:2], (0, 2))
        with closing(self.db()) as db:
            self.assertEqual(db.execute('SELECT stamina, used_fatigue, max_fatigue FROM characters JOIN character_progress USING(character_id)').fetchone(),
                             (weak[1] if weak else 100, used, maximum))

    def test_penalty(self):
        """达到十八级即生效，再次进入可正常放弃，重复命令不能再扣。"""
        p = self.enter(18)
        self.back(p, weak=(33, 10))
        p.send(45)
        self.start_room(p)
        self.back(p, 2, weak=(33, 10))

    def test_low(self):
        """低等级仍收疲劳，原有虚弱值保留且用通知四同步。"""
        self.back(self.enter(17, stamina=37), weak=(4, 37))

    def test_black_diamond(self):
        """账号黑钻只补发一次二十点，退出时过期则按普通角色结算。"""
        p = self.enter(18, 3600)
        self.back(p, 13, 188)
        self.start_room(p)
        with closing(self.db()) as db, db:
            db.execute('UPDATE account_premiums SET expires_at=UNIX_TIMESTAMP()')
        self.back_expired(p)

    def back_expired(self, p):
        """失效时恢复普通上限，累计疲劳独立于开通补发值。"""
        p.send(45)
        self.assertEqual([p.receive()[1] for _ in range(3)], [23, 24, 3])
        self.assertEqual(p.receive(), (0, 36, struct.pack('<4H', 14, 156, 2, 0)))
        self.assertEqual(p.receive(), (0, 33, bytes([10])))

    def test_offline(self):
        """退选角先落库，离线时间仅按六秒完整周期补给。"""
        p = self.enter(18)
        self.command(p, 7, expect=bytes([1, 0]))
        with closing(self.db()) as db, db:
            self.assertEqual(db.execute('SELECT stamina FROM character_progress').fetchone(), (10,))
            db.execute('UPDATE character_progress SET stamina_updated_at=UNIX_TIMESTAMP()-18')
        self.select(p, 0)
        with closing(self.db()) as db:
            self.assertEqual(db.execute('SELECT stamina FROM character_progress').fetchone(), (13,))

    def test_disconnect(self):
        """不发退出命令直接断线，服务端释放租约前仍需落库。"""
        p = self.enter(18)
        p.close()
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            with closing(self.db()) as db:
                values = db.execute('SELECT stamina,used_fatigue FROM character_progress JOIN characters USING(character_id)').fetchone()
            if values == (10, 1):
                return
            time.sleep(.05)
        self.fail(f'断线结算未落库 {values}')

    def test_exhausted_party(self):
        """任一席位疲劳不足，都要回滚之前的扣费，并告知队长具体席位。"""
        a, b = self.player('疲劳甲'), self.player('疲劳乙')
        self.invite(a, b)
        self.update((a, b), 0, bytes([0, 4]) + party.seats(0, a, b))
        self.gate(a)
        self.gate(b)
        self.command(a, 15)
        for p in (a, b):
            self.read(p, 26)
            self.read(p, 27)
        with closing(self.db()) as db, db:
            db.execute('UPDATE characters SET used_fatigue=max_fatigue WHERE name=?', ('疲劳乙',))
        self.command(a, 16, struct.pack('<HBB', 1, 0, 0), bytes([0, 22]))
        self.assertEqual(a.receive(), (1, 15, bytes([0, 22, 1])))
        with closing(self.db()) as db:
            self.assertEqual(db.execute('SELECT used_fatigue, cumulative_fatigue FROM characters ORDER BY character_id').fetchall(),
                             [(0, 0), (156, 0)])

    def test_party(self):
        """队长在加载阶段放弃，其他席位收到房主通知并继续进图。"""
        (a, b), (_, body) = self.loading(2)
        b.send(40, body)
        a.send(45)
        self.update((b,), 2, party.seats(1, None, b))
        self.assertEqual(self.read(b, 26), bytes([1]))
        self.assertEqual(self.read(b, 30), b'')
        self.read(a, 9)
        self.assertEqual(self.read(a, 23), town.area(a.actor, 2, 650, 241, 6))
        self.assertEqual(self.read(a, 36), struct.pack('<4H', 1, 156, 1, 0))
        with closing(self.db()) as db:
            self.assertEqual(db.execute('SELECT used_fatigue FROM characters').fetchall(), [(1,), (1,)])

    def test_fatigue_hud(self):
        """用原 IMG 检查填充、低值换色和空槽，悬停以闭区间和固定锚点为准。"""
        from test_town import TownReference, png
        self.create()
        reference = TownReference()
        for remaining, maximum, frame in [(156, 156, 3), (16, 156, 3), (15, 156, 25), (0, 188, 25)]:
            with self.subTest(remaining=remaining, maximum=maximum):
                with closing(self.db()) as db, db:
                    if maximum == 188:
                        db.execute('INSERT INTO account_premiums SELECT account_id,256,UNIX_TIMESTAMP()+3600 FROM characters')
                        db.execute('UPDATE character_premium_effects SET active=1 WHERE service_id=256')
                    db.execute('UPDATE characters SET fatigue_day=(UNIX_TIMESTAMP()+7200) DIV 86400,used_fatigue=?,max_fatigue=?',
                               (maximum - remaining, maximum))
                events = session.gate_events()[:3]
                for key, x, y in [('left', 280, 437), ('right', 361, 443), ('outside', 362, 441),
                                  ('above', 320, 436), ('below', 320, 444), ('away', 320, 300)]:
                    events.extend([dict(type='pointer', x=x, y=y), dict(type='checkpoint', name=key)])
                report, path = self.ui(events, f'fatigue-{remaining}')
                points = report['checkpoints']
                for key in ('left', 'right'):
                    tip = points[key]['ui']['help']
                    self.assertEqual(tip['text'], f'疲劳值 : {remaining}/{maximum}')
                    x, y, width, height = tip['rect']
                    self.assertEqual((x + width // 2, y + height), (320, 409))
                for key in ('outside', 'above', 'below'):
                    self.assertNotIn('help', points[key]['ui'])
                reference.sprite('interface/mainhud.img', 0, (0, 392))
                reference.sprite('interface/mainhud.img', frame, (280, 441),
                                 clip=(280, 441, 280 + remaining * 81 // maximum, 443))
                actual = b''.join(png(path)[2])
                for y in (441, 442):
                    line = slice((WIDTH * y + INSET + 280) * 3, (WIDTH * y + INSET + 361) * 3)
                    self.assertEqual(actual[line], reference.canvas[line])

    def test_menu(self):
        """通过真实菜单放弃，检查原区域、四维及当前资源，保留账号连接。"""
        self.create()
        with closing(self.db()) as db, db:
            db.execute('UPDATE characters SET level=18')
        events = session.gate_events() + [
            dict(type='click', control='worldmap-start'), dict(type='wait_server'),
            dict(type='tick', milliseconds=1000), dict(type='wait_server'),
            dict(type='tick', milliseconds=2400), dict(type='pointer', x=320, y=441),
            dict(type='checkpoint', name='room'),
            dict(type='key', key='Escape'), dict(type='checkpoint', name='dungeon-menu')]
        # 使用真实鼠标坐标，禁用按钮不能触发命令、退出客户端或穿透关闭菜单。
        for row in (2, 3, 5):
            events += [dict(type='pointer', x=318, y=279 + row * 26 + 13),
                       dict(type='mouse', down=True), dict(type='mouse', down=False),
                       dict(type='checkpoint', name=f'blocked-{row}')]
        events += [
            dict(type='click', control='system:town'),
            dict(type='wait_server'), dict(type='wait_status', stamina=10, used_fatigue=1),
            dict(type='checkpoint', name='weakened'),
            dict(type='tick', milliseconds=1000), dict(type='wait_server'),
            dict(type='pointer', x=320, y=441), dict(type='checkpoint', name='back'),
            dict(type='key', key='Escape'), dict(type='checkpoint', name='town-menu'),
            dict(type='click', control='system:character'), dict(type='wait_server')]
        data, _ = self.ui(events)
        points = data['checkpoints']
        old, back = points['gate'], points['back']
        names = ('game', 'keyboard', 'character', 'channel', 'town', 'exit')
        disabled_by_mode = {mode: {names[i] for i in native_disabled_rows(mode)} for mode in (1, 3)}
        self.assertEqual(disabled_by_mode, {1: {'town'}, 3: {'character', 'channel', 'exit'}})
        for key in ('dungeon-menu', 'blocked-2', 'blocked-3', 'blocked-5', 'town-menu'):
            point = points[key]
            town_menu = key == 'town-menu'
            self.assertEqual(point['flow']['page'], 'town' if town_menu else 'dungeon')
            states = dict(zip(point['control_names'], point['ui']['states']))
            disabled = {name for name in names if states['system:' + name]['disabled']}
            self.assertEqual(disabled, disabled_by_mode[1 if town_menu else 3])
        self.assertEqual(data['flow']['page'], 'select')
        self.assertEqual(points['room']['flow']['page'], 'dungeon')
        self.assertEqual(back['flow']['page'], 'town')
        for point in (points['room'], back):
            self.assertEqual(point['ui']['help']['text'], '疲劳值 : 155/156')
        self.assertIsNone(back['dungeon'])
        self.assertIsNone(back['worldmap'])
        self.assertEqual(back['town']['entry']['area'], old['town']['entry']['area'])
        status = back['game_ui']['status']
        before = old['game_ui']['status']
        self.assertEqual(status['actor_id'], before['actor_id'])
        for resource in ('hp', 'mp'):
            weak = points['weakened']
            name = f'hud:{resource}:flash:0'
            self.assertIn(name, weak['control_names'])
            self.assertGreater(weak['ui']['states'][weak['control_names'].index(name)]['alpha'], 0)
            key = '[' + resource + ' max]'
            maximum = before['attributes']['values'][key]['base']
            self.assertEqual(status['attributes']['values'][key]['base'], maximum)
            self.assertEqual(status[resource]['value'], maximum // 10)
        for name in ('physical attack', 'physical defense', 'magical attack', 'magical defense'):
            key = '[' + name + ']'
            self.assertEqual(status['attributes']['values'][key]['base'],
                             before['attributes']['values'][key]['base'] // 10)


if __name__ == '__main__':
    unittest.main()
