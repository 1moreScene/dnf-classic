"""通过真实离屏客户端和独立连接验证输入、回显、收件范围和入房提示。"""
import os
import struct
import time
import unittest
from unittest.mock import patch

import test_characters as characters
import test_party as parties
import test_town_presence as town
from test_chatting import ENTER, lines, checkpoint, click
from viewport import INSET, WIDTH


def key(name='Enter'):
    """走正式场景的按键入口。"""
    return dict(type='key', key=name)


def text(value):
    """输入法提交与普通文本共用编辑框。"""
    return dict(type='commit', text=value)


def wait_echo(message):
    """等到真实通知完成排版。"""
    return dict(type='wait_status', chat_last='发言甲 : ' + message, chat_ready=True)


def balloons(report):
    """只读取角色身上的气泡文字，不把聊天历史当成气泡。"""
    texts = {}
    for name, state in zip(report['control_names'], report['ui']['states']):
        if name.startswith('balloon:') and ':text:' in name:
            actor = name.split(':')[1]
            texts[actor] = texts.get(actor, '') + state['text']
    return sorted(texts.values())


class ChatInput(unittest.TestCase):
    """每项测试使用隔离账号、配置文件和频道。"""
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui
    player = parties.PartyTests.player
    select = town.TownPresence.select
    cross = town.TownPresence.cross
    command = parties.PartyTests.command
    read = parties.PartyTests.read
    invite = parties.PartyTests.invite
    update = parties.PartyTests.update
    gate = parties.PartyTests.gate
    loading = parties.PartyTests.loading

    def setUp(self):
        """隔离客户端筛选设置。"""
        characters.CharacterTests.setUp(self)
        config = patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root))
        config.start()
        self.addCleanup(config.stop)

    def create(self):
        """为离屏客户端建好角色并释放登录连接。"""
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create('发言甲')[0], b'\1')
        peer.close()

    def say(self, sender, kind, message, *receivers):
        """独立封装命令 17，伪造的 UID 不能覆盖实际连接身份。"""
        # 普通路由用例只在提交间隔之外发送，边界用例直接控制原始帧。
        time.sleep(0.13)
        raw = characters.wire_string(message)
        sender.send(17, struct.pack('<BHI', kind, 65535, 0) + raw)
        for peer in receivers:
            self.assertEqual(self.read(peer, 12), struct.pack('<BH', kind, sender.actor) + raw)

    def test_both_clients(self):
        """两名正式客户端先在同一街道互发附近消息，再组队互发，分别检查两端实际控件。"""
        accounts = [self.player(name, False) for name in ('发言甲', '发言乙')]
        start = ENTER + town.enter_street() + [dict(type='wait_status', town_players=1)]
        sync = dict(type='wait_server')
        pair = dict(type='wait_status', party_size=2)
        roster = key(']')
        first = dict(type='wait_status', chat_last='发言甲 : 街道甲')
        reply = dict(type='wait_status', chat_last='发言乙 : 街道乙')
        party = dict(type='wait_status', chat_last='发言甲 : 队内甲')
        last = dict(type='wait_status', chat_last='发言乙 : 队内乙')
        inactive = dict(type='window_focus', value=False)
        active = dict(type='window_focus', value=True)
        start += town.walk('Down', 600)
        # 本人回显与对方回复可能在同一批通知里。发送方等回复后逐行核对两条正文，接收方仍先等来信。
        leader = start + town.walk('Left', 600) + [key(), text('街道甲'), key(), inactive, reply, checkpoint('nearby'), active,
                          roster, dict(type='click', control='party-edit'),
                          dict(type='click', control='party-save'), sync,
                          dict(type='wait_status', invitation=True),
                          dict(type='click', control='party-yes'), sync, pair,
                          dict(type='wait_status', chat_ready=True), key(), text('/p 队内甲'), key(), inactive, last]
        guest = start + [inactive, first, active, key(), text('街道乙'), key(), reply, checkpoint('nearby'),
                         dict(type='wait_status', party_count=1), roster,
                         dict(type='click', control='party-details-1'),
                         dict(type='click', control='party-join-1'), sync, pair, inactive, party, active,
                         dict(type='wait_status', chat_ready=True), key(), text('/p 队内乙'), key(), last]
        for i, script in enumerate((leader, guest)):
            script += [dict(type='tick', milliseconds=750),
                       dict(type='checkpoint', name='team', screenshot=str(self.root/f'chat-pair-{i}.png'))]
        for i, state in enumerate(parties.PartyTests.clients(self, accounts, [leader, guest])):
            other = ('发言乙', '发言甲')[i]
            self.assertIn(f'已与[{other}]组成队伍', lines(state['team']))
            self.assertEqual(lines(state['nearby'])[-2:], ['发言甲 : 街道甲', '发言乙 : 街道乙'])
            self.assertEqual(balloons(state['nearby']), ['街道乙', '街道甲'])
            self.assertEqual(balloons(state['team']), ['队内乙', '队内甲'])
            self.assertNotIn('party-notice', state['team']['control_names'])
            self.assertEqual(lines(state['team'])[-2:], ['发言甲 : 队内甲', '发言乙 : 队内乙'])

    def test_room_chat(self):
        """两个账号从私人房间进入同一酒馆，逐端检查普通发言历史与头顶气泡。"""
        from test_options import click as button
        from test_pvp import shot
        accounts = [self.player(name, False) for name in ('比武甲', '比武乙')]
        wait = lambda control: dict(type='wait_status', control=control)
        entry = ENTER + [button('hud:navigation:2'), button('contents:pvp'),
                         wait('game-window:pvp:channel:51'), button('game-window:pvp:channel:51')]
        first = dict(type='wait_status', chat_last='比武乙 : 房间发言')
        reply = dict(type='wait_status', chat_last='比武甲 : 收到了')
        host = entry + [wait('pvp:create'), button('pvp:create'), button('pvp:confirm'),
                        wait('pvp:map'), first, key(), text('//ping'), key('Space'), text(' 40'), key(),
                        key(), text('收到了'), key(), reply, shot('chat-host')]
        guest = entry + [wait('pvp:join:1'), button('pvp:join:1'), button('pvp:accept'),
                         wait('pvp:ready'), key(), text('房间发言'), key(), first, reply, shot('chat-guest')]
        results = parties.PartyTests.clients(self, accounts, [host, guest], output='pvp')
        for report, name in zip(results, ('chat-host', 'chat-guest')):
            self.assertEqual(lines(report[name])[-2:], ['比武乙 : 房间发言', '比武甲 : 收到了'])
            self.assertEqual(balloons(report[name]), sorted(['房间发言', '收到了']))

    def test_party_filter(self):
        """同一条组队系统信息按页过滤。私人房间收得到队友正文，但不能生成队友气泡。"""
        accounts = [self.player(name, False) for name in ('分类甲', '分类乙')]
        roster, sync = key(']'), dict(type='wait_server')
        pair = dict(type='wait_status', party_size=2)
        # 系统类别 22 是从 16 起的第七项。只取消附近页的这一项。
        host = ENTER + click(31, 47, 'right_mouse') + click(41, 144)
        host += [dict(type='checkpoint', name='filter', screenshot=str(self.root/'party-filter.png'))]
        host += click(90, 247) + [checkpoint('off'), dict(type='pointer_leave'), roster,
            dict(type='click', control='party-edit'), dict(type='click', control='party-save'), sync,
            dict(type='wait_status', invitation=True), dict(type='click', control='party-yes'), sync, pair]
        guest = ENTER + [dict(type='wait_status', party_count=1), roster,
            dict(type='click', control='party-details-1'), dict(type='click', control='party-join-1'), sync, pair]
        for script in (host, guest):
            script += [checkpoint('nearby')] + click(240, 45) + [dict(type='pointer_leave'),
                checkpoint('system')] + click(31, 45) + [dict(type='pointer_leave')]
        message = dict(type='wait_status', chat_last='分类甲 : 跨区发言')
        reply = dict(type='wait_status', chat_last='分类乙 : 收到')
        host += [key(), text('/p 跨区发言'), key(), message, reply, checkpoint('done')]
        guest += [message, key(), text('/p 收到'), key(), reply, checkpoint('done')]
        a, b = parties.PartyTests.clients(self, accounts, [host, guest])
        self.assertIn('chat:check:11', a['filter']['control_names'])
        self.assertNotIn('chat:check:11', a['off']['control_names'])
        self.assertNotIn('已与[分类乙]组成队伍', lines(a['nearby']))
        self.assertIn('已与[分类乙]组成队伍', lines(a['system']))
        self.assertIn('已与[分类甲]组成队伍', lines(b['nearby']))
        self.assertIn('已与[分类甲]组成队伍', lines(b['system']))
        self.assertEqual(balloons(a['done']), ['跨区发言'])
        self.assertEqual(balloons(b['done']), ['收到'])
        for state in (a, b):
            self.assertEqual(balloons(state['system']), [])
            self.assertEqual(lines(state['done'])[-2:], ['分类甲 : 跨区发言', '分类乙 : 收到'])

    def test_street_history(self):
        """以现场的角色名和数字内容交替发言。失焦、超过八行及返回前台都须显示同一段历史。"""
        accounts = [self.player('神枪手', False, 2), self.player('123', False, 1)]
        start = ENTER + town.enter_street() + town.walk('Down', 600)
        start += [dict(type='wait_status', town_players=1), key(']')]
        sync = dict(type='wait_server')
        pair = dict(type='wait_status', party_size=2)
        host = start + [dict(type='click', control='party-edit'), dict(type='click', control='party-save'),
                        sync, dict(type='wait_status', invitation=True), dict(type='click', control='party-yes'), sync, pair]
        guest = start[:-1] + [dict(type='wait_status', party_count=1), key(']'),
                         dict(type='click', control='party-details-1'), dict(type='click', control='party-join-1'),
                         sync, pair]
        scripts = [host, guest]
        messages = [(1,'123'), (0,'123'), (1,'111111'), (0,'123111'), (1,'123'),
                    (0,'/p 123'), (1,'/p 11'), (0,'/a 1111111111111111'), (1,'/a 1234')]
        history = []
        for index, (sender, message) in enumerate(messages):
            name = ['神枪手', '123'][sender]
            history.append(name + ' : ' + message.split()[-1])
            for i, script in enumerate(scripts):
                script.append(dict(type='window_focus', value=i == sender))
                if i == sender:
                    script.extend([dict(type='wait_status', chat_ready=True), key(), text(message), key()])
                script.append(dict(type='wait_status', chat_last=history[-1]))
                if index == 5:
                    script.append(checkpoint('party'))
        for i, script in enumerate(scripts):
            script.extend([dict(type='window_focus', value=True),
                dict(type='checkpoint', name='end', screenshot=str(self.root/f'chat-street-{i}.png'))])
        for state in parties.PartyTests.clients(self, accounts, scripts):
            self.assertEqual(lines(state['party'])[-6:], history[:6])
            self.assertEqual(lines(state['end']), history[-8:])

    def test_guild_chat(self):
        """选角拿到公会后通过输入栏切换公会、附近，只有附近发言会生成头顶气泡。"""
        from contextlib import closing
        import mysql_database
        self.create()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'同盟')")
            db.execute("INSERT INTO guild_state(guild_id,master,level) VALUES(1,1,1)")
            db.execute("INSERT INTO guild_members(character_id,guild_id,grade) VALUES(1,1,1)")
        events = ENTER + [key(), text('/g 公会集合'), key(), wait_echo('公会集合'),
                          checkpoint('guild'), key(), text('/a 附近集合'), key(), wait_echo('附近集合')]
        report, _ = self.ui(events, 'guild-chat')
        sent = report['checkpoints']['guild']
        self.assertIn('发言甲 : 公会集合', lines(sent))
        self.assertEqual(balloons(sent), [])
        self.assertEqual(balloons(report), ['附近集合'])

    def test_balloon(self):
        """切到系统页，普通话仍在角色头顶出现。后发言覆盖并独立重计三秒。"""
        self.create()
        message = '这段消息需要自动换行显示'
        events = ENTER + click(240, 45) + [dict(type='pointer_leave'),
            dict(type='checkpoint', name='before', screenshot=str(self.root/'before.png')),
            key(), text(message), key(), wait_echo(message),
            dict(type='checkpoint', name='wrap', screenshot=str(self.root/'chat-wrap.png')),
            dict(type='tick', milliseconds=2000), key(), text('第二条'), key(), wait_echo('第二条'),
            checkpoint('second'),
            dict(type='tick', milliseconds=2999), checkpoint('alive'), dict(type='tick', milliseconds=1)]
        report, _ = self.ui(events, 'balloon')
        folder = characters.ROOT/'artifacts/party'
        folder.mkdir(exist_ok=True)
        (folder/'chat-wrap.png').write_bytes((self.root/'chat-wrap.png').read_bytes())
        states = report['checkpoints']
        self.assertEqual(balloons(states['before']), [])
        self.assertEqual(balloons(states['wrap']), [message])
        self.assertEqual(balloons(states['second']), ['第二条'])
        self.assertEqual(balloons(states['alive']), ['第二条'])
        self.assertEqual(balloons(report), [])
        self.assertEqual(lines(report), lines(states['before']))

        # 取同一帧的原底图，用独立 IMG 解码器比对整个下边框、右下角及尾尖。
        from reference_characters import Reference
        ref = Reference()
        ref.canvas = bytearray(b''.join(characters.png(self.root/'before.png')[2]))
        actual = b''.join(characters.png(self.root/'chat-wrap.png')[2])
        pos = {name: state['position'] for name, state in
               zip(states['wrap']['control_names'], states['wrap']['ui']['states'])}
        actor = states['wrap']['town']['entry']['actor_id']
        x, y = pos[f'balloon:{actor}:3:0']
        self.assertEqual([x, y], [474-INSET-14-10-24, 354-109-14-3-15+5])
        ref.sprite('interface/popup.img', 69, (x, y))
        for i in range(11):
            ref.sprite('interface/popup.img', 72 if i == 2 else 70, (x+5+12*i, y))
        ref.sprite('interface/popup.img', 71, (x+137, y))
        for row in range(11):
            offset = ((y+row)*WIDTH+INSET+x)*3
            self.assertEqual(actual[offset:offset+142*3], ref.canvas[offset:offset+142*3], row)

    def test_rate(self):
        """原始命令绕过输入框。重复正文跨频道受限，另一名玩家可独立发言。"""
        users = a, b = [self.player('限频' + suffix) for suffix in '甲乙']
        self.invite(a, b)
        self.update(users, 0, bytes([0, 4]) + parties.seats(0, a, b))
        body = struct.pack('<BHI', 2, a.actor, 0)
        a.send(17, body + characters.wire_string('重复'))
        a.send(17, body + characters.wire_string('过快'))
        for peer in users:
            self.assertEqual(self.read(peer, 12), struct.pack('<BH', 2, a.actor) + characters.wire_string('重复'))
        self.say(a, 3, '重复')
        self.say(b, 2, '重复', a, b)
        time.sleep(1)
        self.say(a, 2, '重复', a, b)

    def test_unroutable_party_message(self):
        """无队伍时未投递的正文不能覆盖上次成功记录，也不应阻止本人改用附近发送。"""
        player = self.player('独自发言')
        self.say(player, 3, '甲', player)
        self.say(player, 2, '乙')
        self.say(player, 3, '甲')
        self.say(player, 3, '乙', player)

    def test_unavailable_shortcuts(self):
        """未支持的频道、无队伍和粘贴的多重频道前缀都不得自动改发附近。"""
        self.create()
        drafts = ['/w 发言乙', '/R', '/g 公会', '/M /a 师徒', '/p 队内', '/a /w 发言乙 私聊',
                  '/w 发言乙 /a 私聊', '/w  发言乙 目标前有空格',
                  '//unknown 40', '//ping 40 50', '//ping -1', '//ping 601']
        events = ENTER + [checkpoint('before'), key()]
        for i, draft in enumerate(drafts):
            events += [key('SelectAll'), text(draft), key(), checkpoint(str(i))]
        events += [key('SelectAll'), text('/A 公开'), key(), wait_echo('公开')]
        report, _ = self.ui(events, 'unavailable')
        for i, draft in enumerate(drafts):
            state = report['checkpoints'][str(i)]
            self.assertIn('chat:input:edit', state['control_names'])
            index = state['control_names'].index('chat:input:edit')
            self.assertEqual(state['ui']['states'][index]['editor']['text'], draft)
        # 保留入城时实际下发的公告。只有最后一次明确切换到附近才允许新增历史。
        self.assertEqual(lines(report), lines(report['checkpoints']['before']) + ['发言甲 : 公开'])
        self.assertEqual(balloons(report), ['公开'])

    def test_whisper_reply(self):
        """两名正式客户端同屏发信、回信、退出悄悄话，核对接收者不会看到发送端私聊气泡。"""
        accounts = [self.player(name, False) for name in ('发言甲', '发言乙')]
        start = ENTER + town.enter_street() + [dict(type='wait_status', town_players=1)]
        first = dict(type='wait_status', chat_last='发言甲 : 私聊甲')
        reply = dict(type='wait_status', chat_last='发言乙 : 私聊乙', chat_ready=True)
        public = dict(type='wait_status', chat_last='发言甲 : 普通发言')
        sender = start + [key(), text('/W 发言乙 '), checkpoint('target'), text('私聊甲'), key(),
                          reply, checkpoint('answered'), key(), checkpoint('repeat'),
                          key('Backspace'), checkpoint('clear'), text('普通发言'), key(), public,
                          checkpoint('end')]
        recipient = start + [first, checkpoint('incoming'), key(), text('/r '), checkpoint('target'),
                             text('私聊乙'), key(), public, checkpoint('end')]
        a, b = parties.PartyTests.clients(self, accounts, [sender, recipient], output='chat')
        for owner, other in [(a, '发言乙'), (b, '发言甲')]:
            target = owner['target']
            idx = target['control_names'].index('chat:input:recipient')
            self.assertEqual(target['ui']['states'][idx]['text'], f'给[{other}] : ')
        self.assertEqual(balloons(b['incoming']), [])
        self.assertIn('chat:input:recipient', a['repeat']['control_names'])
        self.assertNotIn('chat:input:recipient', a['clear']['control_names'])
        self.assertEqual(lines(a['end'])[-3:], ['给[发言乙] : 私聊甲', '发言乙 : 私聊乙', '发言甲 : 普通发言'])
        self.assertEqual(lines(b['end'])[-3:], ['发言甲 : 私聊甲', '给[发言甲] : 私聊乙', '发言甲 : 普通发言'])

    def test_whisper_no_sender(self):
        """逐字输入没有收件人的回复。错误提示由原版词条给出，草稿不能在下一次按键时泄露。"""
        self.create()
        notice = '答复悄悄话功能只能在收到悄悄话后使用'
        events = ENTER + [checkpoint('before'), key(), text('/r '), text('不'), text('要'), text('公开'),
                          checkpoint('draft'), key(), dict(type='wait_status', chat_last=notice)]
        report, _ = self.ui(events, 'whisper-no-sender')
        draft = report['checkpoints']['draft']
        idx = draft['control_names'].index('chat:input:edit')
        self.assertEqual(draft['ui']['states'][idx]['editor']['text'], '/r 不要公开')
        self.assertEqual(balloons(report), [])
        self.assertEqual(lines(report), lines(report['checkpoints']['before']) + [notice])

    def test_local_command(self):
        """按键输入命令后立即正常发言，正文中间的双斜线不触发命令。"""
        self.create()
        message = '测试 //ping 0'
        events = ENTER + [key(), text('//ping'), key('Space'), text(' 40'), key(),
                          checkpoint('closed'), key(), text(message), key(), wait_echo(message)]
        report, _ = self.ui(events, 'local-command')
        closed = report['checkpoints']['closed']
        self.assertNotIn('chat:input:edit', closed['control_names'])
        self.assertEqual(balloons(closed), [])
        self.assertEqual(lines(report), lines(closed) + ['发言甲 : ' + message])
        self.assertEqual(balloons(report), [message])

    def test_scope(self):
        """三个角色跨私人房间和公共区域，核验收件范围及无法冒用系统类型。"""
        users = a, b, c = [self.player('发言' + suffix) for suffix in '甲乙丙']
        self.say(a, 0, '不可冒充系统')
        self.say(a, 2, '未组队')
        self.say(a, 3, '房间', a)
        self.invite(a, b)
        self.update(users, 0, bytes([0, 4]) + parties.seats(0, a, b))
        self.say(b, 2, '队内', a, b)
        gate = town.position(474, 326, 2)
        aa = self.cross(a, gate, 0, 785, 158)
        self.cross(c, gate, 0, 785, 158, [(a, aa)])
        self.say(a, 3, '同区', a, c)
        self.say(b, 2, '跨区', a, b)
        self.say(c, 3, '旁观', a, c)
        self.command(b, 13)
        self.update(users, 2, parties.seats(0, a))
        self.say(b, 2, '离队')
        self.say(b, 3, '仍在房间', b)
        self.say(a, 3, '同区结束', a, c)

    def test_dungeon(self):
        """进入副本后两种发言均送达队长和队员。"""
        (a, b), bodies = self.loading(2)
        for peer, body in zip((a, b), bodies, strict=True):
            peer.send(40, body)
        for peer in (a, b):
            self.assertEqual(self.read(peer, 30), b'')
        self.say(a, 2, '副本队伍', a, b)
        self.say(b, 3, '副本附近', a, b)

    def test_editor(self):
        """入场只提示一次，候选回车、中文提交、移动键、取消与重新选角互不干扰。"""
        self.create()
        events = ENTER + [checkpoint('welcome'), key(), text('附近'),
                          dict(type='preedit', text='liao'), key(), checkpoint('ime'),
                          text('聊天'), dict(type='physical_key_state', key='KeyI', down=True),
                          dict(type='physical_key_state', key='KeyI', down=False),
                          checkpoint('edit'), key(), wait_echo('附近聊天'), checkpoint('sent'),
                          key(), text('取消'), key('Escape'), key(), key(), checkpoint('cancel'),
                          key('Escape'), dict(type='click', control='system:character'), dict(type='wait_server'), key(), dict(type='wait_server')]
        report, _ = self.ui(events, 'edit')
        states = report['checkpoints']
        welcome = lines(states['welcome'])
        self.assertEqual(''.join(welcome), characters.WELCOME)
        for name in ('ime', 'edit'):
            self.assertIn('chat:input:edit', states[name]['control_names'])
        for name in ('sent', 'cancel'):
            self.assertNotIn('chat:input:edit', states[name]['control_names'])
            self.assertEqual(lines(states[name]), welcome + ['发言甲 : 附近聊天'])
        self.assertEqual(lines(report), welcome)

    def test_solo_dungeon(self):
        """正式客户端单人进图后接受队伍频道回显，普通移动和战斗更新不应使草稿丢失。"""
        from test_dungeon_session import gate_events
        self.create()
        events = gate_events() + [
            dict(type='click', control='worldmap-start'), dict(type='wait_server'),
            dict(type='pointer_leave'), dict(type='tick', milliseconds=1000),
            dict(type='wait_server'), dict(type='tick', milliseconds=2400),
            key(), text('副本'), dict(type='tick', milliseconds=100), text('聊天'),
            key(), wait_echo('副本聊天')]
        report, _ = self.ui(events, 'solo')
        self.assertEqual(report['flow']['page'], 'dungeon')
        self.assertEqual(lines(report)[-1], '发言甲 : 副本聊天')
        self.assertEqual(balloons(report), ['副本聊天'])

    def test_channels(self):
        """用原菜单和 /a、/p 切换，核对服务器回显和通知栏页签。"""
        self.create()
        events = ENTER + [key(']'), dict(type='click', control='party-edit'),
            dict(type='click', control='party-save'), dict(type='wait_server'),
            dict(type='wait_status', party_size=1), key(), text('队内')]
        # 宽屏输入栏贴住底栏上沿。Chatting2 第 54 帧高 22，菜单位于输入栏上方 74 行。
        top = 392 - 22
        events += click(70, top+10, centered=True) + [checkpoint('menu')]
        events += click(72, top-74+2*17+8, centered=True)
        events += [dict(type='preedit', text='dui'), key('Tab'), dict(type='preedit', text=''),
                   key(), wait_echo('队内'), key(), text('/a 街道'), key(), wait_echo('街道'),
                   key(), text('/p 组队'), key(), wait_echo('组队'), key(), key('Tab'),
                   dict(type='wait_status', control='chat:input:channel', button_frame=61), key('Tab'), text('切换'), key(), wait_echo('切换'), checkpoint('all')]
        events += click(72, 45)
        report, _ = self.ui(events, 'channels')
        states = report['checkpoints']
        self.assertIn('chat:input:menu', states['menu']['control_names'])
        self.assertEqual(lines(states['all'])[-4:], ['发言甲 : 队内', '发言甲 : 街道', '发言甲 : 组队', '发言甲 : 切换'])
        self.assertEqual(lines(report)[-2:], ['发言甲 : 队内', '发言甲 : 组队'])


if __name__ == '__main__':
    unittest.main()
