"""城镇地图使用正式离屏输入、临时账号库和真实频道通知。"""
from viewport import INSET
from contextlib import closing
from pathlib import Path
import mysql_database
import unittest

import test_options as opts
import test_party as party
from test_hud_navigation import shot
from test_options import ENTER, click, point, save, tap
from test_town_presence import enter_street, walk
from test_ui_runtime import png


def state(report, name):
    """按场景内的控件编号读取实际绘制状态。"""
    return report['ui']['states'][report['control_names'].index(name)]


def names(report, prefix):
    """按业务前缀筛选当前场景中的实际控件。"""
    return [s for s in report['control_names'] if s.startswith('town-map:' + prefix)]


def position(report, key='player'):
    """取实际图层左上角，包括原画布中的透明边界。"""
    return state(report, 'town-map:' + key)['position']


def wait(**conditions):
    """通过网络消费者等待已同步的事实，不在回放侧注入成员或坐标。"""
    return dict(type='wait_status', **conditions)


class MapTests(unittest.TestCase):
    """用独立的选角、城镇和任务状态回放地图。"""
    start = opts.Options.start
    stop = opts.Options.stop
    peer = opts.Options.peer
    ui = opts.Options.ui
    setUp = opts.Options.setUp

    def seed(self, progress):
        """第一章第二项的目标为地下城 1，不写入任务追踪配置。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('INSERT INTO character_completed_quests SELECT character_id,101 FROM characters')
            db.execute('INSERT INTO character_quests SELECT character_id,102,? FROM characters', (progress,))

    def test_project_and_target(self):
        """开图走出私人区域，跨图与同图位移均改变小人位置，洛兰两层环共用相位差。"""
        self.seed(1)
        events = ENTER + [tap('n'), shot('indoor')] + enter_street() + walk('Down', 600)
        frames = [shot('moved'), shot('pulse')]
        for frame in frames:
            frame.setdefault('screenshot', str(self.root / (frame['name']+'.png')))
        events += [shot('street')] + walk('Right', 800) + [frames[0], dict(type='tick', milliseconds=215),
                    frames[1], opts.pointer(519, 285), shot('world'), tap('n'), save('closed')]
        cp = self.ui(events)[0]['checkpoints']
        for key, expected in [('indoor', [393, 239]), ('street', [393, 259]), ('moved', [400, 259])]:
            self.assertEqual(position(cp[key]), expected)
            i = cp[key]['control_names'].index('town-map:player')
            self.assertEqual(cp[key]['ui']['parameters'][i]['parameters']['sprite']['frame'], 4)
            self.assertEqual(names(cp[key], 'target:'), ['town-map:target:world:1:0','town-map:target:world:1:200'])
        self.assertTrue(cp['world']['ui']['help']['text'].startswith('Lv1 ~ Lv2\n\n洛兰'))
        self.assertFalse(names(cp['closed'], ''))
        for key in ['moved','pulse']:
            first, second = [state(cp[key], item) for item in names(cp[key], 'target:')]
            self.assertEqual(first['position'], [519, 285])
            self.assertEqual(second['animation']['elapsed_ms'] - first['animation']['elapsed_ms'], 200)
        self.assertNotEqual(state(cp['moved'], 'town-map:target:world:1:0')['animation'],
                            state(cp['pulse'], 'town-map:target:world:1:0')['animation'])
        images = [png(Path(frame['screenshot']))[2] for frame in frames]
        for x, y, changed in [(519,285,True), (87,216,False)]:
            a,b = [[row[(INSET+x-23)*3:(INSET+x+23)*3] for row in rows[y-23:y+23]] for rows in images]
            self.assertEqual(a != b, changed)

    def test_held_key_and_worldmap(self):
        """按住方向键开图不打断行走，过地下城门后由选图接管输入。"""
        from test_dungeon_session import gate_events
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('INSERT INTO character_quests SELECT character_id,101,1 FROM characters')
        events = gate_events()
        first = next(i for i,e in enumerate(events) if e['type']=='key_state')
        events[first+1:first+1] = [tap('n'),shot('meet')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertEqual(len(names(cp['meet'], 'target:npc:')), 2)
        self.assertIsNotNone(cp['gate']['worldmap'])
        self.assertFalse(names(cp['gate'], ''))

    def test_heaven(self):
        """从天界的存档选角，使用本区投影和据点，阿拉德任务不能落在天界地图上。"""
        self.seed(1)
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('REPLACE INTO character_area SELECT character_id,6,0,100,200,4 FROM characters')
        cp = self.ui(ENTER + [tap('n'), shot('heaven')])[0]['checkpoints']['heaven']
        self.assertEqual(position(cp), [226,165])
        self.assertEqual(names(cp, 'world:'), ['town-map:world:12'])
        self.assertFalse(names(cp, 'target:'))

    def test_search_and_menus(self):
        """就绪任务不再闪烁。两列可同时展开，搜索编辑截获方向键，提交后恢复移动。"""
        self.seed(0)
        events = ENTER + enter_street() + walk('Down', 600)
        events += [tap('n'), opts.pointer(292, 222), shot('npc'), click('town-map:role:arrow'),
                   opts.pointer(400, 36), shot('role'), click('town-map:quest:arrow'), opts.pointer(569, 36),
                   shot('both'), click('town-map:role:row:10'), shot('upgrade'),
                   click('town-map:quest:row:2'), shot('ready'), click('town-map:search'),
                   dict(type='text', text='凯丽')] + walk('Right', 800)
        events += [save('edit'),tap('Enter'),shot('search')] + walk('Right',800) + [save('resumed')]
        events += point(200, 250) + [dict(type='tick', milliseconds=300), save('outside'), tap('Escape'), save('end')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertFalse(names(cp['npc'], 'target:'))
        hint = cp['npc']['ui']['help']['text']
        self.assertIn('凯丽', hint)
        self.assertIn('强化装备', hint)
        self.assertEqual(hint.count('神枪手 技能'), 1)
        self.assertIn('武器商人',cp['role']['ui']['help']['text'])
        self.assertIn('Lv8',cp['both']['ui']['help']['text'])
        for group, count in [('role',19),('quest',4)]:
            rows = names(cp['both'], group+':row:')
            self.assertEqual(sum(not row.endswith(':text') for row in rows), count)
        self.assertEqual(len(names(cp['upgrade'], 'found:')),2)
        self.assertEqual(len(names(cp['ready'], 'quest-mark:')),1)
        self.assertEqual(names(cp['search'],'found:'), names(cp['upgrade'],'found:'))
        self.assertEqual(position(cp['edit']),position(cp['npc']))
        self.assertNotEqual(position(cp['edit']),position(cp['resumed']))
        self.assertEqual(position(cp['resumed']),position(cp['outside']))
        self.assertFalse(names(cp['end'], ''))


class MapPartyTests(unittest.TestCase):
    """复用双客户端夹具，邀请、确认、进出视野均来自正式频道。"""
    setUp = party.PartyTests.setUp
    start = party.PartyTests.start
    stop = party.PartyTests.stop
    tearDown = party.PartyTests.tearDown
    peer = party.PartyTests.peer
    player = party.PartyTests.player
    clients = party.PartyTests.clients

    def test_party_map(self):
        """同街道的非队员不显示，双方开图时能互相收到移动，跨区清除旧标记。"""
        accounts = [self.player(n, False) for n in ('地图甲','地图乙')]
        start = ENTER + enter_street() + walk('Down', 600) + [wait(town_players=1)]
        sync = dict(type='wait_server')
        # 两端异步到街道，收到水平目标时对方可能仍在门洞。分帧走出门洞再核对终点。
        advance = [dict(type='tick', milliseconds=100) for _ in range(12)]
        host = start + [tap(']'),click('party-edit'),click('party-save'),sync,tap('n'),save('alone'),
                        wait(invitation=True),save('asking'),click('party-yes'),sync,wait(party_size=2),
                        wait(town_player='地图乙',target=[963,247]), *advance, shot('host-map')]
        host += walk('Left',600) + [wait(town_players=0),save('gone')]
        guest = start + [wait(party_count=1),tap(']'),click('party-details-1'),click('party-join-1'),sync,
                         wait(party_size=2),tap('n'),save('joined')] + walk('Right',800)
        guest += [wait(town_player='地图甲',target=[651,247]), *advance,
                  shot('guest-map')] + walk('Left',800) + walk('Up',630) + [save('private')]
        a,b = self.clients(accounts,[host,guest])
        self.assertFalse(names(a['alone'],'member:'))
        self.assertIn('town-map:player',a['alone']['control_names'])
        self.assertIn('party-yes',a['asking']['control_names'])
        for cp, target in [(a['host-map'], [963,247]), (b['guest-map'], [651,247])]:
            self.assertEqual(len(names(cp,'member:')),1)
            self.assertIn('town-map:player',cp['control_names'])
            remote, = cp['town']['players'].values()
            self.assertEqual(remote['player']['previous_position'], target)
            x,y = target
            self.assertEqual(state(cp,names(cp,'member:')[0])['position'],
                             [372+(x-9)*66//1548-12, 242+(y-157)*26//198+26-20])
        self.assertEqual(state(a['host-map'],names(a['host-map'],'member:')[0])['position'],position(b['guest-map']))
        self.assertLess(state(b['guest-map'],names(b['guest-map'],'member:')[0])['position'][0],
                        state(b['joined'],names(b['joined'],'member:')[0])['position'][0])
        for cp in [a['gone'],b['private']]:
            self.assertFalse(names(cp,'member:'))
            self.assertIn('town-map:player',cp['control_names'])


class OriginalMapTests(unittest.TestCase):
    """在隔离 x86 映像上复核原投影和任务匹配，不连接原游戏进程。"""

    def test_portraits(self):
        """原包与地图包都由目录定位 IMG，排除同名资源误选、缺图或多打包。"""
        import json
        from reference_npk import filename_key, read_index, sha256
        from version_manifest import load_sources
        root = opts.characters.ROOT
        key = filename_key(root/'raw-exe/DNF.exe')
        output = root/'dnf-client'
        manifest = json.loads((output/'town-map-resources.json').read_bytes())
        package, = manifest['packages']
        old = load_sources()['client']/package['source']
        new = output/package['output']
        self.assertEqual(sha256(new), package['sha256'])
        with old.open('rb') as source, new.open('rb') as packed:
            target, = read_index(packed, new.stat().st_size, key)
            self.assertEqual(target['path'].lower(), 'sprite/interface/minimap_minimap_npc_icon.img')
            origin, = [e for e in read_index(source, old.stat().st_size, key) if e['path']==target['path']]
            source.seek(origin['offset'])
            packed.seek(target['offset'])
            self.assertEqual(source.read(origin['bytes']), packed.read(target['bytes']))

    def test_projection(self):
        """直接执行 AB3911 的浮点计算和原转换指令，输入两组已经求宽高的矩形。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                                       UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
        m = OriginalGameWindows()
        for real, projected, point, expected in [
            ((329,165,291,170), (399,230,13,9), (474,234), (405,233)),
            ((9,157,1548,198), (372,242,66,26), (785,247), (405,253)),
            ((9,157,1548,198), (372,242,66,26), (963,247), (412,253)),
            ((2,173,3119,304), (175,201,150,29), (2443,212), (292,204)),
        ]:
            m.write(m.manager+8, m.manager+128)
            m.write(m.manager+16, m.manager+144)
            m.write(m.manager+128, *projected)
            m.write(m.manager+144, *real)
            m.write(m.stack+0x14, *point)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESI, m.manager)
            m.cpu.reg_write(UC_X86_REG_EAX, m.manager+8)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack-64)
            m.cpu.emu_start(0xAB3911, 0xAB3955, count=150)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0xAB3955)
            self.assertEqual((m.cpu.reg_read(UC_X86_REG_EBX), m.cpu.reg_read(UC_X86_REG_EDI)), expected)

    def test_targets(self):
        """原 554C70 读取目标的 NPC 字，554CB0 按地下城和难度匹配。"""
        from reference_game_windows_exe import OriginalGameWindows
        m = OriginalGameWindows()
        targets, rows = m.manager+128, m.manager+512
        m.write(targets+4, rows, rows+32, rows+32)
        m.write(rows, 1, -1, -1, 0, -1, -1, 6, 1)
        for npc in [1,6,17]:
            self.assertEqual(m.call(0x554C70, m.manager, npc, targets) & 255, npc==6)
        for dungeon, mode in [(1,-1),(1,0),(2,-1)]:
            self.assertEqual(m.call(0x554CB0, m.manager, dungeon, targets, mode) & 255,
                             dungeon==1 and mode==-1)

