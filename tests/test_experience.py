"""以独立协议、隔离 MySQL 和正式离屏客户端验证升级、SP、经验条和频道推送。"""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import json
import os
import mysql_database
import struct
import subprocess
import time
import unittest
from unittest.mock import patch

import test_system_messages as system
import test_party as parties
import test_town_presence as town
from reference_attribute_growth_exe import OriginalAttributeGrowth
from reference_pvf import Archive
from test_chatting import ENTER, lines
from test_characters import ROOT
from viewport import UI_WIDTH

# 与建角用例 test_initial_win_points 一致，使用经验书和升级都应保留初始胜点。
INITIAL_WIN_POINTS = 10_000


class Experience(unittest.TestCase):
    """每项独占服务端控制台，使用实际 Citris PVF 和技能点配置。"""
    setUp = system.SystemMessages.setUp
    tearDown = system.SystemMessages.tearDown
    start = system.SystemMessages.start
    stop = system.SystemMessages.stop
    peer = system.SystemMessages.peer
    player = system.SystemMessages.player
    select = system.SystemMessages.select
    ui = system.SystemMessages.ui
    console = system.SystemMessages.console
    cross = town.TownPresence.cross
    gate = parties.PartyTests.gate
    command = parties.PartyTests.command
    read = parties.PartyTests.read
    invite = parties.PartyTests.invite
    update = parties.PartyTests.update

    def wait_screen(self, path, task):
        """仅在离屏回放实际到达检查点后提交下一轮命令。"""
        deadline = time.monotonic() + float(os.environ.get('DNF_TEST_UI_TIMEOUT', '25'))
        while not path.exists() and not task.done() and time.monotonic() < deadline:
            time.sleep(.02)
        if task.done():
            task.result()
        self.assertTrue(path.exists())

    def grant(self, name, amount, total, level, points, gain, added):
        """按实际结算结果检查封顶、跨级和点数增量。"""
        print(f'exp {name} {amount}', file=self.process.stdin, flush=True)
        self.assertEqual(self.responses.get(timeout=5),
                         f'gained={gain} experience={total} level={level} sp_gained={added} sp={points} queued=true')

    def progress(self, peer, level, total, points, upgraded=False, recovered=False):
        """不跳过额外包。37 在前，升级才有本人身份和完整属性。"""
        self.assertEqual(peer.receive(), (0, 37, struct.pack('<BIIIHII', level, total, 0, 0, points, INITIAL_WIN_POINTS, 0)))
        if recovered:
            self.assertEqual(peer.receive(), (0, 4, bytes([100])))
        if upgraded:
            identity = bytearray(peer.identity)
            identity[11 + struct.unpack_from('<I', identity, 5)[0]] = level
            peer.identity = bytes(identity)
            self.assertEqual(peer.receive(), (0, 2, peer.identity))
            kind, op, body = peer.receive()
            self.assertEqual((kind, op, body[:13]), (0, 2, struct.pack('<BHHII', 1, 1, peer.actor, total, 83)))
            self.assertEqual(body[95], 100)

    def test_online(self):
        """跨街道和同街道的观察者仅收身份与状态，后来者也拿到新身份。"""
        a, b, c = [self.player('经验' + suffix) for suffix in '甲乙丙']
        street = town.position(474, 326, 2)
        aa = self.cross(a, street, 0, 785, 158)
        bb = self.cross(b, street, 0, 785, 158, [(a, aa)])
        self.grant('经验甲', 999, 999, 1, 0, 999, 0)
        self.progress(a, 1, 999, 0)
        self.grant('经验甲', 1, 1000, 2, 30, 1, 30)
        self.progress(a, 2, 1000, 30, True)
        for other in (b, c):
            self.assertEqual(other.receive(), (0, 2, a.identity))
            self.assertEqual(other.receive(), (0, 3, a.activity))
        self.cross(c, street, 0, 785, 158, [(a, aa), (b, bb)])
        self.grant('经验甲', 1653, 2653, 3, 61, 1653, 31)
        self.progress(a, 3, 2653, 61, True)
        self.grant('经验乙', 2653, 2653, 3, 61, 2653, 61)
        self.assertEqual(b.receive(), (0, 2, a.identity))
        self.assertEqual(b.receive(), (0, 3, a.activity))
        self.progress(b, 3, 2653, 61, True)

    def test_all_thresholds(self):
        """逐级核对原表，距升级差一点经验时不发 SP，达到阈值才整笔发放。"""
        thresholds = Archive.open(ROOT/'dnf-client/Script.pvf').read('character/exptable.tbl').split()
        rows = (ROOT/'config/sp_table.etc').read_text('utf8').splitlines()
        points = dict(tuple(map(int, line.split())) for line in rows if line[:1].isdigit())
        peer = self.player('逐级甲')
        total = balance = 0
        for level in range(2, 61):
            end = int(thresholds[level-2])
            gain = end - 1 - total
            self.grant('逐级甲', gain, end-1, level-1, balance, gain, 0)
            self.progress(peer, level-1, end-1, balance)
            total, balance = end, balance + points[level]
            self.grant('逐级甲', 1, total, level, balance, 1, points[level])
            self.progress(peer, level, total, balance, True)
        self.assertEqual((total, balance), (211790101, 3481))

    def test_cap_and_relogin(self):
        """一次跨到满级，只给 3481 点；再次获得经验以及重进都不多给。"""
        peer = self.player('满级甲')
        self.grant('满级甲', 2**32-1, 211790101, 60, 3481, 211790101, 3481)
        self.progress(peer, 60, 211790101, 3481, True)
        self.grant('满级甲', 1, 211790101, 60, 3481, 0, 0)
        peer.send(7)
        self.assertEqual(peer.receive(), (1, 7, b'\1\0'))
        self.console('exp 满级甲 1', '角色不在线')
        self.assertEqual(peer.roster()[0]['level'], 60)
        peer.send(4, b'\0')
        self.assertEqual(peer.receive()[:2], (1, 4))
        sync = peer.read_player_sync()
        self.assertEqual(sync[5][1], struct.pack('<BIIIHII', 60, 211790101, 0, 0, 3481, INITIAL_WIN_POINTS, 0))
        self.assertEqual(struct.unpack_from('<H', sync[7][1])[0], 3481)

    def test_reconcile_and_rollback(self):
        """选角补齐漏升等级；用余额上溢验证事务回滚和连接可继续使用。"""
        peer = self.player('校正甲')
        peer.send(7)
        self.assertEqual(peer.receive(), (1, 7, b'\1\0'))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            with db:
                db.execute('UPDATE character_progress SET experience=2653,skill_points=9')
            peer.roster()
            self.select(peer, 0)
            check = 'SELECT level,experience,skill_points,stamina FROM characters JOIN character_progress USING(character_id)'
            self.assertEqual(db.execute(check).fetchone(), (3, 2653, 70, 100))
            with db:
                db.execute('UPDATE character_progress SET skill_points=65535,stamina=10')
            self.console('exp 校正甲 2890', 'SP overflow')
            self.console('exp 校正甲 -1', '经验增量无效')
            self.assertEqual(db.execute(check).fetchone(), (3, 2653, 65535, 10))
            with db:
                db.execute('UPDATE character_progress SET skill_points=7')
            self.grant('校正甲', 2890, 5543, 4, 39, 2890, 32)
            self.progress(peer, 4, 5543, 39, True, True)
            self.assertEqual(db.execute(check).fetchone(), (4, 5543, 39, 100))

    def test_reconcile_after_level_restore(self):
        """管理员单独恢复等级后，已有的升级记录仍阻止相同等级再次发点。"""
        peer = self.player('恢复甲')
        self.grant('恢复甲', 2653, 2653, 3, 61, 2653, 61)
        self.progress(peer, 3, 2653, 61, True)
        peer.send(7)
        self.assertEqual(peer.receive(), (1, 7, b'\1\0'))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            with db:
                db.execute('UPDATE characters SET level=1')
                db.execute('UPDATE character_progress SET skill_points=7')
            peer.roster()
            self.select(peer, 0)
            self.assertEqual(db.execute('SELECT skill_points FROM character_progress').fetchone(), (7,))
        self.grant('恢复甲', 2890, 5543, 4, 39, 2890, 32)
        self.progress(peer, 4, 5543, 39, True)

    def test_sp_restart(self):
        """重启后保留已消费 SP 和发放等级，不追发已达等级的奖励。"""
        peer = self.player('旧库甲')
        self.grant('旧库甲', 1000, 1000, 2, 30, 1000, 30)
        self.progress(peer, 2, 1000, 30, True)
        peer.close()
        self.stop()
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            with db:
                db.execute('UPDATE character_progress SET skill_points=6')
            self.start()
            self.assertEqual(db.execute('SELECT sp_awarded_level,skill_points FROM character_progress').fetchone(), (2, 6))

    def test_party_selection(self):
        """普通经验保留到选图详情，选图和加载中的队员均不能再结算。"""
        a, b = [self.player('选图' + name) for name in '甲乙']
        self.invite(a, b)
        self.update((a, b), 0, bytes([0, 4]) + parties.seats(0, a, b))
        self.grant('选图乙', 500, 500, 1, 0, 500, 0)
        self.progress(b, 1, 500, 0)
        self.gate(a)
        self.gate(b)
        self.command(b, 15, expect=bytes([0, 8]))
        self.command(a, 15)
        for peer in (a, b):
            details = {}
            while len(details) < 2:
                body = self.read(peer, 2)
                if body[0] == 1:
                    actor, total = struct.unpack_from('<HI', body, 3)
                    details[actor] = total
            self.assertEqual(details, {a.actor: 0, b.actor: 500})
            self.read(peer, 26)
            self.read(peer, 27)
        self.console('exp 选图乙 500', '角色不在城镇')
        self.command(a, 16, struct.pack('<HBB', 1, 0, 0))
        for peer in (a, b):
            self.read(peer, 28)
            self.read(peer, 29)
        self.console('exp 选图甲 500', '角色不在城镇')

    def test_hud(self):
        """等待客户端入场后发经验，观察实际文字、声音、HUD、技能点和本机详情。"""
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create('升级甲')[0], b'\1')
        peer.close()
        ready = self.root/'ready.png'
        events = ENTER + [dict(type='key', key='M'),
                          dict(type='checkpoint', name='ready', screenshot=str(ready)),
                          dict(type='wait_status', level=3, stats_outdated=False, chat_last='[升级甲]已达到Lv3'),
                          dict(type='tick', milliseconds=720), dict(type='checkpoint', name='shine'),
                          dict(type='tick', milliseconds=700)]
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)), ThreadPoolExecutor(1) as pool:
            future = pool.submit(self.ui, events, 'experience')
            self.wait_screen(ready, future)
            self.grant('升级甲', 500, 500, 1, 0, 500, 0)
            self.grant('升级甲', 2200, 2700, 3, 61, 2200, 61)
            report, _ = future.result()
        ui = report['game_ui']
        self.assertEqual(ui['data']['skill_info']['sp'], 61)
        self.assertEqual(ui['data']['progress']['skill_points'], 61)
        self.assertEqual(ui['data']['details'][0]['experience'], 2700)
        self.assertEqual(ui['hud']['experience'], dict(current=47, maximum=2890))
        # 从原 CHR 和原指令独立取期望值，避免 HUD 和属性所有者同时过期却相互吻合。
        tool = os.environ.get('PVF_TOOL', ROOT/'target/debug'/('pvf-tool.exe' if os.name == 'nt' else 'pvf-tool'))
        doc = json.loads(subprocess.check_output([tool, 'chr', 'dnf-client/Script.pvf',
                                                  'character/swordman/swordman.chr'], cwd=ROOT))
        original = OriginalAttributeGrowth()
        for name, level in [('ready', 1), ('shine', 3)]:
            point = report['checkpoints'][name]
            expected = original.growth(doc, level, 0)
            status = point['active_character']['status']
            self.assertEqual(point['game_ui']['status'], status)
            self.assertEqual({k: v['base'] for k, v in status['attributes']['values'].items()}, expected)
            panel = dict(zip(point['control_names'], point['ui']['states']))
            for index, tag in enumerate(('hp max', 'mp max', 'physical attack', 'magical attack',
                                         'physical defense', 'magical defense')):
                value = expected[f'[{tag}]']
                if index < 2:
                    self.assertEqual(status[tag[:2]]['value'], value)
                    value = f'{value}/{value}'
                self.assertEqual(panel[f'personal:attribute-value:{index}']['text'], str(value))
        self.assertIn('hud:experience', report['control_names'])
        states = dict(zip(report['control_names'], report['ui']['states']))
        for label in ('hud:level', 'town-player-level'):
            self.assertEqual(states[label]['text'], 'Lv.3')
        self.assertEqual(lines(report)[-4:], ['获得500点经验值。', '获得2200点经验值。', '获得SP点数', '[升级甲]已达到Lv3'])
        tags = [c['Play']['tag'] for c in report['audio']['commands'] if 'Play' in c]
        self.assertEqual(tags.count('SP_GET'), 1)
        self.assertNotIn('STAMINA_RECOVER', tags)
        self.assert_effect(report['checkpoints']['ready'], 0)
        self.assert_effect(report['checkpoints']['shine'], 3)
        self.assert_effect(report, 0)

    def test_hover_progress(self):
        """实测空条、跨级、两套 SP 数字、提示跟随及球形槽与底栏重叠处的优先级。"""
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create('123', 1)[0], b'\1')
        peer.close()
        ready = self.root/'ready.png'
        folder = ROOT/'artifacts/experience'
        folder.mkdir(parents=True, exist_ok=True)
        events = ENTER + [
            dict(type='pointer', x=320, y=475),
            dict(type='checkpoint', name='ready', screenshot=str(ready)),
            dict(type='wait_status', level=4, stats_outdated=False, chat_last='[123]已达到Lv4'),
            dict(type='checkpoint', name='flash'),
            dict(type='tick', milliseconds=1500)]
        for name, x, y in [('bar', 320, 475), ('end', 569, 469), ('outside', 570, 475),
                           ('hp', 40, 434), ('mp', 600, 434), ('hp_edge', 80, 475), ('mp_edge', 603, 475),
                           ('sp', 603, 477), ('off', 616, 477), ('away', 320, 300)]:
            events += [dict(type='pointer', x=x, y=y),
                       dict(type='checkpoint', name=name, screenshot=str(self.root/(name+'.png')))]
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)), ThreadPoolExecutor(1) as pool:
            future = pool.submit(self.ui, events, 'hover')
            self.wait_screen(ready, future)
            # 在离屏角色已上线后模拟体力不足，走真实通知 4 和后续两份 USERINFO。
            with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                db.execute('UPDATE character_progress SET stamina=10')
            self.grant('123', 10000, 10000, 4, 93, 10000, 93)
            report, _ = future.result()
        tags = [c['Play']['tag'] for c in report['audio']['commands'] if 'Play' in c]
        self.assertEqual(tags.count('STAMINA_RECOVER'), 1)
        points = report['checkpoints']
        self.assertEqual(points['ready']['ui']['help']['text'], '经验值 : 0/1000(0.00%)')
        for name, value, frame in [('ready', 0, 25), ('flash', 93, 72), ('bar', 93, 25)]:
            point = points[name]
            index = point['control_names'].index('hud:sp')
            self.assertEqual(point['ui']['states'][index]['value'], value)
            self.assertEqual(point['ui']['parameters'][index]['parameters']['first_frame'], frame)
        for name, x, y in [('bar', 320, 475), ('end', 569, 469)]:
            hint = points[name]['ui']['help']
            self.assertEqual(hint['text'], '经验值 : 4457/5032(88.57%)')
            left, top, width, height = hint['rect']
            self.assertEqual((left + width//2, top + height), (x, y-20))
        for name in ('hp', 'mp'):
            status = points[name]['game_ui']['status']
            current = status[name]['value']
            maximum = status['attributes']['values'][f'[{name} max]']['base']
            self.assertGreater(maximum, points['ready']['game_ui']['status'][name]['value'])
            self.assertEqual(points['flash']['game_ui']['status'][name]['value'], maximum)
            self.assertEqual(current, maximum)
            hint = points[name]['ui']['help']
            self.assertEqual(hint['text'], f'{name.upper()}:{current}/{maximum}')
            self.assertEqual(points[name+'_edge']['ui']['help'], hint)
            left, top, width, height = hint['rect']
            self.assertEqual((left if name == 'hp' else left + width, top + height),
                             (0 if name == 'hp' else UI_WIDTH, 402))
        self.assertEqual(points['sp']['ui']['help']['text'], 'SP : 93\n(升级时获得)')
        for name in ('off', 'outside', 'away'):
            self.assertNotIn('help', points[name]['ui'])
        # 原截图入口只允许新建文件。验证通过后再归档，重复运行不与旧截图冲突。
        for name in ('bar', 'end', 'outside', 'hp', 'mp', 'hp_edge', 'mp_edge', 'sp', 'off', 'away'):
            (folder/(name+'.png')).write_bytes((self.root/(name+'.png')).read_bytes())

    def assert_effect(self, point, count, prefix='town-player'):
        """同一对象跨级只增加三层，检查首段空帧结束后实际进入了原 ANI 的后续帧。"""
        names = point['control_names']
        effects = [i for i, name in enumerate(names) if name.startswith(prefix + '-effect-')]
        self.assertEqual(len(effects), count)
        if effects:
            self.assertTrue(all(point['ui']['states'][i]['animation']['frame'] > 0 for i in effects))

    def test_street_effect(self):
        """同街道非队员从频道身份看到跟随特效，自己的角色和经验不变。"""
        accounts = [self.player(name, False) for name in ('街道甲', '街道乙')]
        start = ENTER + town.enter_street() + [dict(type='wait_status', town_players=1)]
        host = start + [dict(type='wait_status', town_players=0)]
        ready = self.root/'street-ready.png'
        # 分帧走离门口，避免观察者的姓名和身体遮住升级角色。
        move = town.walk('Right', 200)
        guest = start + move[:1] + [move[1]] * 5 + move[2:] + [
            dict(type='checkpoint', name='before', screenshot=str(ready)),
            dict(type='wait_status', town_player='街道甲', town_level=3),
            dict(type='tick', milliseconds=720),
            dict(type='checkpoint', name='shine', screenshot=str(self.root/'street-level.png')),
            dict(type='tick', milliseconds=700), dict(type='checkpoint', name='after')]
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)), ThreadPoolExecutor(1) as pool:
            future = pool.submit(parties.PartyTests.clients, self, accounts, [host, guest])
            self.wait_screen(ready, future)
            self.grant('街道甲', 2653, 2653, 3, 61, 2653, 61)
            _, other = future.result()
        point = other['shine']
        self.assertEqual(lines(point), lines(other['before']))
        actor, = point['town']['players']
        self.assertEqual(point['town']['players'][actor]['character']['level'], 3)
        self.assertEqual(point['game_ui']['data']['progress']['level'], 1)
        self.assert_effect(point, 0)
        for name, count in [('before', 0), ('shine', 3), ('after', 0)]:
            self.assert_effect(other[name], count, 'town-player-' + actor)

    def test_party_notice(self):
        """两条实际 NUDP 连接配合频道身份，队友只收到一次原词条，自己的经验和 SP 不变。"""
        accounts = [self.player(name, False) for name in ('同队甲', '同队乙')]
        roster = dict(type='key', key=']')
        sync = dict(type='wait_server')
        host = ENTER + [roster, dict(type='click', control='party-edit'),
                        dict(type='click', control='party-save'), sync,
                        dict(type='wait_status', invitation=True),
                        dict(type='click', control='party-yes'), sync]
        guest = ENTER + [dict(type='wait_status', party_count=1), roster,
                         dict(type='click', control='party-details-1'),
                         dict(type='click', control='party-join-1'), sync]
        for i, script in enumerate((host, guest)):
            script += [dict(type='wait_status', party_size=2, connected=True),
                       dict(type='checkpoint', name='pair', screenshot=str(self.root/f'pair{i}.png'))]
        notice = '[同队甲]已达到Lv3'
        guest += [dict(type='wait_status', chat_last=notice),
                  dict(type='checkpoint', name='notice', screenshot=str(self.root/'notice.png'))]
        host.append(dict(type='wait_status', party_size=1))
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)), ThreadPoolExecutor(1) as pool:
            future = pool.submit(parties.PartyTests.clients, self, accounts, [host, guest])
            for i in range(2):
                self.wait_screen(self.root/f'pair{i}.png', future)
            self.grant('同队甲', 2653, 2653, 3, 61, 2653, 61)
            _, other = future.result()
        point = other['notice']
        self.assertEqual(point['game_ui']['status'], other['pair']['game_ui']['status'])
        self.assertFalse(any('-effect-' in name for name in point['control_names']))
        self.assertEqual(lines(point).count(notice), 1)
        data = point['game_ui']['data']
        self.assertEqual((data['progress']['level'], data['progress']['experience'], data['skill_info']['sp']), (1, 0, 0))


if __name__ == '__main__':
    unittest.main()
