"""独立 Python 客户端通过临时 TLS 频道核对决斗场真实命令及通知。"""
from pathlib import Path
import json
import os
import subprocess
import time
import mysql_database
import struct
import unittest
from contextlib import closing, ExitStack
import test_characters as chars
import test_town_presence as town
from viewport import INSET


# 100% 底栏上沿在 392。候战纸页按剩余高度缩放，底部操作框整体上移。
SHIFT = 392 - 420


def room_row(y):
    """换算等待室的战场预览、席位与邀请按钮所在行。"""
    return (y * (350 + SHIFT) + 175) // 350


def until(peer, kind, opcode):
    """按类型、编号同时过滤，跳过异步名册，不混淆同号命令和通知。"""
    for _ in range(256):
        k, op, data = peer.receive()
        if (k, op) == (kind, opcode):
            return data
    raise AssertionError((kind, opcode))


def request(peer, op, data=b''):
    """按原版命令正文写入并核对服务器应答。"""
    peer.send(op, data)
    return until(peer, 1, op)


def shot(name):
    """可选保存实际合成的离屏帧供人工核对。"""
    event = dict(type='checkpoint', name=name)
    if folder := os.environ.get('DNF_PVP_SCREENSHOTS'):
        event['screenshot'] = str(Path(folder) / f'{name}.png')
    return event


def hold_button(x, y, label):
    """按住左键跨越多次场景重建后松开，检查真实鼠标路径及按压帧。"""
    return [dict(type='pointer',x=x,y=y),shot(label+'-hover'),dict(type='mouse',down=True),
            dict(type='tick',milliseconds=40),dict(type='tick',milliseconds=40),
            shot(label+'-down'),dict(type='mouse',down=False),shot(label+'-up')]


def seed_items(root, items):
    """选角前只往本次回环测试的角色库写入初始穿戴和背包。"""
    if items:
        with closing(mysql_database.Session(root/'characters.json')) as db, db:
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,durability) '
                           'SELECT character_id,?,?,?,? FROM characters WHERE slot_index=?', items)


class RoomListHit(unittest.TestCase):
    """本地原版目录与扩展快捷栏的重叠区域。"""

    def test_original_room_community(self):
        """执行原社区行启用和快捷键分支，固定同一决斗频道，仅改变场景号。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EDI,
                                       UC_X86_REG_EIP, UC_X86_REG_ESP)
        m = OriginalGameWindows()
        m.write(0x108BDD8, m.manager + 0x6000)
        m.write(m.manager + 0x6000 + 0x4E8, 4)
        # 95051E 还访问个人信息与系统菜单，为三组分别准备控件数组。
        for index, count in ((0, 8), (1, 9), (4, 6)):
            group = m.manager + 0x2000 + index * 0x800
            rows = group + 0x100
            m.write(m.manager + 0x1A44 + 4 * index, group)
            m.write(group + 0xB0, rows, rows + 4 * count)
            m.write(rows, *(group + 0x200 + 0x40 * i for i in range(count)))
        community = m.read(m.read(m.manager + 0x1A48) + 0xB0)
        for scene, end, shortcut in ((1, 0x950C8A, 0xA47FF6), (4, 0x9506DB, 0xA48395)):
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_EDI, m.manager)
            m.write(m.stack + 12, scene)
            m.cpu.emu_start(0x9502AC, 0x9502FB, count=400)
            m.cpu.emu_start(0x95051E, end, count=500)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
            flags = [m.cpu.mem_read(m.read(community + 4 * i) + 0x11, 1)[0] for i in range(9)]
            self.assertEqual(flags, [int(scene == 1)] * 9)
            m.cpu.reg_write(UC_X86_REG_EAX, scene)
            m.cpu.emu_start(0xA47FDA, shortcut, count=16)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), shortcut)

    def test_room_list_bounds(self):
        """执行原目录与扩展槽定位，按管理器的相对顺序构造子链并运行 BC9960。"""
        from reference_skill_exe import OriginalSkills
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EDI,
                                       UC_X86_REG_ESI, UC_X86_REG_ESP)
        m = OriginalSkills()
        root, slot, panel, owner = [m.allocate(0x80) for _ in range(4)]
        frame = 0x200f000
        m.cpu.reg_write(UC_X86_REG_EBP, frame)
        m.cpu.reg_write(UC_X86_REG_ESP, frame - 0x40)
        m.cpu.reg_write(UC_X86_REG_ESI, owner)
        m.write_i(owner + 8, panel)
        m.cpu.emu_start(0xa2fa8e, 0xa2fab3, count=50)
        m.cpu.reg_write(UC_X86_REG_EDI, owner)
        m.cpu.reg_write(UC_X86_REG_EAX, slot)
        m.write_i(frame + 8, 378)
        m.cpu.emu_start(0xa4c014, 0xa4c038, count=50)
        # 955684 追加底栏，95590A 追加 0..16 号弹窗所在容器，省去不参与此处命中的空父层。
        head, left, right = [m.allocate(12) for _ in range(3)]
        for node, after, before, item in [(head, left, right, 0), (left, right, head, slot),
                                           (right, head, left, panel)]:
            m.cpu.mem_write(node, struct.pack('<III', after, before, item))
        for control, key in [(root, 1), (slot, 216), (panel, 3)]:
            m.write_i(control + 0xc, key)
            m.cpu.mem_write(control + 0x10, b'\x01\x01')
        m.write_i(root + 0x60, head)
        m.write_i(root + 0x64, 2)
        mouse = m.allocate(8)
        m.write_i(mouse, 390)
        for entry, address in [(0xbcf120, mouse), (0xbcf130, mouse + 4)]:
            m.cpu.mem_write(entry, b'\xa1' + struct.pack('<I', address) + b'\xc3')
        for y, expected in [(405, 3), (425, 3), (426, 216), (432, 216), (433, -1)]:
            m.write_i(mouse + 4, y)
            self.assertEqual(m.call(0xbc9960, [], root), expected, y)


class Pvp(unittest.TestCase):
    """每个角色持有独立连接，账号和数据库仅存在于临时目录。"""
    setUp = chars.CharacterTests.setUp
    start = chars.CharacterTests.start
    stop = chars.CharacterTests.stop
    tearDown = chars.CharacterTests.tearDown
    peer = chars.CharacterTests.peer
    select = town.TownPresence.select

    def players(self, n, stamina=None, progress=None, items=()):
        """先建角再进入第一大区实有的初级修练场。"""
        owner = self.peer()
        owner.roster()
        other = 'sparring'
        if n>5:
            registration=self.peer(False)
            registration.send(0)
            login=bytes(2)+chars.wire_string(other)+chars.wire_string(chars.FIXTURE_PASSWORD)
            self.assertEqual(request(registration,65535,login),bytes([1]))
            registration.close()
        for name in '甲乙丙丁戊'[:n]:
            self.assertEqual(owner.create('决斗' + name)[0], b'\1')
        seed_items(self.root, items)
        if progress is not None:
            with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                db.executemany('UPDATE characters SET pvp_grade=?,pvp_exp=? WHERE slot_index=?',
                               [(grade, exp, i) for i, (grade, exp) in enumerate(progress)])
        if stamina is not None:
            with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                db.execute('UPDATE character_progress SET stamina=?,stamina_updated_at=UNIX_TIMESTAMP()', (stamina,))
        result = []
        for index in range(n):
            if index<5:
                p=self.peer()
            else:
                p=self.peer(False)
                p.send(0)
                self.assertEqual(request(p,1,login)[0],1)
            p.sock.settimeout(12)
            p.change_channel(51)
            p.roster()
            if index==5:
                for name in '己庚辛壬'[:n-5]:
                    self.assertEqual(p.create('决斗'+name)[0],bytes([1]))
            self.select(p, index%5)
            self.assertEqual(until(p, 0, 41), bytes(2))
            self.assertEqual(len(until(p, 0, 48)), 22)
            result.append(p)
        return result

    ui = chars.CharacterTests.ui

    def test_room_pointer_host(self):
        """房主按住变更战场、选择地图、确认、选队和退房时穿过待机角色更新。"""
        from test_options import ENTER, click
        a = self.peer()
        a.roster()
        a.create('房主甲')
        a.close()
        wait = lambda name: dict(type='wait_status', control=name)
        report,_ = self.ui(ENTER + [click('hud:navigation:2'),click('contents:pvp'),
            wait('game-window:pvp:channel:51'),click('game-window:pvp:channel:51'),
            wait('pvp:create'),click('pvp:create'),click('pvp:confirm'),wait('pvp:map'),
            dict(type='pointer',x=502 + INSET,y=room_row(124)),dict(type='mouse',down=True),
            dict(type='tick',milliseconds=40),dict(type='pointer',x=335,y=268),
            dict(type='mouse',down=False),shot('released-outside'),
            *hold_button(502 + INSET, room_row(124), 'change-map'),*hold_button(548 + INSET, 166, 'pick-map'),
            *hold_button(580 + INSET, 321, 'accept-map'),*hold_button(574 + INSET, room_row(141) + 7, 'choose-side'),
            *hold_button(554 + INSET, room_row(141) + 35, 'blue'),*hold_button(395 + INSET, 400 + SHIFT, 'leave-room'),wait('pvp:create')])
        pts=report['checkpoints']
        self.assertNotIn('pvp:map-confirm',pts['released-outside']['control_names'])
        self.assertIn('pvp:map-confirm',pts['change-map-up']['control_names'])
        self.assertNotIn('pvp:map-confirm',pts['accept-map-up']['control_names'])
        self.assertIn('pvp:side:1',pts['choose-side-up']['control_names'])
        self.assertNotIn('pvp:side:1',pts['blue-up']['control_names'])

    def test_room_inspection(self):
        """点击酒馆中另一名角色的主体，通过人物菜单查看真实装备资料。"""
        from test_options import click
        host, = self.players(1)
        self.assertEqual(request(host,53,bytes([1,0,0,0,0])),bytes([1]))
        other = self.peer()
        other.roster()
        other.create('访客乙')
        other.close()
        sync=dict(type='wait_server')
        wait=lambda name:dict(type='wait_status',control=name)
        self.ui([sync,dict(type='key',key='ArrowRight'),dict(type='key',key='Enter'),sync,
            click('hud:navigation:2'),click('contents:pvp'),wait('game-window:pvp:channel:51'),
            click('game-window:pvp:channel:51'),wait('pvp:join:1'),click('pvp:join:1'),
            click('pvp:accept'),wait('pvp:ready'),wait('town-player-'+str(host.actor)+'-name'),
            *hold_button(116 - INSET, 270, 'inspect-player'),wait('party-inspect'),click('party-inspect'),
            dict(type='wait_status',inspecting='决斗甲'),shot('pub-inspection')])

    def test_room_pointer_guest(self):
        """独立房主在通知 44 中收到来客跨帧点击的准备、撤销、再次准备。"""
        from test_options import click
        host, = self.players(1)
        self.assertEqual(request(host,53,bytes([1,0,0,0,0])),bytes([1]))
        other = self.peer()
        other.roster()
        other.create('访客乙')
        other.close()
        sync=dict(type='wait_server')
        wait=lambda name:dict(type='wait_status',control=name)
        self.ui([sync,dict(type='key',key='ArrowRight'),dict(type='key',key='Enter'),sync,
            click('hud:navigation:2'),click('contents:pvp'),wait('game-window:pvp:channel:51'),
            click('game-window:pvp:channel:51'),wait('pvp:join:1'),click('pvp:join:1'),
            click('pvp:accept'),wait('pvp:ready'),*hold_button(510 + INSET, 400 + SHIFT, 'ready-guest'),
            dict(type='wait_status',control='pvp:ready',button_frame=29),
            *hold_button(510 + INSET, 400 + SHIFT, 'cancel-guest'),
            dict(type='wait_status',control='pvp:ready',button_frame=32),
            *hold_button(510 + INSET, 400 + SHIFT, 'ready-again'),
            dict(type='wait_status',control='pvp:ready',button_frame=29)])
        changes=[]
        for _ in range(80):
            k,op,body=host.receive()
            if (k,op)==(0,44) and body[0]==1:
                changes.append(body[1])
            if (k,op)==(0,43) and changes and body[10:12]==bytes([255,255]):
                break
        self.assertEqual(changes,[0,1,0,1])

    def test_lobby(self):
        """客户端从 HUD 查询频道，重选原角色，建房、切地图、退出。"""
        from test_options import ENTER, click
        a = self.peer()
        a.roster()
        a.create('决斗甲')
        a.close()
        wait = lambda name: dict(type='wait_status', control=name)
        actions = ENTER + [
            click('hud:navigation:2'), click('contents:pvp'),
            wait('game-window:pvp:channel:51'), shot('channels'), click('game-window:pvp:channel:51'),
            wait('pvp:create'), shot('list'), click('pvp:create'), shot('create'), click('pvp:title'),
            dict(type='text', text='对战'), click('pvp:confirm'), wait('pvp:map'),
            click('pvp:map'), shot('picker'), click('pvp:map-next'), click('pvp:choice:4'),
            click('pvp:map-prev'), click('pvp:choice:1'), click('pvp:map-confirm'),
            shot('room'), click('pvp:close'), wait('pvp:create')]
        result, _ = self.ui(actions)
        controls = result['checkpoints']['picker']['control_names']
        self.assertTrue({'pvp:choice:0','pvp:choice:3','pvp:map-confirm'}.issubset(controls))
        self.assertNotIn('pvp:map-confirm',result['checkpoints']['room']['control_names'])
        self.assertIn('pvp-wait',result['checkpoints']['room']['control_names'])
        self.assertEqual(result['flow']['channel']['number'],51)

    def test_room_party_ui(self):
        """大厅可查普通队伍，入座后菜单和快捷键均失效，退房后可再次建队。"""
        from test_options import ENTER, click, point, tap
        with closing(self.peer()) as actor:
            actor.roster()
            actor.create('入座甲')
        wait = lambda name: dict(type='wait_status', control=name)
        report, _ = self.ui(ENTER + [
            click('hud:navigation:2'), click('contents:pvp'),
            wait('game-window:pvp:channel:51'), click('game-window:pvp:channel:51'),
            wait('pvp:create'), tap(']'), shot('lobby-list'), tap('Escape'),
            click('pvp:create'), click('pvp:confirm'), wait('pvp:map'),
            tap(']'), shot('room-key'), click('hud:navigation:1'),
            # 社区第三行。点击禁用行后菜单应留在原位，不能穿透到下层。
            *point(318, 255), shot('room-menu'), tap('Escape'),
            click('pvp:close'), wait('pvp:create'), click('hud:navigation:1'),
            click('community:party'), click('party-edit'), click('party-save'),
            dict(type='wait_server'), dict(type='wait_status', party_size=1), shot('created')])
        pts = report['checkpoints']
        self.assertIn('party-edit', pts['lobby-list']['control_names'])
        for name in ('room-key', 'room-menu'):
            self.assertNotIn('party-edit', pts[name]['control_names'])
            self.assertIn('pvp:map', pts[name]['control_names'])
            self.assertIsNone(pts[name]['flow']['modal'])
        menu = pts['room-menu']
        for control in ('community:party', 'community:friends'):
            self.assertTrue(menu['ui']['states'][menu['control_names'].index(control)]['disabled'])
        self.assertIsNotNone(pts['created']['party']['own'])
        self.assertIsNone(pts['created']['flow']['modal'])

    def test_room_party_protocol(self):
        """同一条创建请求在房主、参战席和观察席均被拒绝，离房后在本频道成功。"""
        host, guest = self.players(2)
        ok, party = bytes([1]), bytes([1, 4])
        self.assertEqual(request(host, 53, bytes([1, 0, 0, 0, 0])), ok)
        self.assertEqual(request(guest, 54, bytes([1, 0, 0]))[0], 1)
        for peer in (host, guest):
            self.assertEqual(request(peer, 12, party), bytes([0, 19]))
        self.assertEqual(request(guest, 55, bytes([1, 3])), ok)
        self.assertEqual(request(guest, 12, party), bytes([0, 19]))
        self.assertEqual(request(guest, 55, bytes([1, 254])), ok)
        self.assertEqual(request(guest, 12, party), ok)

    def test_room_party_late_reply(self):
        """本机收到入座通知前提交建队，处理同批通知与错误 19，不能弹出登录公告。"""
        from concurrent.futures import ThreadPoolExecutor
        import select
        import socket
        from unittest.mock import patch
        from test_options import ENTER, click, tap

        def delay_seats(listener, address):
            """只推迟首份非空名册及后续帧，等真实命令 12 回执到达再按原序交付。"""
            client, server = chars.tls_proxy(listener, address)
            with client, server:
                pending, held = bytearray(), bytearray()
                reply = None
                while ready := select.select([client, server], [], [], 15)[0]:
                    for sock in ready:
                        data = sock.recv(65536)
                        if not data:
                            return reply
                        if sock is client or reply is not None:
                            (server if sock is client else client).sendall(data)
                            continue
                        pending.extend(data)
                        while len(pending) >= 7:
                            kind, opcode, size = struct.unpack_from('<BHI', pending)
                            self.assertGreaterEqual(size, 7)
                            if len(pending) < size:
                                break
                            packet = pending[:size]
                            del pending[:size]
                            # 通知 41 的空表只有两字节数量，另含七字节包头和四字节尾部。
                            seats = kind == 0 and (opcode == 43 or opcode == 41 and size > 13)
                            if not held and not seats:
                                client.sendall(packet)
                                continue
                            held.extend(packet)
                            if (kind, opcode) == (1, 12):
                                client.sendall(held + pending)
                                reply = bytes((((b << 6) | (b >> 2)) & 255) ^ 0xb5 for b in packet[7:])
                                break
                return reply

        with closing(self.peer()) as actor:
            actor.roster()
            actor.create('迟到甲')
        wait = lambda name: dict(type='wait_status', control=name)
        with socket.socket() as listener, ThreadPoolExecutor(max_workers=1) as pool:
            listener.bind(('127.0.0.1', 0))
            listener.listen()
            listener.settimeout(10)
            reply = pool.submit(delay_seats, listener, self.address)
            with patch.object(self, 'address', listener.getsockname()):
                report, _ = self.ui(ENTER + [
                    click('hud:navigation:2'), click('contents:pvp'),
                    wait('game-window:pvp:channel:51'), click('game-window:pvp:channel:51'),
                    wait('pvp:create'), click('pvp:create'), click('pvp:confirm'),
                    tap('Escape'), tap(']'), click('party-edit'), click('party-save'),
                    dict(type='wait_server'), wait('pvp:map'), shot('seated')])
            self.assertEqual(reply.result(), bytes([0, 19]))
        seated = report['checkpoints']['seated']
        self.assertFalse(seated['flow']['pending'])
        self.assertIsNone(seated['flow']['modal'])
        self.assertFalse(seated['party']['visible'])

    def test_room_list_input(self):
        """宽屏目录位于赛丽亚右侧，面板拦截空白处的输入，下方快捷栏仍可拖动。"""
        from test_options import ENTER, click
        from test_npc import click as at, pointer
        from test_skill_quickslot import bar, drag
        a = self.peer()
        a.roster()
        a.create('比试乙')
        a.close()
        wait = lambda name: dict(type='wait_status',control=name)
        result, _ = self.ui(ENTER + [
            pointer(372,199),shot('before-list'),
            click('hud:navigation:2'),click('contents:pvp'),wait('game-window:pvp:channel:51'),
            click('game-window:pvp:channel:51'),wait('pvp:create'),
            pointer(372,199),shot('beside-list'),pointer(372 + INSET,199),shot('over-list'),
            *at(372 + INSET,199),shot('pressed-list'),
            pointer(490,320),dict(type='right_mouse',down=True),dict(type='right_mouse',down=False),
            dict(type='tick',milliseconds=300),shot('right-list'),
            *drag((390, 451), (505, 391)), shot('covered'),
            *drag((390, 451), (505, 405)), shot('edge'),
            click('pvp:close'),dict(type='wait_server'),wait('hud:navigation:2'),pointer(372,199),shot('after-list')])
        pts = result['checkpoints']
        self.assertEqual(bar(pts['covered']), bar(pts['over-list']))
        self.assertEqual(bar(pts['edge'])[220], bar(pts['covered'])[0])
        self.assertNotIn(0, bar(pts['edge']))
        self.assertEqual(pts['right-list']['town']['player']['axes'],pts['over-list']['town']['player']['axes'])
        for name in ('before-list','beside-list','after-list'):
            self.assertIn(pts[name]['ui']['cursor']['frame'],range(120,124))
        for name in ('over-list','pressed-list'):
            self.assertEqual(pts[name]['ui']['cursor']['frame'],62)
            self.assertNotIn('npc:talk',pts[name]['control_names'])

    def test_preset_title(self):
        """用真实点击定位建房窗口，展开候选并选择第二行，检查预设编号往返。"""
        from test_options import ENTER, click
        from test_npc import click as at
        a = self.peer()
        a.roster()
        a.create('比武甲')
        a.close()
        wait = lambda name: dict(type='wait_status',control=name)
        result, _ = self.ui(ENTER + [
            click('hud:navigation:2'),click('contents:pvp'),wait('game-window:pvp:channel:51'),
            click('game-window:pvp:channel:51'),wait('pvp:create'),dict(type='tick',milliseconds=4800),
            *at(623,355),shot('preset-window'),click('pvp:title'),click('pvp:confirm'),
            shot('empty-title'),click('dialog-ok'),click('pvp:title'),dict(type='text',text='房%间'),
            click('pvp:confirm'),shot('invalid-title'),click('dialog-ok'),*at(712,319),shot('preset-list'),
            *at(567,354),shot('preset-selected'),click('pvp:confirm'),wait('pvp:map'),
            dict(type='tick',milliseconds=33),shot('preset-room')])
        pts=result['checkpoints']
        self.assertEqual(pts['empty-title']['flow']['modal']['message'],'请输入房间名')
        self.assertEqual(pts['invalid-title']['flow']['modal']['message'],'含有无法使用的特殊字符')
        form=pts['preset-window']
        for control, label in [('pvp-subject-label','房间名'),('pvp-password-label','密码')]:
            self.assertEqual(form['ui']['states'][form['control_names'].index(control)]['text'],label)
        panel=pts['preset-list']
        title=panel['control_names'].index('pvp:title')
        self.assertEqual(panel['ui']['states'][title]['position'],[561,314])
        rows=[h['rect'] for h in panel['ui']['hits'] if h['control']==title and h['action']['type']=='list_row']
        self.assertEqual(rows[:2],[[556,328,168,18],[556,346,168,18]])
        room=pts['preset-room']
        self.assertEqual(room['ui']['states'][room['control_names'].index('pvp-room-title')]['text'],'高手请进 (1/8)')

    def test_browse_other_room(self):
        """赫顿玛尔角色只浏览别人的房间时仍在本城的赛利亚房间。"""
        from test_options import click
        host, = self.players(1)
        self.assertEqual(request(host,53,bytes(1)+chars.wire_string('切磋')+bytes(4)),bytes([1]))
        other = self.peer()
        other.roster()
        other.create('候场乙')
        other.close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('INSERT INTO character_area SELECT character_id,2,1,846,271,5 FROM characters WHERE slot_index=1')
        sync = dict(type='wait_server')
        wait = lambda name: dict(type='wait_status', control=name)
        result, _ = self.ui([sync,dict(type='key',key='ArrowRight'),dict(type='key',key='Enter'),sync,
            click('hud:navigation:2'),click('contents:pvp'),wait('game-window:pvp:channel:51'),
            click('game-window:pvp:channel:51'),wait('pvp:join:1'),shot('browse'),
            click('pvp:join:1'),shot('roster'),click('pvp:prompt-close'),shot('cancel-join'),
            click('pvp:join:1'),click('pvp:accept'),wait('pvp:ready'),shot('joined'),
            click('pvp:close'),wait('pvp:join:1'),shot('browse-again')])
        pts = result['checkpoints']
        preview = pts['roster']
        self.assertIn('pvp:accept',preview['control_names'])
        self.assertIn('pvp-member-0',preview['control_names'])
        self.assertNotIn('pvp:accept',pts['cancel-join']['control_names'])
        for name in ['browse','roster','cancel-join','browse-again']:
            self.assertEqual(pts[name]['town']['map_path'],'map/hendonmyre/gate_hendon.map')
            self.assertNotIn('pvp:ready',pts[name]['control_names'])
        self.assertEqual(pts['joined']['town']['map_path'],'map/hendonmyre/hendon_pub_pvp.map')

    def test_waiting_movement(self):
        """酒馆内的双击奔跑、跳跃、落地和退出使用与战斗相同的扫描码。"""
        from test_options import ENTER, click
        a = self.peer()
        a.roster()
        a.create('候场甲')
        a.close()
        wait=lambda name:dict(type='wait_status',control=name)
        key=lambda code,down:dict(type='physical_key_state',key=code,down=down)
        tick=dict(type='tick',milliseconds=40)
        result,_=self.ui(ENTER+[
            click('hud:navigation:2'),click('contents:pvp'),wait('game-window:pvp:channel:51'),
            click('game-window:pvp:channel:51'),wait('pvp:create'),click('pvp:create'),
            click('pvp:confirm'),wait('pvp:map'),tick,shot('standing'),
            key('ArrowRight',True),tick,tick,shot('walking'),key('ArrowRight',False),tick,tick,
            key('ArrowRight',True),tick,tick,tick,shot('running'),key('KeyC',True),tick,
            key('KeyC',False),*([tick]*6),shot('jumping'),key('ArrowRight',False),
            *([tick]*34),shot('landed'),click('pvp:close'),wait('pvp:create'),shot('outside')])
        pts=result['checkpoints']
        states={k:next(iter(pts[k]['town']['waiting'].values())) for k in ['standing','walking','running','jumping','landed']}
        self.assertEqual(states['standing']['motion'],'Rest',states)
        self.assertEqual(states['landed']['motion'],'Rest',states)
        for phase in ('walking','running','jumping'):
            self.assertNotEqual(states[phase]['motion'],'Rest',states)
        self.assertGreater(states['walking']['position'][0],states['standing']['position'][0],states)
        self.assertEqual(states['running']['state'],'Running',states)
        owner = pts['standing']['town']['entry']['actor_id']
        commands = pts['landed']['audio']['commands'][len(pts['standing']['audio']['commands']):]
        walk, run = (('G_WALK_FLOOR_LOOP', 'G_RUN_FLOOR_LOOP') if states['standing']['shadow_type'] == 'Mirror'
                     else ('WALK_SOIL_LOOP', 'RUN_SOIL_LOOP'))
        # 双击有两次步行起步，第二次转奔跑，随后跳跃必须停掉第 16 组。
        for group, expected in [(1, [walk, None, walk, None]), (16, [run, None])]:
            key = {'Object': [owner, group]}
            steps = [c.get('Play',{}).get('tag') for c in commands
                     if c.get('Play',{}).get('group') == key or c.get('Stop') == key]
            self.assertEqual(steps, expected, commands)
        self.assertFalse(any(c.get('Play',{}).get('group') == {'Object':[owner,0]} for c in commands))
        self.assertGreater(states['jumping']['position'][2],0,states)
        self.assertEqual(states['landed']['position'][2],0,states)
        self.assertNotIn('waiting',pts['outside']['town'])

    def test_waiting_ui(self):
        """弱角色进频道、开背包切页、在待机房内跨页换技能，退出房间后回城。"""
        from test_options import ENTER, click
        from test_skill_quickslot import drag, pointer, bar
        a = self.peer()
        a.roster()
        a.create('酒馆甲')
        a.close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60,grow_type=17')
            for slot, skill in [(2, 72), (90, 64)]:
                db.execute("INSERT INTO character_skills SELECT character_id,?,1 FROM characters", (skill,))
                db.execute("REPLACE INTO character_skill_slots SELECT character_id,?,? FROM characters",
                           (skill, slot))
            # 由首次选角初始化恢复起点，客户端载入超过六秒也不会先增加一点离线体力。
            db.execute('UPDATE character_progress SET stamina=19,stamina_updated_at=0')
        wait = lambda name: dict(type='wait_status', control=name)
        key = lambda code: dict(type='key', key=code)
        press = lambda code: [dict(type='physical_key_state',key=code,down=b) for b in [True,False]]
        result, _ = self.ui(ENTER + [
            wait('hud:stamina'), dict(type='wait_status', stamina=19), shot('weak'),
            click('hud:navigation:2'), click('contents:pvp'),
            wait('game-window:pvp:channel:51'), click('game-window:pvp:channel:51'),
            wait('pvp:create'), dict(type='wait_status', stamina=100), shot('lobby'),
            dict(type='tick',milliseconds=3027),click('pvp:create'),shot('form'),
            click('pvp:title'), dict(type='text', text='酒馆'),dict(type='tick',milliseconds=918),
            click('pvp:confirm'), wait('pvp:map'),dict(type='tick',milliseconds=16),
            *press('KeyI'), click('inventory:kind:1'),
            shot('bag'), key('Escape'), *press('KeyK'), shot('skills'), click('skills:page:2'),
            *drag((370, 135), (450, 451), [dict(type='tick', milliseconds=80)]), shot('cross'),
            click('skills:page:1'), shot('sword'),
            *drag((450, 451), (403, 135), [pointer(403, 135), dict(type='tick', milliseconds=80),
                                         shot('blood')]), shot('placed'),
            key('Escape'), shot('idle'),
            *drag((390, 451), (505, 391)), shot('room-covered'),
            *drag((390, 451), (505, 405)), shot('room-edge'),
            click('pvp:close'), wait('pvp:create'), shot('left'), click('pvp:close'),
            wait('hud:stamina'), dict(type='wait_status', stamina=19), shot('home')])
        pts = result['checkpoints']
        for name in ['lobby','left']:
            self.assertEqual(pts[name]['town']['map_path'],pts['weak']['town']['map_path'])
            self.assertIn('pvp:create',pts[name]['control_names'])
            self.assertNotIn('hud:stamina',pts[name]['control_names'])
        for name in ['bag', 'skills', 'idle']:
            self.assertEqual(pts[name]['town']['map_path'], 'map/hendonmyre/hendon_pub_pvp.map')
            self.assertNotIn('hud:stamina',pts[name]['control_names'])
        idle=pts['idle']
        self.assertEqual(bar(pts['cross'])[2], 64)
        self.assertIsNone(pts['cross']['game_ui']['skill_inventory'][0]['icon'])
        initial = {slot: skill for slot, skill, _ in pts['skills']['game_ui']['data']['skill_info']['skills']}
        self.assertEqual(initial[2], 72)
        first = next(s for s in pts['sword']['game_ui']['skill_inventory'] if s['slot'] not in initial)
        self.assertEqual(first['icon']['id'], 72)
        self.assertEqual(pts['blood']['game_ui']['skill_inventory'][0]['slot'], 90)
        self.assertEqual(pts['placed']['game_ui']['skill_inventory'][1]['icon']['id'], 64)
        self.assertEqual(bar(pts['room-covered']), bar(idle))
        self.assertEqual(bar(pts['room-edge'])[220], bar(idle)[0])
        self.assertEqual(idle['ui']['states'][idle['control_names'].index('pvp-room-title')]['text'],'酒馆 (1/8)')
        self.assertIn('inventory:kind:1',pts['bag']['control_names'])
        self.assertNotIn('inventory:kind:1',pts['idle']['control_names'])
        self.assertIn('pvp:map',pts['idle']['control_names'])
        self.assertIn(dict(Resident=5),[w['kind'] for w in pts['skills']['game_ui']['manager']['instances'] if w['visible']])
        self.assertEqual(pts['weak']['flow']['channel']['number'],pts['home']['flow']['channel']['number'])
        self.assertEqual(pts['weak']['town']['map_path'],pts['home']['town']['map_path'])

    def test_recovery(self):
        """在线恢复跨频道保留余秒，满值和剩余虚弱分别回城，决斗频道不扣钱。"""
        p = self.peer()
        p.roster()
        p.create('体力甲')
        home = p.channel_info[20+struct.unpack_from('<I',p.channel_info,16)[0]+9]
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            with db:
                db.execute('UPDATE characters SET level=18')
                db.execute('UPDATE character_progress SET stamina=19,gold=20000,stamina_updated_at=UNIX_TIMESTAMP()')
            self.select(p,0)
            for initial, expected in [(19,28),(94,100)]:
                with db:
                    db.execute('UPDATE character_progress SET stamina=?,stamina_updated_at=UNIX_TIMESTAMP()-22',(initial,))
                self.assertEqual(request(p,7),bytes([1,0]))
                p.change_channel(51)
                p.roster()
                self.select(p,0)
                until(p,0,48)
                self.assertEqual(request(p,9),bytes([0,19]))
                value,age=db.execute('SELECT stamina,UNIX_TIMESTAMP()-stamina_updated_at FROM character_progress').fetchone()
                self.assertEqual(value,initial)
                self.assertGreaterEqual(age,22)
                with db:
                    db.execute('UPDATE character_progress SET stamina_updated_at=UNIX_TIMESTAMP()-82')
                self.assertEqual(request(p,7),bytes([1,0]))
                p.change_channel(home)
                p.roster()
                self.select(p,0)
                value,age,gold=db.execute('SELECT stamina,UNIX_TIMESTAMP()-stamina_updated_at,gold FROM character_progress').fetchone()
                self.assertEqual((value,gold),(expected,20000))
                if expected < 100:
                    self.assertGreaterEqual(age,22)

    def test_clients(self):
        """两个实际离屏客户端从同一账号选不同角色，模拟键盘移动与攻击。"""
        self.play_clients(False)

    def test_observer_roster(self):
        """已有观察者时再入房，观察席按组排到本人之后，返回蓝队后按实际席号复原。"""
        from test_options import click
        from test_chatting import lines
        host, guest = self.players(2)
        self.assertEqual(request(host,53,bytes([1,0,0,0,0])),bytes([1]))
        self.assertEqual(request(guest,54,bytes([1,0,0]))[0],1)
        self.assertEqual(request(guest,55,bytes([1,3])),bytes([1]))
        third = self.peer()
        third.roster()
        self.assertEqual(third.create('观战丙')[0],bytes([1]))
        third.close()
        wait = lambda name: dict(type='wait_status',control=name)
        sync = dict(type='wait_server')
        start = '[观战丙]开启了观战模式'
        end = '[观战丙]取消了观战模式'
        result,_ = self.ui([sync,dict(type='key',key='ArrowRight'),dict(type='key',key='ArrowRight'),
            dict(type='key',key='Enter'),sync,click('hud:navigation:2'),click('contents:pvp'),
            wait('game-window:pvp:channel:51'),click('game-window:pvp:channel:51'),
            wait('pvp:join:1'),click('pvp:join:1'),click('pvp:accept'),wait('pvp:ready'),
            wait('pvp-name-1'),shot('observer-joined'),click('pvp:sides'),click('pvp:side:3'),
            dict(type='wait_status',chat_last=start),shot('observer-group'),
            click('pvp:sides'),click('pvp:side:2'),dict(type='wait_status',chat_last=end),
            shot('observer-left')])
        for name,order in [('observer-joined',[2,0,1]),('observer-group',[2,1,0]),('observer-left',[2,0,1])]:
            point = result['checkpoints'][name]
            states = dict(zip(point['control_names'],point['ui']['states']))
            self.assertEqual(sorted(range(3),key=lambda i: states[f'pvp-name-{i}']['position'][1]),order)
            self.assertEqual({f['seat'] for f in point['town']['waiting'].values()},
                             {0} if name=='observer-group' else {0,2})
        history = lines(result['checkpoints']['observer-left'])
        self.assertEqual(history.count(start),1)
        self.assertEqual(history.count(end),1)

    def test_observer_waiting(self):
        """从双端实际点击观察席、切换模式和参战席，核对名单、角色、动作与位置同步。"""
        def check(tick):
            """只读双方场景，不直接改变角色或席位。"""
            def step(i, label=None, **event):
                """使用真实时间步进，保留可选离屏截图。"""
                if label and (folder := os.environ.get('DNF_PVP_SCREENSHOTS')):
                    event['screenshot'] = str(Path(folder)/(label+'.png'))
                return tick(i, inspect_waiting=True, **event)

            def wait_for(condition):
                """等待两端都收到通知，并完成同一帧的地图重建。"""
                for _ in range(100):
                    states = [step(0),step(1)]
                    if condition(*states):
                        return states
                    time.sleep(.02)
                self.fail([[s['town'].get('waiting'),[n for n in s['controls'] if n.startswith('pvp:')]]
                           for s in states])

            def choose(option, y):
                """经过本人的选队菜单提交真实席号。"""
                self.assertIn('pvp:side:'+str(option),step(1,click=[573 + INSET, room_row(141) + 8])['controls'])
                step(1,click=[552 + INSET, room_row(141) + y - 141])

            def observing(host, guest):
                """名单仍有两人，场景内只剩房主。"""
                return all([f['seat'] for f in s['town'].get('waiting',{}).values()]==[0]
                           for s in (host,guest))

            def both(host, guest):
                """等待两名角色都实际安装到双方的酒馆。"""
                return all(len(s['town'].get('waiting',{}))==2 for s in (host,guest))

            host,guest = wait_for(lambda a,b: both(a,b) and 'pvp:ready' in a['controls'])
            uid = str(guest['town']['entry']['actor_id'])
            host_id = str(host['town']['entry']['actor_id'])

            def circles(state):
                """只核对组号生成的脚下图像，与城镇本机标记分开。"""
                return {c.removeprefix('pvp-team-circle-') for c in state['controls']
                        if c.startswith('pvp-team-circle-')}

            self.assertEqual(circles(host),{uid})
            self.assertEqual(circles(guest),{host_id})
            for f in guest['town']['waiting'].values():
                self.assertEqual(f['motion'],'Rest')
            point = guest['town']['waiting'][uid]['position']
            # 房主在客人选队期间关闭另一空座，41 和 43 不应吞掉已打开的下拉框。
            self.assertIn('pvp:side:3',step(1,click=[573 + INSET, room_row(141) + 8])['controls'])
            step(0,click=[554 + INSET, room_row(191)])
            _,menu = wait_for(lambda a,b: 'pvp-closed-seat-2' in b['controls'])
            self.assertIn('pvp:side:3',menu['controls'])
            step(1,click=[552 + INSET, room_row(141) + 47])
            wait_for(observing)
            for i in range(2):
                s = step(i, 'observer-'+('guest' if i else 'host'))
                controls = s['controls']
                self.assertTrue({'pvp-name-1','pvp-icon-1','pvp-status-1','pvp-wait'} <= set(controls))
                self.assertNotIn('pvp:ready',controls)
                self.assertEqual(circles(s), {host_id} if i else set())
                self.assertEqual('town-player-circle' in controls,i==0)
                self.assertEqual('town-player-name' in controls,i==0)
                self.assertNotIn('town-player-'+uid+'-name',controls)
                self.assertFalse(any(name.startswith('appearance-'+uid+'-比武乙-') for name in controls))
            # 唯一参战者也要向观察端同步。观察端按住方向和跳跃不能重新生成角色。
            heights = []
            for n in range(38):
                step(0,keys={'KeyC': 3 <= n < 6})
                state = step(1,keys={'KeyC': n < 4, 'ArrowRight': n < 8})
                self.assertNotIn(uid,state['town']['waiting'])
                heights.append(next(iter(state['town']['waiting'].values()))['position'][2])
                time.sleep(.012)
            self.assertGreater(max(heights),0)
            step(0,click=[448 + INSET, 371 + SHIFT])
            # 非房主始终有 mode-solo 图片，须等到其房间状态已切换，再打开个人战菜单。
            wait_for(lambda a,b: observing(a,b) and 'pvp:team' in a['controls']
                     and 'mode-solo' in b['controls'] and a['room_mode']==b['room_mode']==0)
            self.assertFalse(circles(step(1,'observer-solo')))
            choose(0,162)
            host,guest = wait_for(both)
            self.assertFalse(circles(host) | circles(guest))
            self.assertEqual(guest['town']['waiting'][uid]['position'],point)
            self.assertIn('pvp:ready',guest['controls'])
            self.assertIn('pvp-wait',host['controls'])
            self.assertEqual(guest['town']['waiting'][uid]['motion'],'Rest')
            self.assertIsNone(guest['town']['waiting'][uid]['libra'])
            self.assertIn('town-player-circle',guest['controls'])
            self.assertIn('town-player-'+uid+'-name',host['controls'])
            step(1,'observer-return')
            choose(4,175)
            wait_for(observing)
            choose(0,162)
            wait_for(both)
            step(1,click=[510 + INSET, 400 + SHIFT])
            wait_for(lambda a,b: both(a,b) and 'pvp:ready' in a['controls'])
        self.play_clients(False,waiting=check)

    def room_controls(self, tick):
        """在真实场景反复重建时驱动双端鼠标并等待远端控件。"""
        def step(i, at=None, image=None):
            """每次只操作一个客户端，截图保留另一端真实的房间状态。"""
            event = {}
            if at:
                tick(i, inspect_waiting=True, click=at, down=True)
                tick(i, inspect_waiting=True)
                event.update(click=at, down=False)
            if image and (folder := os.environ.get('DNF_PVP_SCREENSHOTS')):
                event['screenshot'] = str(Path(folder) / (image+'.png'))
            return tick(i, inspect_waiting=True, **event)['controls']

        def wait(i, control):
            """同步两端并等待目标控件出现。"""
            for _ in range(90):
                step(1-i)
                controls = step(i)
                if control in controls:
                    return
                time.sleep(.025)
            self.fail((control, [c for c in controls if c.startswith('pvp')]))

        return step, wait

    def test_decline_invitation(self):
        """点否只关闭公共问答窗，受邀人可继续使用房间目录。"""
        def check(tick):
            """拒绝后再手动申请加入，验证两个按键没有穿透。"""
            step, wait = self.room_controls(tick)
            wait(0, 'pvp:invite')
            step(0, [505 + INSET, room_row(330)], 'decline-open')
            wait(0, 'pvp-invitation')
            step(0, [342,124])
            wait(1, 'party-no')
            step(1, [346,267])
            wait(1, 'pvp:join:1')
            self.assertNotIn('party-yes', step(1))
            step(1, [464 + INSET, 55])
            wait(1, 'pvp:accept')
            self.assertNotIn('pvp-name-1', step(0))

        self.play_clients(False, waiting=check, invite=True)

    def test_room_invitation(self):
        """两个真实客户端分别点击邀请、确认，经 41 和 43 进入同一房间并准备。"""
        def check(tick):
            """由房主发起，受邀人不点击房间目录。"""
            step, wait = self.room_controls(tick)
            wait(0, 'pvp:invite')
            step(0, [505 + INSET, room_row(330)])
            wait(0, 'pvp-invitation')
            controls = step(0, image='invite-window')
            self.assertEqual(sum(c.startswith('pvp:invite-player:') for c in controls), 1)
            step(0, [342,124])
            wait(1, 'party-yes')
            step(1, image='invite-question')
            self.assertTrue(any(c.startswith('pvp-invited-') for c in step(0, image='invite-sent')))
            step(0, [236,309])
            step(1, [282,267])
            wait(1, 'pvp:ready')
            step(1, [508 + INSET, 400 + SHIFT])
            wait(0, 'pvp:ready')
            self.assertIn('pvp-name-1', step(0, image='invite-joined'))

        self.play_clients(False, waiting=check, invite=True)

    def test_invitation_capacity(self):
        """只向指定受邀者授权口令房入座，迟到的同意也必须遵守关闭席位。"""
        host, guest, late = self.players(3)
        ok = bytes([1])
        create = bytes([1,0,0,1])+chars.wire_string('321')+bytes([0])
        self.assertEqual(request(host,53,create),ok)
        for slot in range(2,8):
            self.assertEqual(request(host,55,bytes([slot,254])),ok)
        response = struct.pack('<HBI',host.actor,2,0)
        self.assertEqual(request(host,10,struct.pack('<HBI',guest.actor,2,0)),ok)
        self.assertEqual(until(guest,0,7),response)
        self.assertEqual(request(late,11,response)[0],0)
        self.assertEqual(request(late,54,bytes([1,0,0])),bytes([0,6]))
        self.assertEqual(request(host,10,struct.pack('<HBI',late.actor,2,0)),ok)
        self.assertEqual(until(late,0,7),response)
        self.assertEqual(request(guest,11,response),ok+response[:3])
        self.assertEqual(request(late,11,response),bytes([0,4,2]))
        self.assertEqual(request(host,10,struct.pack('<HBI',late.actor,2,0)),bytes([0,4,2]))

    def test_invitation_protocol(self):
        """验证类型 2 的通知长度、重复应答、准备限制、换房失效及加入分队。"""
        host, guest, other = self.players(3)
        def peer(actor):
            """10 和 11 共用对方编号、决斗类型和零参数。"""
            return struct.pack('<HBI', actor.actor, 2, 0)
        create = bytes([1,0,0,0,0])
        ok = bytes([1])
        self.assertEqual(request(host,53,create),ok)
        self.assertEqual(request(guest,11,peer(host))[0],0)
        self.assertEqual(request(host,10,peer(host))[0],0)
        self.assertEqual(request(host,10,peer(guest)),ok)
        self.assertEqual(until(guest,0,7),peer(host))
        self.assertEqual(request(host,10,peer(guest)),bytes([0,18,2]))
        self.assertEqual(request(host,55,bytes([0,254])),ok)
        self.assertEqual(request(host,53,create),ok)
        self.assertEqual(request(guest,11,peer(host))[0],0)
        self.assertEqual(request(host,10,peer(guest)),ok)
        self.assertEqual(until(guest,0,7),peer(host))
        self.assertEqual(request(guest,11,struct.pack('<HBI',host.actor,0,0))[0],0)
        self.assertEqual(request(guest,11,peer(host)),ok+peer(host)[:3])
        self.assertEqual(until(guest,0,43)[5:10:4],bytes([1,2]))
        self.assertEqual(until(host,0,8),struct.pack('<HBI',guest.actor,2,host.actor))
        self.assertEqual(request(guest,11,peer(host))[0],0)
        self.assertEqual(request(guest,56,ok),ok)
        self.assertEqual(request(guest,10,peer(other))[0],0)
        self.assertEqual(request(guest,56,bytes([0])),ok)
        self.assertEqual(request(guest,10,peer(other)),ok)
        self.assertEqual(until(other,0,7),peer(guest))
        self.assertEqual(request(host,55,bytes([1,254])),ok)
        self.assertEqual(request(guest,54,bytes([1,0,0]))[0],1)
        self.assertEqual(request(other,11,peer(guest))[0],0)

    def test_kick_seat(self):
        """请出中间席前先通知全房，原位可重入，手动封座和自行退出不触发请出。"""
        host, guest, third, lobby = self.players(4)
        ok = bytes([1])
        join = bytes([1,0,0])
        self.assertEqual(request(host,53,bytes([1,0,0,0,0])),ok)
        for player in (guest,third):
            self.assertEqual(request(player,54,join)[0],1)
        self.assertEqual(request(host,55,bytes([3,254])),ok)
        self.assertEqual(request(guest,56,ok),ok)
        self.assertEqual(request(host,55,bytes([1,255]))[0],0)
        self.assertEqual(request(host,55,bytes([1,254])),ok)
        for player in (host,guest,third):
            self.assertEqual(until(player,0,10),bytes([1,2]))
            until(player,0,41)
        for player in (host,third):
            seats = until(player,0,43)
            self.assertEqual(seats[8:12],bytes([1,255,255,255]))
            self.assertEqual(struct.unpack_from('<H',seats,14)[0],third.actor)
            self.assertEqual(seats[16:20],bytes([3,254,255,255]))
        self.assertEqual(request(guest,54,join),ok+bytes(8))
        self.assertEqual(struct.unpack_from('<H',until(guest,0,43),10)[0],guest.actor)
        self.assertEqual(request(guest,55,bytes([1,254])),ok)
        # 用同一连接后发的应答作为界限，检查大厅隔离和房内没有重复通知。
        for player in (lobby,host,third,guest):
            player.send(56,bytes(1))
            while True:
                kind, op, data = player.receive()
                if (kind,op) == (1,56):
                    break
                self.assertNotEqual((kind,op),(0,10),data)

    def test_kick_waiting(self):
        """双客户端请出、公告确认、手动封座再开放、重入同席并正常离开。"""
        def check(tick):
            """按实际控件等待两端刷新，检查弹窗不穿透到目录。"""
            step, wait = self.room_controls(tick)
            wait(0,'pvp:ready')
            step(0,[394 + INSET, room_row(171)])
            wait(0,'pvp:accept')
            step(0,[288,267])
            wait(1,'pvp:create')
            wait(0,'pvp:seat:1')
            host = step(0,image='kick-host')
            guest = step(1,image='kick-guest')
            self.assertNotIn('pvp-closed-seat-1',host)
            self.assertIn('dialog-message-0',guest)
            self.assertIn('dialog-ok',guest)
            self.assertNotIn('dialog-ok',host)
            self.assertEqual(tick(0,inspect_waiting=True)['chat_last'],'[比武乙]被房主强行请出房间')
            self.assertNotIn('pvp:accept',step(1,[464 + INSET, 55]))
            self.assertNotIn('dialog-ok',step(1,[320,258]))
            step(0,[404 + INSET, room_row(170)])
            wait(0,'pvp-closed-seat-1')
            step(0,[604 + INSET, room_row(170)])
            for _ in range(90):
                if 'pvp-closed-seat-1' not in step(0):
                    break
                time.sleep(.025)
            self.assertNotIn('pvp-closed-seat-1',step(0))
            step(1,[464 + INSET, 55])
            wait(1,'pvp:accept')
            step(1,[320,313])
            wait(1,'pvp:ready')
            wait(0,'pvp:kick:1')
            self.assertIn('pvp-wait',step(0,image='kick-rejoined'))
            step(1,[395 + INSET, 399 + SHIFT])
            wait(1,'pvp:create')
            self.assertNotIn('dialog-ok',step(1))

        self.play_clients(False,waiting=check)

    def test_kick_middle(self):
        """按三人组队战请出中间席，两端保留各自的首行及相同的空席底图。"""
        from test_ui_runtime import png

        def check(tick):
            """第三条连接先占第二席，两个离屏客户端分别占第一、第三席。"""
            step, wait = self.room_controls(tick)
            middle = self.peer()
            middle.change_channel(51)
            middle.roster()
            self.assertEqual(middle.create('比武丙')[0],bytes([1]))
            self.select(middle,2)
            self.assertEqual(request(middle,54,bytes([1,0,0]))[0],1)
            self.assertEqual(request(middle,55,bytes([1,1])),bytes([1]))
            step(1,[464 + INSET, 55])
            wait(1,'pvp:accept')
            step(1,[320,313])
            wait(1,'pvp:ready')
            wait(0,'pvp:kick:2')
            step(0,[461 + INSET, room_row(170)])
            wait(0,'pvp:accept')
            step(0,[288,267])
            wait(0,'pvp:seat:1')
            self.assertEqual(until(middle,0,10),bytes([1,2]))
            frames = []
            for i, name in enumerate(('middle-host','middle-guest')):
                path = Path(os.environ.get('DNF_PVP_SCREENSHOTS',self.root))/(name+'.png')
                for _ in range(90):
                    state = tick(i,inspect_waiting=True)
                    if 'pvp-name-1' not in state['controls']:
                        break
                    time.sleep(.025)
                state = tick(i,inspect_waiting=True,screenshot=str(path))
                self.assertEqual({c for c in state['controls'] if c.startswith('pvp-name-')},
                                 {'pvp-name-0','pvp-name-2'})
                self.assertNotIn('pvp-closed-seat-1',state['controls'])
                self.assertEqual(state['chat_last'],'[比武丙]被房主强行请出房间')
                frames.append(png(path)[2])
            # 第四行起双方都为空席，房主不应额外显示绿色色块或眼睛。
            self.assertEqual(*[[line[(542+2*INSET)*3:(568+2*INSET)*3] for line in frame[room_row(207):room_row(317)]] for frame in frames])

        self.play_clients(False,waiting=check,invite=True)

    def test_rejoin_sides(self):
        """两端退房重进并在天空之城重现同色配置，不切换模式即可改回对战。"""
        def check(tick):
            """实际点击下拉、选项及开始按钮，等待服务器的名单与准备广播。"""
            step, wait = self.room_controls(tick)
            wait(0,'pvp:ready')
            step(1,[395 + INSET, 399 + SHIFT])
            wait(1,'pvp:join:1')
            wait(0,'pvp-wait')
            step(0,[498 + INSET, room_row(124)])
            step(0,[527 + INSET, 313])
            step(0,[527 + INSET, 313])
            step(0,[539 + INSET, 163])
            step(0,[578 + INSET, 321])
            step(1,[464 + INSET, 55])
            wait(1,'pvp:accept')
            step(1,[320,313])
            wait(1,'pvp:ready')
            step(1,[510 + INSET, 399 + SHIFT])
            wait(0,'pvp:ready')
            controls=step(0,[552 + INSET, room_row(170)],'rejoined')
            self.assertNotIn('pvp:seat:1',controls)
            self.assertNotIn('pvp:side:1',controls)
            # 房主点其他成员的整行会打开请出确认，取消后让该成员自行换队。
            self.assertIn('pvp:cancel',controls)
            step(0,[362,267])
            step(1,[573 + INSET, room_row(141) + 8])
            wait(1,'pvp:side:1')
            step(1,image='sides')
            step(1,[552 + INSET, room_row(141) + 21])
            wait(0,'pvp-wait')
            # 房主在 41 就能得知双方同色，来客必须等到 44 切回准备帧才可再次准备。
            for frame in (32,29):
                for _ in range(90):
                    self.assertIn('pvp-wait',step(0))
                    if tick(1,inspect_waiting=True)['ready_frame'] == frame:
                        break
                    time.sleep(.025)
                else:
                    self.fail(('来客准备按钮未更新', frame))
                if frame == 32:
                    step(1,[510 + INSET, 400 + SHIFT])
            for controls in (step(0,[510 + INSET, 400 + SHIFT],'same-side'), step(1)):
                self.assertFalse(any(c.startswith('pvp-team-circle-') for c in controls))
            step(0,[573 + INSET, room_row(141) + 8])
            wait(0,'pvp:side:2')
            step(0,[230,277])
            self.assertNotIn('pvp:side:2',step(0))
            step(0,[573 + INSET, room_row(141) + 8])
            wait(0,'pvp:side:2')
            step(0,[552 + INSET, room_row(141) + 34])
            wait(0,'pvp:ready')
            for i in (0,1):
                other = tick(1-i,inspect_waiting=True)['town']['entry']['actor_id']
                wait(i,f'pvp-team-circle-{other}')
                controls = step(i,image='opposite-sides' if i==0 else 'opposite-guest')
                self.assertEqual([c for c in controls if c.startswith('pvp-team-circle-')],
                                 [f'pvp-team-circle-{other}'])
            step(0,[510 + INSET, 400 + SHIFT])
            for _ in range(100):
                a,b=tick(0),tick(1)
                if a and b:
                    break
                time.sleep(.02)
            for state in (a,b):
                self.assertIsNotNone(state)
                self.assertEqual(state['map_index'],50040)
                self.assertEqual(state['pvp']['mode'],1)
        self.play_clients(False,waiting=check)

    def test_snow_steps(self):
        """雪地双端各自从角色动作启停第 16 组，同一动作的后续位置通知不能反复启动。"""
        def exercise(tick, local, peer):
            """保持至两端都观察到奔跑，再松开并等接收端恢复站立。"""
            owner = peer['others'][0]['actor']
            group = {'Object': [owner, 16]}
            for down in [True, True, False, False, True, True, True]:
                local = tick(0, keys={'ArrowRight': down})
                peer = tick(1)
                time.sleep(.015)
            for _ in range(40):
                if peer['others'][0]['state'] == 'Running':
                    break
                local = tick(0)
                peer = tick(1)
                time.sleep(.015)
            self.assertEqual((local['state'], peer['others'][0]['state']), ('Running', 'Running'))
            for _ in range(40):
                local = tick(0, keys={'ArrowRight': False}, inspect_steps=True)
                peer = tick(1, inspect_steps=True)
                if peer['others'][0]['state'] == 'Standing':
                    break
                time.sleep(.015)
            self.assertEqual((local['state'], peer['others'][0]['state']), ('Standing', 'Standing'))
            for side in (local, peer):
                steps = [c.get('Play',{}).get('tag') for c in side['steps']
                         if c.get('Play',{}).get('group') == group or c.get('Stop') == group]
                self.assertEqual(steps, ['R_RUN_SNOW_LOOP', None])
        self.play_clients(False, map_choice=5, exercise=exercise)

    def test_clients_survival(self):
        """带密码进入生存战，实际受击端复活后可再次受到对端技能伤害。"""
        self.play_clients(True)

    def test_equipment_waiting(self):
        """酒馆里连续换武器、穿防具，双方的待机对象要同时更新，不能等到开战。"""
        def check(tick):
            """从两台客户端各自的待机角色读取房主武器和防御。"""
            def host(i):
                """房主固定在本次房间的第零席。"""
                state = tick(i, inspect_waiting=True)
                return next((f['worn'] for f in state['town']['waiting'].values()
                             if f['seat'] == 0), None)

            for _ in range(90):
                original = host(0)
                if original and host(1) == original:
                    break
                time.sleep(.025)
            else:
                self.fail('酒馆角色未就绪')
            # 来客先打开房主的信息窗口，保持窗口不动，检查新穿上的上衣是否出现。
            for point in ([116 - INSET, 270], [146 - INSET, 300]):
                for down in (True, False):
                    tick(1, click=point, down=down, inspect_waiting=True)
            for _ in range(90):
                controls = tick(1, inspect_waiting=True)['controls']
                if 'another:equipment:9' in controls:
                    break
                time.sleep(.025)
            else:
                self.fail('未打开房主的装备窗口')
            self.assertNotIn('another:equipment:11', controls)
            for key, field in [('Digit1','weapon'), ('Digit2','defense')]:
                tick(0, keys={key:True})
                tick(0, keys={key:False})
                for _ in range(90):
                    mine, peer = host(0), host(1)
                    if mine[field] != original[field] and peer == mine:
                        break
                    time.sleep(.025)
                else:
                    self.fail((field, original, mine, peer))
            self.assertIn('another:equipment:11', tick(1, inspect_waiting=True)['controls'])
        self.play_clients(False, waiting=check, levels=(60,60),
                          items=[(3,9,27000,11,0),(0,3,27300,12,0),(0,4,10000,8,0)])

    def test_equipment_before_join(self):
        """房主已在酒馆，来客在大厅换同类光剑。进房、开战和战中换回都使用实际穿戴。"""
        from test_skill_quickslot import key

        def prepare(db):
            """在登录前给来客设置剑圣成长和原先光剑的强化等级。"""
            db.execute('UPDATE characters SET grow_type=17 WHERE slot_index=1')
            db.execute('UPDATE character_items SET attribute=31 WHERE item_id=28284')

        def sword(worn):
            """同时核对武器类型、绘制模板和外观中的强化字节。"""
            row = next(e for e in worn['appearance'] if e['slot'] == 9)
            return worn['weapon'], row['item'], row['attribute']

        def waiting(tick):
            """开战前分别核对房主和来客看到的第一号席位。"""
            for _ in range(90):
                views = [tick(i, inspect_waiting=True)['town']['waiting'] for i in (0, 1)]
                if all(len(v) == 2 for v in views):
                    break
                time.sleep(.025)
            with self.subTest(phase='酒馆'):
                for view in views:
                    self.assertEqual(len(view), 2)
                    guest = next(f for f in view.values() if f['seat'] == 1)
                    self.assertEqual(sword(guest['worn']), (5, 28255, 0))

        def received(remote):
            """区分收包后的穿戴详情与实际绘制的武器。"""
            return next(e['id'] for e in remote['equipment'] if e['slot'] == 9)

        def fight(tick, host, guest):
            """先核对开场快照，再等两端确认同一武器栏的来回切换。"""
            for n, expected in enumerate([(5, 28255, 0), (5, 28284, 31 << 1), (5, 28255, 0)]):
                if n:
                    delay = guest['equipment_cool_times'].get('9', [0])[0]
                    for i in (0, 1):
                        tick(i, ms=delay)
                    tick(1, keys={'Digit1': True})
                    tick(1, keys={'Digit1': False})
                    for _ in range(90):
                        host, guest = tick(0), tick(1)
                        remote = host['others'][0]
                        if received(remote) == expected[1] and sword(guest['worn']) == sword(remote['worn']) == expected:
                            break
                        time.sleep(.025)
                remote = host['others'][0]
                with self.subTest(switches=n):
                    self.assertEqual(received(remote), expected[1])
                    self.assertEqual(sword(guest['worn']), expected)
                    self.assertEqual(sword(remote['worn']), expected)

        self.play_clients(False, 2, 0, skills=(33, 37), reverse=True, prepare=prepare,
                          items=[(3,9,28284,27,1), (0,3,28255,35,1)],
                          before_join=[key('Digit1', True), key('Digit1', False), dict(type='wait_server')],
                          waiting=waiting, exercise=fight)

    def test_equipment_jobs(self):
        """六职业双向换武器，双方合计覆盖普通穿戴 9…18，比较活动角色而非只检查本机回执。"""
        weapons = [(27000,27300), (29300,29900), (31600,31900),
                   (33000,33600), (35300,35600), (31900,31600)]
        parts = [{10:26001, 11:10000, 12:14000, 13:12000, 14:18000},
                 {15:16000, 16:20000, 17:22000, 18:24000}]

        def exercise(tick, first, second):
            """逐件等待两端确认，校验职业武器、攻防和角色外观，同步后再按下一格。"""
            states = [first, second]
            expected = [{9: old} for old, _ in pair]
            for n in range(6):
                key = f'Digit{n+1}'
                for i, rows in enumerate(bags):
                    if n < len(rows):
                        slot, item = rows[n]
                        expected[i][slot] = item
                        tick(i, keys={key: True})
                        tick(i, keys={key: False})
                for _ in range(90):
                    states = [tick(0), tick(1)]
                    received = [{e['slot']: e['id'] for e in s['others'][0]['equipment']}
                                for s in reversed(states)]
                    if received == expected and all(
                            states[i]['worn'] == states[1-i]['others'][0]['worn']
                            for i in range(2)):
                        break
                    time.sleep(.02)
                self.assertEqual(received, expected)
                for i, state in enumerate(states):
                    remote = states[1-i]['others'][0]
                    self.assertEqual(remote['worn'], state['worn'])
                    self.assertEqual(remote['max_hp'], state['max_hp'])
                    self.assertEqual(remote['hp'], state['hp'])
                    self.assertEqual(next(e['item'] for e in remote['worn']['appearance']
                                          if e['slot'] == 9), pair[i][1])
                    self.assertNotEqual(remote['worn']['weapon'], (first, second)[i]['worn']['weapon'])
            for before, after in zip((first, second), states):
                self.assertNotEqual(before['worn']['defense'], after['worn']['defense'])

        for job in (0, 2, 4):
            if job:
                self.tearDown()
                self.setUp()
            pair = weapons[job:job+2]
            bags = [[(9, new), *parts[i].items()] for i, (_, new) in enumerate(pair)]
            items = [(3, 9, old, 11, i) for i, (old, _) in enumerate(pair)]
            items += [(0, n+3, item, 8, i) for i, rows in enumerate(bags)
                      for n, (_, item) in enumerate(rows)]
            with self.subTest(jobs=(job, job+1)):
                self.play_clients(False, job, job+1, levels=(60,60), items=items, exercise=exercise)

    @unittest.skipUnless(os.environ.get('DNF_PVP_JOBS'), '逐职业回放双客户端战斗')
    def test_jobs(self):
        """六个不同职业分别担任一次攻击者和受击者，沿用已实现的普攻和指令技能。"""
        for job in range(6):
            with self.subTest(job=job):
                self.play_clients(False, job, (job+1)%6)
            if job < 5:
                self.tearDown()
                self.setUp()

    def play_clients(self, survival, attacker=0, defender=0, *, skills=(), exercise=None, network=None,
                     guest_fixture=None, waiting=None, host_args=(), reverse=False, host_profile=None, levels=None, invite=False, map_choice=1,
                     items=(), skill_rank=1, host_steps=(), prepare=None, before_join=()):
        """两个独立客户端分别驱动控制端、受击端和战绩数据库。"""
        from test_options import click
        a = self.peer()
        a.roster()
        self.assertEqual(a.create('比武甲',attacker)[0],bytes([1]))
        self.assertEqual(a.create('比武乙',defender)[0],bytes([1]))
        a.close()
        # 反向用例只交换技能和测试刺激的角色，网络席位及房主职责保持原样。
        victim = 0 if reverse else 1
        fighter = '比武乙' if reverse else '比武甲'
        if skills:
            with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                db.execute('UPDATE characters SET level=60')
                for slot, skill in enumerate(skills):
                    db.execute("REPLACE INTO character_skills SELECT character_id,?,? FROM characters WHERE name=?", (skill, skill_rank, fighter))
                    db.execute("REPLACE INTO character_skill_slots SELECT character_id,?,? FROM characters WHERE name=?", (skill, slot, fighter))
        if levels is not None:
            with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                db.executemany("UPDATE characters SET level=? WHERE name=?",zip(levels,('比武甲','比武乙')))
        seed_items(self.root, items)
        if prepare:
            with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                prepare(db)
        clients = []
        logs = []

        def wait(name):
            """等候窗口真正建立。"""
            return dict(type='wait_status', control=name)

        def tick(i, **event):
            """只输入键盘、鼠标和时间，读取实际战斗实例。"""
            client = clients[i]
            if event.pop('next_stream', False):
                self.assertTrue((i == victim and guest_fixture) or (i == 0 and host_steps))
                client.stdin.write('null\n')
            client.stdin.write(json.dumps(dict({'ms':40}, **event))+'\n')
            client.stdin.flush()
            line = client.stdout.readline()
            if guest_fixture and i == victim:
                # libtest 在首次进入脚本前输出测试数量。
                while line and line.strip() in ('', 'running 1 test'):
                    line = client.stdout.readline()
            if not line:
                self.fail((self.root / f'client-{i}.log').read_text('utf8')[-1400:])
            return json.loads(line)

        with ExitStack() as stack:
            if network:
                stack.enter_context(network.connect(self))
            stack.callback(self.close_clients, clients, logs, attacker, defender)
            if network:
                stack.callback(network.closing_clients.set)
            for i in range(2):
                sync = dict(type='wait_server')
                actions = [sync] + ([dict(type='key',key='ArrowRight')] if i else [])
                actions += [dict(type='key',key='Enter'),sync,click('hud:navigation:2'),
                            click('contents:pvp'),wait('game-window:pvp:channel:51'),
                            click('game-window:pvp:channel:51'),wait('pvp:create')]
                if i and invite:
                    actions += [wait('pvp:join:1')]
                elif i:
                    actions += [wait('pvp:join:1'), *before_join, click('pvp:join:1'), click('pvp:accept')]
                    if survival:
                        actions += [wait('pvp:password'),click('pvp:password'),dict(type='text',text='321'),click('pvp:confirm')]
                    actions += [wait('pvp:ready'),click('pvp:ready')]
                else:
                    actions += [click('pvp:create'),click('pvp:title'),dict(type='text',text='比武')]
                    if survival:
                        actions += [click('pvp:password'),dict(type='text',text='321')]
                    actions += [click('pvp:confirm'),wait('pvp:map'),click('pvp:map')]
                    actions += [click('pvp:map-next') for _ in range(map_choice // 4)]
                    actions += [click(f'pvp:choice:{map_choice}'),click('pvp:map-confirm')]
                    if survival:
                        actions += [click('pvp:survival')]
                actions += [dict(type='stream_inputs')]
                if not i:
                    # 在指定战斗帧之间走普通回放的按键和输入法提交，再恢复逐帧观察。
                    for step in host_steps:
                        actions.extend([*step, dict(type='stream_inputs')])
                if i == victim and guest_fixture:
                    for command in guest_fixture[1]:
                        actions.extend([command, dict(type='stream_inputs')])
                if not i and host_profile is None:
                    record_shot = shot('winner-record')
                    if 'screenshot' in record_shot:
                        record_shot['screenshot'] = str(Path(record_shot['screenshot']).with_name(
                            f'winner-record-{attacker}-{defender}-{int(survival)}.png'))
                    actions += [dict(type='key', key='M'), record_shot, dict(type='key', key='M')]
                    progress = shot(f'first-win-{attacker}-{defender}-{int(survival)}')
                    actions += [click('hud:level-toggle'), dict(type='pointer', x=320, y=475), progress,
                                click('hud:level-toggle')]
                    actions += [dict(type='physical_key_state',key='KeyI',down=b) for b in [True,False]]
                    actions += [click('inventory:kind:1')]
                path = self.root / f'client-{i}.json'
                path.write_text(json.dumps(actions),encoding='utf8')
                logs.append((self.root/f'client-{i}.log').open('w',encoding='utf8'))
                args = ['--characters','--account','test','--server','%s:%d'%self.address,
                        '--events',str(path),'--inspect']
                if not i:
                    args.extend(host_args)
                env = dict(os.environ,DNF_PASSWORD=chars.FIXTURE_PASSWORD,DNF_CONFIG_DIR=str(self.root))
                if not i and host_profile is not None:
                    args[args.index('--inspect')] = '--window-smoke'
                    env.update(DNF_FRAME_PROFILE=str(host_profile), DNF_FRAME_PROFILE_FRAMES='3',
                               DNF_FRAME_PROFILE_PNG=str(host_profile.with_suffix('.png')))
                command = [str(chars.CLIENT), *args]
                if i == victim and guest_fixture:
                    env['DNF_STATUS_TEST_ARGS'] = json.dumps(args)
                    command = [guest_fixture[0], '--nocapture', '--exact', 'characters::status_test::replay']
                clients.append(subprocess.Popen(command,cwd=chars.ROOT,
                    stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=logs[i],text=True,encoding='utf8',
                    env=env))
                self.assertIsNone(tick(i))
            if invite:
                # 来客看到 41 时，房主的网络线程可能还没有接收来客的 USERINFO 0。
                for _ in range(90):
                    if tick(0, inspect_waiting=True)['known_players'] == 2:
                        break
                    time.sleep(.025)
                else:
                    self.fail('房主未收到来客身份')
            if waiting:
                waiting(tick)
                if not exercise:
                    return
            if not exercise and not survival and attacker==defender==0:
                # 房内两端都实际载入同一席位的职业角色后，再从远端核对跳跃高度。
                for _ in range(55):
                    host=tick(0,inspect_waiting=True)
                    guest=tick(1,inspect_waiting=True)
                    if all(len(s['town'].get('waiting',{}))==2 for s in [host,guest]):
                        break
                    time.sleep(.02)
                self.assertEqual(len(guest['town']['waiting']),2)
                self.assertEqual(len(host['town']['waiting']),2)
                self.assertEqual(host['stage'],['RM_PVP'])
                heights=[[],[]]
                for n in range(40):
                    for i in range(2):
                        state=tick(i,inspect_waiting=True,keys={'KeyC':10<=n<=13} if i==0 else {})
                        fighter=next(f for f in state['town']['waiting'].values() if f['seat']==0)
                        heights[i].append(fighter['position'][2])
                    time.sleep(.015)
                self.assertTrue(all(max(h)>0 for h in heights),heights)
            for n in range(160):
                first = tick(0, **(dict(click=[510 + INSET, 400 + SHIFT]) if n%15==5 else {}))
                second = tick(1)
                if first and second:
                    break
                time.sleep(.04)
            self.assertTrue(first and second)
            self.assertEqual(first['map_index'],[50000,50025,50035,50036,50018,50019,50037,50038,50039,50040][map_choice])
            self.assertEqual(second['map_index'],first['map_index'])
            original = second['hp']
            synchronized = False
            revived = False
            prefix = 'survival-' if survival else (f'job-{attacker}-' if attacker != defender else '')
            folder = os.environ.get('DNF_PVP_SCREENSHOTS')
            initial_time = first['pvp']['remaining_ms']
            spawn = first['position'][:2]
            cues = []
            cover = []
            for _ in range((1700+4640)//40+2):
                pvp = first['pvp']
                age = pvp['opening_ms']
                self.assertEqual(pvp['playing'], age >= 4640, pvp)
                self.assertEqual(pvp['remaining_ms'],initial_time-max(0,age-4640),pvp)
                self.assertEqual(first['screen_fade'],pvp['fade'])
                cover.append(pvp['fade'])
                if age>=0:
                    self.assertEqual(cover[-1],0)
                if pvp['playing']:
                    self.assertIsNone(pvp['frame'])
                    break
                for duration,remaining in pvp['initial_cool_times'].values():
                    self.assertGreater(duration,0)
                    self.assertEqual(remaining,0)
                self.assertEqual(first['position'][:2],spawn)
                event = {}
                if pvp['voices'] > len(cues):
                    cues.append(pvp['frame'])
                    if folder:
                        event['screenshot'] = str(Path(folder)/(prefix+f"count-{pvp['frame']}.png"))
                first = tick(0,keys={} if exercise else {'ArrowRight':True,'KeyX':True},**event)
                second = tick(1)
            self.assertTrue(first['pvp']['playing'])
            self.assertEqual(cues,[3,7,11,15])
            self.assertGreaterEqual(max(cover),245)
            if folder:
                first = tick(0,screenshot=str(Path(folder)/(prefix+'duel.png')))
                second = tick(1)
            if survival:
                self.assertEqual(first['pvp']['panel'],[614,2])
                for target in (444,614):
                    first = tick(0,keys={'End':True})
                    second = tick(1)
                    for _ in range(3):
                        first=tick(0,keys={'End':False})
                        second=tick(1)
                    self.assertEqual(first['pvp']['panel'][0],target)
                    if target==444 and folder:
                        first=tick(0,screenshot=str(Path(folder)/(prefix+'info.png')))
                        second=tick(1)
            if exercise:
                exercise(tick, first, second)
                if host_profile is not None:
                    # 解除离屏逐帧输入，由隐藏的真实窗口绘制并提交当前这场比赛。
                    clients[0].stdin.write('null\n')
                    clients[0].stdin.flush()
                    self.assertEqual(clients[0].wait(timeout=35), 0,
                                     (self.root / 'client-0.log').read_text('utf8')[-1000:])
                return
            # 用脚本中的普通战时限做回放上限，避免慢速武器尚未分胜负就提前结束。
            for n in range(180_000 // 40):
                x,y,_=first['position']
                tx,ty,_=second['position']
                keys = dict.fromkeys(['ArrowUp','ArrowDown','ArrowRight','ArrowLeft','KeyX','KeyZ'],False)
                if abs(ty-y)>10:
                    keys['ArrowDown' if ty>y else 'ArrowUp']=True
                if abs(tx-x)>43:
                    keys['ArrowRight' if tx>x else 'ArrowLeft']=True
                elif abs(ty-y)<=10:
                    keys['KeyX']=n%6<3
                    keys['KeyZ']=n%30==0
                first=tick(0,keys=keys)
                second=tick(1)
                if second['hp']<original and first['others'][0]['hp']==second['hp']:
                    synchronized = True
                if second['hp']==0:
                    if not survival or revived:
                        break
                    digits = []
                    for _ in range(250):
                        first = tick(0, keys=dict.fromkeys(keys,False))
                        digit = second['pvp']['revival']
                        event = {}
                        if digit and digit not in digits:
                            digits.append(digit)
                            if folder:
                                event['screenshot'] = str(Path(folder)/(prefix+f"revive-{digit}.png"))
                        second = tick(1,**event)
                        if second['hp'] == original and first['others'][0]['hp'] == original:
                            revived = True
                            break
                        time.sleep(.02)
                    self.assertEqual(digits,[3,2,1])
                    self.assertEqual(first['pvp']['kills'][0],1)
                    self.assertEqual(second['pvp']['kills'][0],1)
                    self.assertTrue(revived, (original,second['hp'],first['others'][0]['hp'],second['position']))
                time.sleep(.008)
            self.assertLess(second['hp'],original,(first['position'],second['position'],first['others'][0]['position']))
            self.assertTrue(synchronized)
            self.assertEqual(revived,survival)
            self.assertEqual(second['hp'],0)
            captured = []
            result_positions=[]
            strike = 'common/commoneffect/animation/laststrikeforkillboss.ani'
            timing = [{}, {}]
            rendered = [False, False]
            for _ in range(140):
                event = {}
                state=first['pvp']
                for side, point in enumerate((first, second)):
                    ms = point['battle']['finale_ms']
                    layers = [x for x in point['pvp']['hit_layers'] if x['path'] == strike]
                    if survival:
                        # 此处为个人生存战，最后一条命结束也不进入 56BF90 分队分支。
                        self.assertEqual((ms, layers), (0, []))
                        continue
                    self.assertLessEqual(len(layers), 1)
                    if layers:
                        rendered[side] = True
                        self.assertFalse(layers[0]['mirrored'])
                        if not side and folder and 400 <= ms < 600:
                            event['screenshot'] = str(Path(folder)/(prefix+'final-strike.png'))
                    if 0 < ms < 2100:
                        timing[side][ms] = point['pvp']['battle_ms']
                    if ms > 6000:
                        self.assertFalse(layers)
                if state['finished']:
                    age=state['result_ms']
                    if age>=3000:
                        event['keys']={'ArrowRight':age<5500,'ArrowLeft':5500<=age<8200,'KeyX':False,'KeyZ':False,'ArrowUp':False,'ArrowDown':False}
                        result_positions.append(first['position'][0])
                    label = ('banner' if 2750<=age<3050 else 'result' if 5250<=age<9250
                             else 'reward' if 10250<=age<14250 else None)
                    if label and label not in captured:
                        captured.append(label)
                        event['inspect_hud'] = True
                        if folder:
                            event['screenshot']=str(Path(folder)/(prefix+label+'.png'))
                first=tick(0,ms=200,**event)
                if event.get('inspect_hud'):
                    self.assertEqual(first['navigation'], [[f'hud:navigation:{i}', True] for i in range(5)])
                second=tick(1,ms=200)
                if 'reward' in captured:
                    break
                time.sleep(.008)
            if not survival:
                self.assertEqual(rendered, [True, True])
                for samples in timing:
                    self.assertGreaterEqual(len(samples), 8, samples)
                    first_ms, last_ms = min(samples), max(samples)
                    self.assertEqual(samples[last_ms] - samples[first_ms],
                                     last_ms // 20 - first_ms // 20)
            self.assertEqual(captured,['banner','result','reward'])
            self.assertGreater(len(set(result_positions)),3,result_positions)
            self.assertEqual(second['hp'],0)
            # 不点击任何按钮。等待双方各自走完结果窗口并发出 60。
            for _ in range(40):
                if first['pvp']['result_ms']>=15500:
                    break
                first=tick(0,ms=200)
                second=tick(1,ms=200)
                self.assertIsNotNone(first)
            self.assertGreaterEqual(first['pvp']['result_ms'],15500)
            self.assertGreater(first['screen_fade'],0)
            for n in range(140):
                first = tick(0)
                second = tick(1)
                if first is None and second is None:
                    break
                time.sleep(.016)
            self.assertIsNone(first)
            self.assertIsNone(second)
            if folder:
                tick(0, screenshot=str(Path(folder)/(prefix+'returned.png')))
            if not survival and attacker==defender==0:
                # 9B44E0 以玩家编号为弹窗对象。先点取消，第二次确认后检查双方收到的 41。
                confirm=tick(0,inspect_waiting=True,click=[394 + INSET, room_row(171)],**({'screenshot':str(Path(folder)/'kick.png')} if folder else {}))
                self.assertIn('pvp:cancel',confirm['controls'])
                self.assertEqual(len(confirm['town']['waiting']),2)
                cancel=tick(0,inspect_waiting=True,click=[362,267])
                self.assertNotIn('pvp:cancel',cancel['controls'])
                self.assertIn('pvp:kick:1',cancel['controls'])
                tick(0,click=[394 + INSET, room_row(171)])
                tick(0,click=[288,267])
                for _ in range(60):
                    a=tick(0,inspect_waiting=True)
                    b=tick(1,inspect_waiting=True)
                    if 'pvp:create' in b['controls'] and 'pvp:kick:1' not in a['controls']:
                        break
                    time.sleep(.02)
                self.assertIn('pvp:create',b['controls'])
                self.assertEqual(len(a['town']['waiting']),1)
            # 用窗口同一条物理按键路径验证结算后交还焦点，且回到有对手的原房间。
            client = clients[0]
            client.stdin.write('null\n')
            client.stdin.flush()
            report = json.load(client.stdout)
            self.assertEqual(report['town']['map_path'],'map/hendonmyre/hendon_pub_pvp.map')
            self.assertEqual({actor['shadow_type'] for actor in report['town']['waiting'].values()}, {'Mirror'})
            # 本人未重新选角，结算通知 48 必须直接更新 M 窗口。
            point = report['checkpoints']['winner-record']
            self.assertEqual(point['game_ui']['data']['pvp_record'],
                             dict(wins=1, losses=0, experience=1000, lower=0, upper=2000, grade=0, rank=0))
            states = dict(zip(point['control_names'], point['ui']['states']))
            self.assertFalse(point['game_ui']['hud']['duel_level'])
            first_win = report['checkpoints'][f'first-win-{attacker}-{defender}-{int(survival)}']
            self.assertEqual(first_win['game_ui']['hud']['experience'], dict(current=1000,maximum=2000))
            self.assertEqual(first_win['ui']['help']['text'], '决斗经验值 : 1000/2000 (50.00%)')
            self.assertEqual(states['personal:duel-counts']['text'], '1胜 0败')
            self.assertEqual(states['personal:duel-rate']['text'], '(100.00%)')
            self.assertIn('inventory:kind:1',report['control_names'])
            self.assertIn('pvp:map',report['control_names'])
            with closing(mysql_database.Session(self.root/'characters.json')) as db:
                self.assertEqual(db.execute('SELECT sum(wins),sum(losses) FROM pvp_record').fetchone(),(1,1))

    def close_clients(self, clients, logs, attacker, defender):
        """同时结束两个离屏客户端并回收子进程，保留对非法通知的检查。"""
        for client in clients:
            if client.poll() is None:
                client.kill()
        for client in clients:
            client.wait(timeout=10)
            client.stdin.close()
            client.stdout.close()
        for i,log in enumerate(logs):
            log.close()
            message=(self.root/f'client-{i}.log').read_text('utf8')
            if message:
                print(f"{attacker} vs {defender} client {i}", message[-1000:],flush=True)
            self.assertNotIn('对等角色通知无效', message)

    def test_maps(self):
        """客席首局取胜后由离屏客户端选图开局，连续九局加载、渲染、结算并返回。"""
        self.play_maps()

    def play_maps(self):
        """按桌面宽屏回放频道流程，选图窗跟随右缘，操作框和地图按钮另随底栏上移。"""
        from test_options import click
        maps = [50025,50035,50036,50018,50019,50037,50038,50039,50040]
        # 桌面 854 列，100% HUD 上沿在第 392 行。选图按钮随预览区从 350 行缩到 322 行。
        dx, dy = INSET, SHIFT
        ready = [510 + dx, 400 + dy]
        host, = self.players(1)
        owner = self.peer()
        owner.roster()
        owner.create('选图乙')
        owner.close()
        self.assertEqual(request(host,53,bytes(1)+chars.wire_string('练习')+bytes(4)),bytes([1]))
        sync=dict(type='wait_server')
        actions=[sync,dict(type='key',key='ArrowRight'),dict(type='key',key='Enter'),sync,
                 click('hud:navigation:2'),click('contents:pvp'),
                 dict(type='wait_status',control='game-window:pvp:channel:51'),
                 click('game-window:pvp:channel:51'),dict(type='wait_status',control='pvp:join:1'),
                 click('pvp:join:1'),click('pvp:accept'),dict(type='wait_status',control='pvp:ready'),dict(type='stream_inputs')]
        path=self.root/'maps.json'
        path.write_text(json.dumps(actions),encoding='utf8')
        log=self.root/'maps.log'
        with log.open('w',encoding='utf8') as errors:
            client=subprocess.Popen([str(chars.CLIENT),'--characters','--account','test','--server','%s:%d'%self.address,
                  '--events',str(path),'--inspect'],cwd=chars.ROOT,stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                  stderr=errors,text=True,encoding='utf8',env=dict(os.environ,DNF_PASSWORD=chars.FIXTURE_PASSWORD,
                  DNF_CONFIG_DIR=str(self.root)))
            def tick(**event):
                """公开回放入口只传时间、点击坐标和离屏帧保存路径。"""
                client.stdin.write(json.dumps(dict({'ms':30},**event))+'\n')
                client.stdin.flush()
                line=client.stdout.readline()
                if not line:
                    self.fail(log.read_text('utf8')[-1400:])
                return json.loads(line)
            def waiting(**expected):
                """等到回房、换模式、选图与准备通知实际完成，再操作已交接的控件。"""
                for _ in range(100):
                    view = tick(inspect_waiting=True)
                    if all(view.get(k)==v for k,v in expected.items()):
                        return view
                    time.sleep(.02)
                self.fail((expected,view['room_host'],view['room_mode'],view['room_map']))
            try:
                self.assertIsNone(tick())
                for i,expected in enumerate(maps,1):
                    mode = (i - 1) % 5
                    if i == 1:
                        self.assertEqual(request(host,57,bytes([mode])),bytes([1]))
                        self.assertEqual(request(host,62,struct.pack('<H',i)),bytes([1]))
                        waiting(room_host=0,room_mode=mode,room_map=i)
                        tick(click=ready)
                        for _ in range(16):
                            if until(host,0,44)==bytes([1,1]):
                                break
                        self.assertEqual(request(host,209),bytes([1]))
                    else:
                        self.assertIn('pvp:map',waiting(room_host=1)['controls'])
                        tick(click=[[448,502,556,394,609][mode] + dx, 371 + dy])
                        waiting(room_mode=mode)
                        tick(click=[502 + dx, room_row(124)])
                        if i%4==0:
                            tick(click=[528 + dx, 314])
                        tick(click=[429 + 116*(i%2) + dx, 166 + 90*((i%4)//2)])
                        tick(click=[580 + dx, 321])
                        waiting(room_map=i)
                        self.assertEqual(request(host,56,bytes([1])),bytes([1]))
                        for _ in range(100):
                            if 'pvp:ready' in tick(inspect_waiting=True)['controls']:
                                break
                            time.sleep(.02)
                        tick(click=ready)
                    for _ in range(100):
                        time.sleep(.016)
                        state=tick()
                        if state:
                            break
                    self.assertEqual(state['map_index'],expected)
                    for _ in range(40):
                        state = tick(ms=200)
                        if state['pvp']['playing']:
                            break
                    self.assertTrue(state['pvp']['playing'],state['pvp'])
                    capture = Path(os.environ.get('DNF_PVP_SCREENSHOTS',self.root))
                    tick(screenshot=str(capture/f'{expected}.png'))
                    # 逐图使用同一角色双击跑步，按通知中的 MAP 编号和实际 MAP 阴影断言。
                    for held in [True, True, False, False, True, True, True, False, False, False]:
                        tick(ms=40, keys={'ArrowRight': held})
                    audio = tick(ms=40, inspect_steps=True)['steps']
                    played = [c['Play']['tag'] for c in audio if 'Play' in c]
                    walk, run = {50019: ('R_WALK_SNOW_LOOP', 'R_RUN_SNOW_LOOP'),
                                 50036: ('G_WALK_FLOOR_LOOP', 'G_RUN_FLOOR_LOOP')}.get(
                                     expected, ('WALK_SOIL_LOOP', 'RUN_SOIL_LOOP'))
                    self.assertIn(walk, played, (expected, audio))
                    self.assertEqual(played.count(run), 1, (expected, audio))
                    last = next(i for i,c in enumerate(audio) if c.get('Play',{}).get('tag') == run)
                    self.assertIn({'Stop': audio[last]['Play']['group']}, audio[last+1:])
                    self.assertEqual(request(host,58,bytes([255,255])),bytes([1]))
                    if mode in (3,4):
                        self.assertEqual(until(host,0,132)[0],0)
                        for _ in range(6):
                            tick()
                            time.sleep(.012)
                        self.assertEqual(request(host,58,bytes([255,255])),bytes([1]))
                    until(host,0,47)
                    time.sleep(.08)
                    for _ in range(30):
                        state = tick(ms=100)
                        if state['pvp']['result_ms']>=2750:
                            break
                    self.assertTrue(state['pvp']['finished'])
                    tick(screenshot=str(capture/f'banner-{expected}.png'))
                    tick(ms=2600,screenshot=str(capture/f'result-{expected}.png'))
                    tick(ms=5300,screenshot=str(capture/f'reward-{expected}.png'))
                    self.assertEqual(request(host,60),bytes([1]))
                    # 另一席确认后仍需走完本机的个人结果与换场遮罩，再共同回房。
                    time.sleep(.08)
                    state=tick(ms=100)
                    self.assertTrue(state['pvp']['finished'])
                    self.assertLess(state['pvp']['result_ms'],15500)
                    for _ in range(100):
                        time.sleep(.016)
                        if tick(ms=200) is None:
                            break
                    self.assertIsNone(tick())
                self.assertIn('pvp:map', waiting(room_host=1)['controls'])
                tick(click=[395 + dx, 400 + dy])
                self.assertIn('pvp:create', waiting(room_host=None)['controls'])
            finally:
                if client.poll() is None:
                    client.kill()
                client.wait(timeout=10)
                client.stdin.close()
                client.stdout.close()
        return maps

    def test_match(self):
        """带密房、准备撤销、观战、开战、死亡归属、结算去重与退房。"""
        a, b, c = self.players(3)
        self.assertEqual(request(a, 208), bytes([1])+bytes(5))
        name = chars.wire_string('对战')
        self.assertEqual(request(a, 53, bytes(1)+name+bytes([0,0,1])+chars.wire_string('123')+bytes(1)), b'\1')
        listing = until(b, 0, 41)
        self.assertEqual(listing[:2], b'\1\0')
        self.assertNotIn(b'123', listing)
        room = listing[2:4]
        self.assertEqual(request(b, 54, room+b'\0'), b'\0\6')
        for p in [b,c]:
            self.assertEqual(request(p, 54, room+b'\1'+chars.wire_string('123')), b'\1'+bytes(8))
        self.assertEqual(request(c,55,b'\2\3'), b'\1')
        self.assertEqual(request(b,55,b'\0\xfe')[0], 0)
        self.assertEqual(request(a,209)[0], 0)
        self.assertEqual(request(b,56,b'\1'), b'\1')
        for opcode, unchanged in [(62, bytes(2)), (57, bytes([1]))]:
            self.assertEqual(request(a,opcode,unchanged), bytes([1]))
            self.assertEqual(request(b,56,bytes([1])), bytes([0,18]))
        self.assertEqual(request(a,62,b'\3\0'), b'\1')
        self.assertEqual(request(a,209)[0],0)
        self.assertEqual(request(b,56,b'\1'), b'\1')
        self.assertEqual(request(b,209)[0],0)
        self.assertEqual(request(a,209),b'\1')
        for p in (a,b,c):
            self.assertEqual(until(p,0,45), bytes([3,1]))
        self.assertEqual(request(a,59,bytes(32))[0],0)
        self.assertEqual(request(c,58,struct.pack('<H',a.actor))[0],0)
        self.assertEqual(request(b,58,struct.pack('<H',b.actor))[0],0)
        self.assertEqual(request(b,58,struct.pack('<H',a.actor)),b'\1')
        for p, expected in zip([a,b,c],[(1,0),(0,1),(0,0)]):
            self.assertEqual(until(p,0,46),bytes([1,0]))
            self.assertEqual(struct.unpack_from('<II',until(p,0,48)),expected)
            result=until(p,0,47)
            self.assertEqual((result[0],result[10],len(result)),(0,2,11+27*2+9))
            self.assertEqual(struct.unpack_from('<i',result,6)[0],1000 if p is a else 0)
            self.assertEqual(struct.unpack_from('<HHIB',result,len(result)-9),(a.actor,65535,0,0))
        self.assertEqual(request(b,58,b'\xff\xff')[0],0)
        self.assertEqual(request(b,60),bytes([1]))
        self.assertEqual(request(b,60),bytes([1]))
        self.assertEqual(request(a,60),b'\1')
        self.assertEqual(request(a,60),bytes([1]))
        self.assertEqual(request(c,60),bytes([1]))
        self.assertEqual(request(c,60)[0],0)
        self.assertEqual(request(a,55,b'\0\xfe'),b'\1')
        self.assertEqual(request(b,57,b'\0'),b'\1')
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT sum(wins),sum(losses) FROM pvp_record').fetchone(),(1,1))

    def test_relay(self):
        """擂台的候选、替补、胜方留场和末位淘汰都按实际座位验证。"""
        a,b,c,d = self.players(4)
        self.assertEqual(request(a,53,bytes([1,0,0,0,0])),bytes([1]))
        for p in (b,c,d):
            self.assertEqual(request(p,101,bytes(1)),bytes([1]))
        self.assertEqual(request(a,57,bytes([2])),bytes([1]))
        for p in (b,c,d):
            self.assertEqual(request(p,56,bytes([1])),bytes([1]))
        self.assertEqual(request(a,209),bytes([1]))
        self.assertEqual(until(d,0,124),bytes([2,0,0,1,0]))
        self.assertEqual(request(a,122)[0],0)
        for _ in range(2):
            self.assertEqual(request(c,122),bytes([1]))
            self.assertEqual(until(b,0,125),bytes([2]))
        self.assertEqual(request(c,122)[0],0)
        self.assertEqual(request(d,122),bytes([1]))
        self.assertEqual(until(b,0,125),bytes([3]))
        self.assertEqual(request(c,58,bytes([255,255]))[0],0)
        self.assertEqual(request(b,58,struct.pack('<H',a.actor)),bytes([1]))
        self.assertEqual(until(d,0,124),bytes([2,0,0,3,0]))
        self.assertEqual(request(d,58,struct.pack('<H',a.actor)),bytes([1]))
        result = until(c,0,47)
        self.assertEqual((result[0], struct.unpack_from('<i',result,6)[0]), (0,1000))

    def test_relay_volunteers(self):
        """通知 124 也要清除胜方未被选中的报名，下一条 125 重新报名。"""
        a, b, c, d, e, f = self.players(6)
        self.assertEqual(request(a, 53, bytes([1, 0, 0, 0, 0])), bytes([1]))
        for p in (b, c, d, e, f):
            self.assertEqual(request(p, 101, bytes(1)), bytes([1]))
        self.assertEqual(request(a, 57, bytes([2])), bytes([1]))
        for p in (b, c, d, e, f):
            self.assertEqual(request(p, 56, bytes([1])), bytes([1]))
        self.assertEqual(request(a, 209), bytes([1]))
        self.assertEqual(until(d, 0, 124), bytes([2, 0, 0, 1, 0]))
        for p, seat in ((c, 2), (e, 4), (f, 5)):
            self.assertEqual(request(p, 122), bytes([1]))
            self.assertEqual(until(d, 0, 125), bytes([seat]))
        self.assertEqual(request(b, 58, struct.pack('<H', a.actor)), bytes([1]))
        self.assertEqual(until(d, 0, 124), bytes([2, 0, 0, 5, 0]))
        self.assertEqual(request(e, 122), bytes([1]))
        self.assertEqual(until(d, 0, 125), bytes([4]))
        self.assertEqual(request(a, 58, struct.pack('<H', f.actor)), bytes([1]))
        self.assertEqual(until(d, 0, 124), bytes([2, 4, 0, 5, 0]))

    def test_survival(self):
        """个人与团队生存，死亡倒计时不能重复上报，复活种子在两端一致。"""
        a,b=self.players(2)
        self.assertEqual(request(a,53,bytes([1,0,0,0,0])),bytes([1]))
        self.assertEqual(request(b,101,bytes(1)),bytes([1]))
        for mode in (3,4):
            self.assertEqual(request(a,57,bytes([mode])),bytes([1]))
            self.assertEqual(request(b,56,bytes([1])),bytes([1]))
            self.assertEqual(request(a,209),bytes([1]))
            self.assertEqual(request(b,120),bytes([1]))
            self.assertEqual(request(b,58,struct.pack('<H',a.actor)),bytes([1]))
            self.assertEqual(request(b,58,struct.pack('<H',a.actor)),bytes([0,18]))
            self.assertEqual(request(a,58,struct.pack('<H',b.actor)),bytes([0,19]))
            revive=until(a,0,132)
            self.assertEqual((len(revive),revive[0]),(2,1))
            self.assertEqual(until(b,0,132),revive)
            self.assertEqual(request(b,58,struct.pack('<H',a.actor)),bytes([1]))
            result=until(a,0,47)
            self.assertEqual(result[0],0)
            self.assertEqual(struct.unpack_from('<I',result,11+27+23)[0],2)
            self.assertEqual(struct.unpack_from('<Bi',result,5),(mode-3,1000))
            self.assertEqual(struct.unpack_from('<I',result,18)[0],(mode-2)*1000)
            self.assertEqual(request(a,60),bytes([1]))
            self.assertEqual(request(b,60),bytes([1]))

    def test_observer(self):
        """旁观退场不能中断个人战。拒绝跨房身份和未请求的排名报告。"""
        a,b,c=self.players(3)
        self.assertEqual(request(a,53,bytes([1,0,0,0,0])),bytes([1]))
        for p in (b,c):
            self.assertEqual(request(p,101,bytes(1)),bytes([1]))
            self.assertEqual(request(p,56,bytes([1])),bytes([1]))
        self.assertEqual(request(a,209)[0],0)
        self.assertEqual(request(a,57,bytes([0])),bytes([1]))
        self.assertEqual(request(c,55,bytes([2,4])),bytes([1]))
        self.assertEqual(request(b,56,bytes([1])),bytes([1]))
        self.assertEqual(request(a,209),bytes([1]))
        self.assertEqual(request(c,55,bytes([2,254])),bytes([1]))
        self.assertEqual(request(a,61,bytes(66))[0],0)
        self.assertEqual(request(b,58,struct.pack('<H',c.actor))[0],0)
        self.assertEqual(request(b,58,struct.pack('<H',a.actor)),bytes([1]))
        self.assertEqual(until(a,0,47)[0],0)

    @unittest.skipUnless(os.environ.get('DNF_PVP_REAL_TIME'), '按擂台脚本时限等待两分钟')
    def test_timeout(self):
        """不修改时钟。提前、非房主的超时报告无效，到期后比较八席累计量。"""
        a,b = self.players(2, stamina=19)
        self.assertEqual(request(a,53,bytes([1,0,0,0,0])),bytes([1]))
        self.assertEqual(request(b,101,bytes(1)),bytes([1]))
        self.assertEqual(request(a,57,bytes([2])),bytes([1]))
        self.assertEqual(request(b,56,bytes([1])),bytes([1]))
        self.assertEqual(request(a,209),bytes([1]))
        self.assertEqual(until(b,0,124),bytes([2,0,0,1,0]))
        values = struct.pack('<8I', 200, 120, 0, 0, 0, 0, 0, 0)
        self.assertEqual(request(a,59,values)[0],0)
        for step in range(12):
            time.sleep(10)
            for p in (a,b):
                p.send(120)
                while True:
                    kind,op,body=p.receive()
                    self.assertNotIn((kind,op),[(0,4),(0,33)])
                    if (kind,op)==(1,120):
                        self.assertEqual(body,bytes([1]))
                        break
            if step==6:
                # 两人在战斗中均已完成一轮在线恢复，实际虚弱进度不通过通知覆盖比赛属性。
                with closing(mysql_database.Session(self.root/'characters.json')) as db:
                    self.assertEqual(db.execute('SELECT stamina FROM character_progress').fetchall(),[(28,),(28,)])
        self.assertEqual(request(b,59,values)[0],0)
        self.assertEqual(request(a,59,values),bytes([1]))
        result = until(b,0,47)
        self.assertEqual(result[0],1)
        loser = until(a,0,47)
        self.assertEqual(loser[10:],result[10:])
        self.assertEqual(struct.unpack_from('<i',result,6)[0],1000)
        self.assertEqual(struct.unpack_from('<i',loser,6)[0],0)
        self.assertEqual(request(a,59,values)[0],0)
        self.assertEqual(request(a,60),bytes([1]))
        self.assertEqual(request(b,60),bytes([1]))
        self.assertEqual(until(a,0,42)[2:4],bytes([1,1]))
        self.assertEqual(request(a,57,bytes([0]))[0],0)
        self.assertEqual(request(b,57,bytes([0])),bytes([1]))

    @unittest.skipUnless(os.environ.get('DNF_PVP_REAL_TIME'), '按脚本时限等待双方自然结算')
    def test_timeout_clients(self):
        """等房主实际提交 59，双方都存活，检查结算操作与自动返回酒馆。"""
        def wait_for_result(tick, first, second):
            """按真实时间推进开局后的时钟，不发送攻击及死亡。"""
            limit = first['pvp']['remaining_ms']
            start = time.monotonic()
            for elapsed in range(200, limit+4200, 200):
                time.sleep(max(0, start + elapsed/1000 - time.monotonic()))
                first = tick(0, ms=200, keys={'ArrowRight':False, 'KeyX':False})
                second = tick(1, ms=200)
                if first['pvp']['finished'] and second['pvp']['finished']:
                    break
            for state in [first, second]:
                self.assertEqual(state['pvp']['remaining_ms'], 0)
                self.assertTrue(state['pvp']['finished'])
                self.assertGreater(state['hp'], 0)
            positions = [set(), set()]
            for step in range(62):
                for i in range(2):
                    state=tick(i, ms=200, keys={'ArrowRight':step<28, 'ArrowLeft':28<=step<49})
                    if state['pvp']['result_ms']>=3000:
                        positions[i].add(state['position'][0])
                    self.assertGreater(state['hp'], 0)
                    self.assertEqual(state['pvp']['remaining_ms'], 0)
            self.assertTrue(all(len(v)>3 for v in positions), positions)
            for _ in range(75):
                reports = [tick(i, ms=200, inspect_waiting=True) for i in range(2)]
                if all(r and (r.get('town') or {}).get('waiting') for r in reports):
                    break
                time.sleep(.02)
            for report in reports:
                self.assertEqual(report['town']['map_path'],'map/hendonmyre/hendon_pub_pvp.map')
        self.play_clients(False, exercise=wait_for_result)

    def test_equipment_scope(self):
        """同款换耐久、拒绝过期请求及卸下。对手和观察席各收一份，其他房间及大厅不收详情。"""
        from reference_dungeon_exe import DungeonMachine, loading_data
        peers = a,b,c,d,e = self.players(5, items=[
            (3,9,27000,11,0), (0,3,27000,22,0), (1,4,39000,0,0),
            (7,0,63003,0,0), (7,1,63003,0,0)])
        for host in (a,d):
            self.assertEqual(request(host,53,bytes([1,0,0,0,0])), b'\1')
        for guest in (b,c):
            self.assertEqual(request(guest,54,bytes([1,0,0]))[0], 1)
        self.assertEqual(request(c,55,bytes([2,3])), b'\1')
        self.assertEqual(request(b,56,b'\1'), b'\1')
        self.assertEqual(request(a,209), b'\1')
        for peer in peers:
            request(peer,208)
        currency, _ = loading_data(self.root, '决斗甲')
        native = DungeonMachine()

        def move(bag, worn, check, expected, creature_level=None):
            """用连接各自的后续应答界定通知批次，验证 ActorId、完整穿戴行和背包隔离。"""
            body = struct.pack('<BHIIBHII',*bag,1,3,*worn,check)
            self.assertEqual(request(a,19,body)[0], int(expected is not None))
            for peer in peers:
                peer.send(208)
                details, bags = [], []
                while True:
                    kind, op, data = peer.receive()
                    if (kind,op)==(1,208):
                        break
                    if (kind,op)==(0,14):
                        bags.append(data)
                    if (kind,op)==(0,2) and data[0]==1:
                        self.assertEqual(struct.unpack_from('<HH',data,1), (1,a.actor))
                        offset = 13 + struct.unpack_from('<I',data,9)[0]
                        rows = []
                        count = data[offset]
                        offset += 1
                        for _ in range(count):
                            row = struct.unpack_from('<BI5xH',data,offset)
                            rows.append(row)
                            offset += 23
                            if row[0] < 9:
                                offset += 4 + struct.unpack_from('<I',data,offset)[0]
                        if creature_level is not None:
                            self.assertEqual(data[offset+1+2*data[offset]], creature_level)
                        details.append(rows)
                self.assertEqual(len(bags), int(peer is a and expected is not None))
                self.assertEqual(details, [expected] if peer in (a,b,c) and expected is not None else [])

        check = native.inventory(currency, [(9,27000,1,0,11)], [(3,27000,1,0,22)], 7)
        move((0,3,27000),(9,27000),check,[(9,27000,22)])
        check = native.inventory(currency, [(9,27000,1,0,22)], [(3,27000,1,0,11)], 7)
        move((0,3,27300),(9,27000),check,None)
        move((0,9,0),(9,27000),check,[])
        check = native.inventory(currency, [], [(3,27000,1,0,11),(9,27000,1,0,22)], 7)
        move((1,4,39000),(0,0),check,[(0,39000,0)])
        pet = [(0,39000,0),(19,63003,0)]
        move((7,0,63003),(19,0),check,pet)
        move((7,0,0),(19,63003),check,[(0,39000,0)])
        # 同模板的两件宠物只有等级不同，该字段在技能表后面。
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE character_creatures SET level=15,experience=171')
        move((7,1,63003),(19,0),check,pet)
        move((7,0,63003),(19,63003),check,pet,creature_level=15)

    def test_room_chat_scope(self):
        """以通知 12 和后续请求应答为界，检查分房、分队、观察、退房及伪造类型。"""
        peers = a, b, c, d, e = self.players(5)
        for host in (a, d):
            self.assertEqual(request(host,53,bytes([1,0,0,0,0])),bytes([1]))
        for guest in (b,c):
            self.assertEqual(request(guest,54,bytes([1,0,0]))[0],1)

        def say(sender, kind, message, recipients):
            """先等发言端处理完命令，再逐连接收齐应答之前的全部聊天通知。"""
            time.sleep(.13)
            raw = chars.wire_string(message)
            sender.send(17,struct.pack('<BHI',kind,65535,0)+raw)
            for peer in [sender]+[p for p in peers if p is not sender]:
                peer.send(208)
                received = []
                while True:
                    k, op, body = peer.receive()
                    if (k,op)==(1,208):
                        break
                    if (k,op)==(0,12):
                        received.append(body)
                expected = [struct.pack('<BH',kind,sender.actor)+raw] if peer in recipients else []
                self.assertEqual(received,expected,(message,peer.actor))

        say(a,5,'全房间',[a,b,c])
        say(c,11,'同队',[a,c])
        self.assertEqual(request(c,55,bytes([2,3])),bytes([1]))
        say(b,5,'旁观可见',[a,b,c])
        say(a,11,'红队',[a])
        say(c,11,'旁观冒充队员',[])
        say(e,5,'未入座',[])
        self.assertEqual(request(b,55,bytes([1,254])),bytes([1]))
        say(a,5,'离房不可见',[a,c])
        say(b,3,'回城发言',[b])

    def test_rejoin_start(self):
        """54 和 101 都补进人数较少的一方，原房主离房重进后按新席位提交 56。"""
        a,b = self.players(2)
        self.assertEqual(request(a,53,bytes([1,9,0,0,0])),bytes([1]))
        join = bytes([1,0,0])
        for opcode, body in [(54,join),(101,bytes(1)),(54,join)]:
            self.assertEqual(request(b,opcode,body)[0],1)
            seats = until(b,0,43)
            self.assertEqual(seats[5:10:4],bytes([1,2]))
            self.assertEqual(request(a,55,bytes([1,1]))[0],0)
            self.assertEqual(request(b,56,bytes([1])),bytes([1]))
            self.assertEqual(request(b,55,bytes([1,254])),bytes([1]))
            self.assertEqual(request(a,56,bytes([1]))[0],0)
        self.assertEqual(request(b,54,join)[0],1)
        self.assertEqual(request(a,55,bytes([0,254])),bytes([1]))
        self.assertEqual(request(a,54,join)[0],1)
        self.assertEqual(request(a,55,bytes([0,2])),bytes([1]))
        self.assertEqual(request(a,56,bytes([1])),bytes([1]))
        self.assertEqual(request(a,56,bytes([1])),bytes([0,18]))
        for opcode, body in [(56,bytes([1])),(209,b'')]:
            self.assertEqual(request(b,opcode,body),bytes([0,14]))
        self.assertEqual(request(a,55,bytes([0,1])),bytes([1]))
        self.assertEqual(request(b,56,bytes([1])),bytes([0,22]))
        self.assertEqual(request(a,56,bytes([1])),bytes([1]))
        self.assertEqual(request(b,56,bytes([1])),bytes([1]))
        self.assertEqual(until(a,0,45),bytes([9,1]))

    def test_slots(self):
        """关闭再打开、快速加入、八席上限、房主断开与高位座位。"""
        players=self.players(9)
        a=players[0]
        self.assertEqual(request(a,53,bytes([1,0,0,0,0])),b'\1')
        self.assertEqual(request(a,55,b'\7\xfe'),b'\1')
        for p in players[1:7]:
            self.assertEqual(request(p,101,b'\0'),b'\1')
        self.assertEqual(request(players[7],101,b'\0')[0],0)
        self.assertEqual(request(a,55,b'\7\xff'),b'\1')
        self.assertEqual(request(players[7],101,b'\0'),b'\1')
        self.assertEqual(request(players[8],101,b'\0')[0],0)
        self.assertEqual(request(players[7],55,b'\7\3'),b'\1')
        self.assertEqual(request(a,55,b'\x08\xff')[0],0)
        a.close()
        for _ in range(32):
            body=until(players[1],0,42)
            if body[3]==1:
                break
        self.assertEqual(body[3],1)
        self.assertEqual(request(players[1],62,b'\1\0'),b'\1')


if __name__=='__main__':
    unittest.main()
