"""使用独立账号和正式离屏事件验证底部导航、互斥菜单与窗口。"""
import os
import mysql_database
from contextlib import closing
import unittest
from pathlib import Path
import test_options as opts
from test_options import ENTER, click, save, tap, point


def menu(index):
    """以底部原按钮名点击所属组。"""
    return click(f'hud:navigation:{index}')


def shot(name):
    """可选保存离屏截图供人工核对。"""
    event = save(name)
    if folder := os.environ.get('DNF_NAV_SCREENSHOTS'):
        event['screenshot'] = str(Path(folder) / f'{name}.png')
    return event


def quest_sounds(checkpoint):
    """从实际场景队列筛选两种界面音，保留顺序及重复项。"""
    return [tag for command in checkpoint['audio']['commands']
            if (tag := command.get('Play', {}).get('tag')) in ('QUEST_ACCEPT', 'QUEST_ABANDON')]


class Navigation(unittest.TestCase):
    """复用设置用例的登录、隔离库和选角流程。"""
    start = opts.Options.start
    stop = opts.Options.stop
    peer = opts.Options.peer
    ui = opts.Options.ui
    setUp = opts.Options.setUp

    def test_switch(self):
        """不穿透禁用行，跨组单击直接切换，再次点击、外部点击或 Esc 收起。"""
        events = ENTER + [menu(i) for i in range(3)] + [shot('contents'), menu(3), shot('service')]
        events += point(300, 370) + [shot('disabled'), menu(4), shot('system'), menu(4), save('closed')]
        events += [menu(0), shot('myinfo'), tap('Escape'), save('escaped'), menu(1), shot('community')]
        events += point(400, 160) + [save('outside')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        for name, count in [('myinfo', 8), ('community', 9), ('contents', 3), ('service', 3), ('system', 6)]:
            controls = cp[name]['control_names']
            self.assertEqual(sum(s.startswith(name + ':') and not s.startswith(name + ':panel')
                                 and not s.endswith(':dismiss') for s in controls), count)
            self.assertEqual(sum(s.startswith('hud:navigation:') for s in controls), 5)
        self.assertIn('service:tutorial', cp['disabled']['control_names'])
        for name in ('outside', 'closed', 'escaped'):
            self.assertFalse(opts.options(cp[name])['menu'])

    def test_myinfo(self):
        """每次从 HUD 打开目标后都用对应的真实关闭控件返回。"""
        events = ENTER.copy()
        for row, target in [('inventory', 'inventory'), ('skills', 'skills'), ('personal', 'personal'),
                            ('favor', 'personal'), ('quests', 'quests'), ('active', 'active')]:
            events += [menu(0), click('myinfo:' + row), shot(row)]
            if row == 'quests':
                events += point(149, 205) + [shot('offer'), tap('Escape'), click('game-window:quests:tab:1'), save('events')]
            events += [click('game-window:' + target + ':close')]
        events += [menu(0), click('myinfo:favor'), menu(0), click('myinfo:personal'), save('profile'),
                   menu(0), click('myinfo:personal'), menu(0), click('myinfo:map'), shot('map'),
                   click('town-map:search'), dict(type='text', text='赛丽亚'), click('town-map:find'),
                   shot('lookup'), click('town-map:close'), tap('I'), tap('n'), save('key-map'),
                   tap('Escape'), shot('closed')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        self.assertEqual(cp['favor']['game_ui']['personal']['page'], 2)
        self.assertIn('game-window:quest-info:close', cp['offer']['control_names'])
        self.assertIn('quest:text:0', cp['offer']['control_names'])
        for name in ('personal', 'profile', 'offer'):
            self.assertFalse(any('COF' in (state.get('text') or '').upper() for state in cp[name]['ui']['states']))
        self.assertNotIn('personal:cof', cp['profile']['control_names'])
        self.assertIn('personal:blacklist', cp['profile']['control_names'])
        self.assertNotIn('game-window:quest-info:close', cp['events']['control_names'])
        npcs = [s for s in cp['lookup']['control_names'] if s.startswith('town-map:npc:')]
        self.assertGreater(len(npcs), 0)
        self.assertLess(len(npcs), sum(s.startswith('town-map:npc:') for s in cp['map']['control_names']))
        self.assertEqual(cp['profile']['game_ui']['personal']['page'], 0)
        self.assertIn('town-map:bg', cp['key-map']['control_names'])
        self.assertNotIn('town-map:bg', cp['closed']['control_names'])
        self.assertIn('game-window:inventory:close', cp['closed']['control_names'])

    def test_manual(self):
        """还原首章第二项，使用屏幕坐标核对两个方向的详情、独立追踪和放弃确认。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute("INSERT INTO character_completed_quests SELECT character_id,101 FROM characters")
            db.execute("INSERT INTO character_quests SELECT character_id,102,1 FROM characters")
        events = ENTER + [menu(0), click('myinfo:quests'), shot('book')]
        events += point(149, 231) + [opts.pointer(320, 413), shot('manual'), click('game-window:quests:close'), save('closed-book'),
                                   menu(0), click('myinfo:active'), shot('list')]
        events += point(575, 167) + [shot('tracked')]
        events += point(575, 167) + [save('untracked')]
        events += point(460, 168) + [opts.pointer(446, 229), shot('detail'), click('game-window:quest-info:back'), save('list-only')]
        events += [click('game-window:active:track:102')]
        events += point(425, 168) + [click('game-window:quest-info:giveup'), shot('prompt'),
                                  click('quest-confirm:no'), save('cancelled'),
                                  click('game-window:quest-info:giveup'), click('quest-confirm:yes'),
                                  dict(type='wait_server'), shot('abandoned')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        for state in ('prompt', 'cancelled'):
            self.assertEqual(quest_sounds(cp[state]), [])
        self.assertEqual(quest_sounds(cp['abandoned']), ['QUEST_ABANDON'])
        self.assertIn('game-window:guide:row:102', cp['tracked']['control_names'])
        self.assertNotIn('game-window:guide:row:102', cp['untracked']['control_names'])
        book = cp['manual']
        states = dict(zip(book['control_names'], book['ui']['states']))
        self.assertEqual(states['game-window:quests:row:102:chapter']['text'], '[LV 1-5] 开始冒险 (2/10)')
        for name in ('manual', 'detail', 'cancelled'):
            self.assertIn('game-window:quest-info:giveup', cp[name]['control_names'])
        for name in ('closed-book', 'tracked', 'list-only', 'abandoned'):
            self.assertNotIn('game-window:quest-info:close', cp[name]['control_names'])
        self.assertNotIn('game-window:active:row:102', cp['abandoned']['control_names'])
        self.assertIn('game-window:guide:row:102', cp['cancelled']['control_names'])
        self.assertNotIn('game-window:guide:title', cp['abandoned']['control_names'])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertFalse(db.execute('SELECT * FROM character_quests').fetchall())

    def test_quest_hud_and_preview(self):
        """点击完成图标、反复移入移出追踪框，核对两行奖励预览与交付声音。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute("INSERT INTO character_completed_quests SELECT character_id,101 FROM characters")
            db.executemany("INSERT INTO character_quests SELECT character_id,?,? FROM characters",
                           [(102, 0), (103, 9)])
        events = ENTER + [opts.pointer(277, 420), shot('marker')] + point(277, 420)
        events += [click('game-window:active:track:102'), click('game-window:active:track:103'),
                   click('game-window:active:close'), opts.pointer(400, 200), shot('rest'),
                   opts.pointer(530, 163), shot('hot'), opts.pointer(400, 200), shot('out'),
                   click('game-window:guide:row:103'), opts.pointer(132, 310), shot('supply'),
                   opts.pointer(99, 362), shot('choice'), opts.pointer(120, 362), save('gap'),
                   click('game-window:quest-info:back'), click('game-window:guide:row:102'),
                   tap('Escape'), opts.pointer(132, 361), shot('belt'), opts.pointer(98, 362), shot('gold'),
                   click('game-window:quest-info:finish'), dict(type='wait_server'), shot('result'),
                   tap('Escape'), save('already-active')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertIn('已满足任务条件', cp['marker']['ui']['help']['text'])
        for name in ('rest', 'hot', 'out'):
            states = dict(zip(cp[name]['control_names'], cp[name]['ui']['states']))
            self.assertEqual(states['game-window:guide:title']['visible'], name == 'hot')
            self.assertTrue(states['game-window:guide:row:103:name']['visible'])
            self.assertIn('game-window:guide:row:102:light', states)
        for name, item in [('supply', 1106), ('choice', 27001), ('belt', 16400)]:
            ui = cp[name]['ui']
            self.assertEqual(ui['item_info']['id'], item)
            self.assertEqual(ui['item_hover']['context'], 17)
        self.assertNotIn('item_info', cp['gap']['ui'])
        self.assertEqual(cp['gold']['ui']['help']['text'], '金币')
        self.assertNotIn('hud:quest-complete', cp['result']['control_names'])
        # 下一项 103 已在进行中，关闭奖励不能再发起委托。
        self.assertNotIn('npc-dialog:body', cp['already-active']['control_names'])
        self.assertNotIn('quest-result:accept', cp['already-active']['control_names'])
        tags = [c['Play']['tag'] for c in cp['result']['audio']['commands'] if 'Play' in c]
        self.assertEqual([t for t in tags if t in ('QUEST_COMPLETE1', 'QUEST_COMPLETE2', 'CLOTH_TOUCH', 'IRON_TOUCH')],
                         ['QUEST_COMPLETE2', 'CLOTH_TOUCH'])

    def ready_with_choices(self):
        """准备可交付的任务 103，进入含五项选择的 107 号奖励页。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.executemany("INSERT INTO character_completed_quests SELECT character_id,? FROM characters",
                           [(101,), (102,)])
            db.execute("INSERT INTO character_quests SELECT character_id,103,0 FROM characters")
        return ENTER + [click('hud:quest-complete'), click('game-window:active:row:103'), tap('Enter'), tap('Enter')]

    def test_dialog_choice(self):
        """对话奖励确认时拒绝空选，返回原窗改选，核实频道按对白的索引发奖。"""
        events = self.ready_with_choices() + [click('npc-dialog:finish'), save('missing'), tap('Enter')]
        events += point(242, 398) + point(318, 398) + [opts.pointer(420, 170), shot('dialog-changed'),
                                                      click('npc-dialog:finish'), dict(type='wait_server'),
                                                      save('awarded')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertIn('请选择奖励物品', str(cp['missing']['flow']['modal']))
        chosen = cp['dialog-changed']
        states = dict(zip(chosen['control_names'], chosen['ui']['states']))
        self.assertEqual(states['npc-dialog:choice:selected']['position'], [305, 385])
        self.assertNotIn('quest:choice:selected', states)
        self.assertIn('quest-result:accept', cp['awarded']['control_names'])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT item_id FROM character_items WHERE item_id IN (27001,31301)').fetchall(),
                             [(31301,)])

    def test_choice_masks(self):
        """对白与详情各选一次，移动指针及改选后核对前景、加色层和实际入包物品。"""
        events = self.ready_with_choices() + [opts.pointer(242, 398), shot('dialog-hover')]
        events += point(242, 398) + [opts.pointer(424, 170), shot('dialog-selected'), tap('Escape'),
                                    opts.pointer(99, 362), shot('preview'), click('game-window:quest-info:finish'),
                                    save('unselected'), tap('Enter')]
        events += point(99, 362) + [opts.pointer(424, 170), shot('selected'),
                                   opts.pointer(133, 360), shot('neighbor')]
        events += point(133, 360) + [opts.pointer(424, 170), shot('changed'), click('game-window:quest-info:finish'),
                                    dict(type='wait_server'), shot('received')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertEqual(cp['dialog-hover']['ui']['item_info']['id'], 27001)
        self.assertNotIn('npc-dialog:choice:selected', cp['dialog-hover']['control_names'])
        self.assertIn('npc-dialog:choice:selected', cp['dialog-selected']['control_names'])
        self.assertNotIn('npc-dialog:choice:selected-light', cp['dialog-selected']['control_names'])
        for name in ('dialog-selected', 'preview'):
            self.assertNotIn('quest:choice:selected', cp[name]['control_names'])
        self.assertIn('请选择奖励物品', str(cp['unselected']['flow']['modal']))
        for name, x in [('selected', 84), ('neighbor', 84), ('changed', 119)]:
            controls = cp[name]['control_names']
            states = dict(zip(controls, cp[name]['ui']['states']))
            self.assertEqual(states['quest:choice:pick:0']['position'], [88, 353])
            self.assertLess(controls.index('quest:choice:selected-light'), controls.index('quest:choice:selected'))
            for layer in ('quest:choice:selected-light', 'quest:choice:selected'):
                self.assertEqual(states[layer]['position'], [x, 349])
        self.assertEqual(cp['neighbor']['ui']['item_info']['id'], 29901)
        self.assertIn('quest-result:accept', cp['received']['control_names'])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT item_id FROM character_items WHERE item_id IN (27001,29901)').fetchall(),
                             [(29901,)])

    def test_quest_and_mail(self):
        """重登恢复两个达成目标和未读信件，交付其一后保留单个任务提示。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute("INSERT INTO character_completed_quests SELECT character_id,101 FROM characters")
            db.executemany("INSERT INTO character_quests SELECT character_id,?,0 FROM characters", [(102,), (103,)])
            db.execute("INSERT INTO character_mail(character_id,sender,body,gold,item_id,additional,"
                       "attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets) "
                       "SELECT character_id,'甲','信件',0,0,0,0,0,0,0,0,0,X'' FROM characters")
        events = ENTER + [save('before'), click('hud:quest-complete'), click('game-window:active:row:102'),
                          tap('Escape'), click('game-window:quest-info:finish'), dict(type='wait_server'), save('after')]
        cp = self.ui(events)[0]['checkpoints']
        for state in cp.values():
            names = state['control_names']
            self.assertEqual(names.count('hud:quest-complete'), 1)
            self.assertEqual(sorted(state['ui']['states'][names.index(key)]['position']
                                    for key in ('hud:mail', 'hud:quest-complete')), [[271, 411], [291, 411]])
        self.assertIn('quest-result:accept', cp['after']['control_names'])

    def test_complete_from_guide(self):
        """完成任务从追踪窗打开交付，按取消跳过对白后可在详情提交。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute("INSERT INTO character_completed_quests SELECT character_id,101 FROM characters")
            db.execute("INSERT INTO character_quests SELECT character_id,102,0 FROM characters")
        events = ENTER + [menu(0), click('myinfo:active'), click('game-window:active:track:102'),
                          click('game-window:active:close'), shot('ready'), click('game-window:guide:row:102'),
                          shot('solve'), tap('Escape'), click('game-window:quest-info:finish'),
                          dict(type='wait_server'), shot('reward'), tap('Enter'), save('low-level')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        self.assertIn('npc-dialog:body', cp['solve']['control_names'])
        self.assertNotIn('game-window:guide:title', cp['reward']['control_names'])
        self.assertIn('quest-result:accept', cp['reward']['control_names'])
        # 交付后仍是 1 级，103 不在通知 21 的可接主线中。
        self.assertNotIn('npc-dialog:body', cp['low-level']['control_names'])
        self.assertNotIn('game-window:quest-info:accept', cp['low-level']['control_names'])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT quest_id FROM character_completed_quests ORDER BY quest_id').fetchall(),
                             [(101,), (102,)])

    def test_offer(self):
        """手册可接受第一项，关闭委托对白之后仍由详情请求频道确认。"""
        events = ENTER + [menu(0), click('myinfo:quests'), click('game-window:quests:row:101'),
                          save('talk'), tap('Escape'), click('game-window:quest-info:accept'),
                          dict(type='wait_server'), shot('accepted')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        self.assertIn('npc-dialog:body', cp['talk']['control_names'])
        self.assertEqual(quest_sounds(cp['talk']), [])
        self.assertEqual(quest_sounds(cp['accepted']), ['QUEST_ACCEPT'])
        self.assertIn('game-window:quest-info:giveup', cp['accepted']['control_names'])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT quest_id FROM character_quests').fetchall(), [(101,)])

    def test_quest_sound_keys(self):
        """接受后用 Esc 取消第一次放弃，第二次用 Enter 确认。重建界面不得重复播放。"""
        events = ENTER + [menu(0), click('myinfo:quests'), click('game-window:quests:row:101'),
                          tap('Escape'), click('game-window:quest-info:accept'), dict(type='wait_server'),
                          click('game-window:quest-info:giveup'), tap('Escape'), save('kept'),
                          click('game-window:quest-info:giveup'), tap('Enter'), tap('Enter'), dict(type='wait_server'),
                          click('game-window:quests:close'), save('removed')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        self.assertEqual(quest_sounds(cp['kept']), ['QUEST_ACCEPT'])
        self.assertEqual(quest_sounds(cp['removed']), ['QUEST_ACCEPT', 'QUEST_ABANDON'])

    def test_npc_quest_sounds(self):
        """从赛丽亚的任务列表接取再放弃，确认框和音效与手册一致。"""
        events = ENTER + point(366, 204) + [click('npc:quest'), click('quest:row:101'), tap('Escape'),
                  click('quest:accept'), shot('npc-submitted'), dict(type='wait_server'), shot('npc-accepted'),
                  click('quest:row:101'), save('reopened'),
                  click('quest:giveup'), save('question'), click('quest-confirm:yes'),
                  dict(type='wait_server'), save('removed')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        for step in ('npc-submitted', 'npc-accepted'):
            names = cp[step]['control_names']
            self.assertIn('quest:row:101', names)
            self.assertNotIn('quest:detail:close', names)
            self.assertEqual(names.count('game-window:active:close'), 1)
        self.assertIn('game-window:active:row:101', cp['npc-accepted']['control_names'])
        self.assertNotIn('game-window:active:close', cp['reopened']['control_names'])
        self.assertEqual(quest_sounds(cp['question']), ['QUEST_ACCEPT'])
        self.assertEqual(quest_sounds(cp['removed']), ['QUEST_ACCEPT', 'QUEST_ABANDON'])

    def test_npc_accept_active_list(self):
        """恢复的右栏可点开左侧详情，关闭两栏后没有残留的委托模态。"""
        events = ENTER + point(366, 204) + [click('npc:quest'), click('quest:row:101'), tap('Escape'),
                  click('quest:accept'), dict(type='wait_server'), click('game-window:active:row:101'),
                  shot('active-detail'), click('game-window:quest-info:close'),
                  click('game-window:active:close'), menu(0), save('after')]
        result, _ = self.ui(events)
        names = result['checkpoints']['active-detail']['control_names']
        self.assertNotIn('quest:close', names)
        self.assertIn('game-window:active:row:101', names)
        self.assertIn('game-window:quest-info:giveup', names)
        self.assertIn('myinfo:active', result['checkpoints']['after']['control_names'])

    def fill_quest_list(self):
        """准备十条已接任务，保留可从赛丽亚接取的 101。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.executemany("INSERT INTO character_quests SELECT character_id,?,1 FROM characters",
                           [(q,) for q in (91, 38, 407, 355, 354, 37, 406, 3917, 4106, 3700)])

    def test_npc_accept_full(self):
        """已满时详情立即让位给原有十行，提示关闭后仍可单独关闭右栏。"""
        self.fill_quest_list()
        events = ENTER + point(366, 204) + [click('npc:quest'), click('quest:row:101'), tap('Escape'),
                  click('quest:accept'), save('full'), tap('Enter'), shot('npc-restored'),
                  click('game-window:active:close'), save('left')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        self.assertTrue(cp['full']['flow']['modal'])
        self.assertEqual(quest_sounds(cp['npc-restored']), [])
        names = cp['npc-restored']['control_names']
        self.assertNotIn('quest:detail:close', names)
        self.assertNotIn('game-window:active:row:101', names)
        self.assertEqual(sum(s.startswith('game-window:active:row:') and s.split(':')[-1].isdigit()
                             for s in names), 10)
        self.assertIn('quest:row:101', cp['left']['control_names'])
        self.assertNotIn('game-window:active:close', cp['left']['control_names'])

    def test_quest_accept_denied(self):
        """频道在十个委托已满时拒绝接取，不能播接取成功音。"""
        self.fill_quest_list()
        events = ENTER + [menu(0), click('myinfo:quests'), click('game-window:quests:row:101'),
                          tap('Escape'), click('game-window:quest-info:accept'), dict(type='wait_server'), save('denied')]
        result, _ = self.ui(events)
        cp = result['checkpoints']['denied']
        self.assertTrue(cp['flow']['modal'])
        self.assertEqual(quest_sounds(cp), [])

    def test_tracking_disabled(self):
        """hon1 的 searching information 为零，保留任务行但没有追踪热区。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute("INSERT INTO character_quests SELECT character_id,170,2 FROM characters")
        result, _ = self.ui(ENTER + [menu(0), click('myinfo:active'), shot('hidden-track')])
        names = result['checkpoints']['hidden-track']['control_names']
        self.assertIn('game-window:active:row:170', names)
        self.assertNotIn('game-window:active:track:170', names)

    def test_tracking(self):
        """校验第 4 项被拒绝、按角色恢复、从提示进入详情、逐项取消与剩余量。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.executemany("INSERT INTO character_quests SELECT character_id,?,? FROM characters",
                           [(101, 1), (102, 1), (103, 9), (104, 1)])
        events = ENTER + [menu(0), click('myinfo:active')]
        events += [click(f'game-window:active:track:{q}') for q in (103, 102, 101, 104)]
        events += [shot('limit'), tap('Enter'), click('game-window:active:close'), shot('guide')] + opts.RETURN
        result, _ = self.ui(events)
        cp = result['checkpoints']
        self.assertIn('最多只能追踪3个任务', str(cp['limit']['flow']['modal']))
        self.assertNotIn('game-window:guide:row:104', cp['guide']['control_names'])
        self.stop()
        self.start()
        events = ENTER + [shot('restored'), click('game-window:guide:row:102'), shot('guide-detail'),
                          click('game-window:quest-info:back'), click('game-window:guide:remove:103'),
                          click('game-window:guide:remove:101'), save('single'), click('game-window:guide:remove:102'),
                          save('none')]
        result, _ = self.ui(events, 'reload')
        cp = result['checkpoints']
        old = cp['restored']
        self.assertEqual([name for name in old['control_names'] if name.startswith('game-window:guide:row:')
                          and name.count(':') == 3], [f'game-window:guide:row:{q}' for q in (103, 102, 101)])
        states = dict(zip(old['control_names'], old['ui']['states']))
        self.assertEqual(states['game-window:guide:row:103:progress:0:0:name']['text'], '哥布林 : 3/12')
        self.assertIn('game-window:quest-info:giveup', cp['guide-detail']['control_names'])
        self.assertIn('game-window:guide:row:102', cp['single']['control_names'])
        self.assertNotIn('game-window:guide:title', cp['none']['control_names'])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT count(*) FROM character_quests').fetchone(), (4,))

    def test_episodes(self):
        """全部完成才列出事件，后五个任务可以翻页回看。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.executemany("INSERT INTO character_completed_quests SELECT character_id,? FROM characters",
                           [(q,) for q in (101, 102, 103, 4301, 104, 105, 106, 107, 108, 4302)])
        events = ENTER + [menu(0), click('myinfo:quests'), click('game-window:quests:tab:1'),
                          click('game-window:quests:chapter:0'), shot('story'), click('game-window:quests:next'),
                          shot('page2'), click('game-window:quests:prev'), click('game-window:quests:replay:101'), shot('replay')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        self.assertIn('game-window:episode:close', cp['story']['control_names'])
        self.assertIn('game-window:quests:replay:4302', cp['page2']['control_names'])
        self.assertIn('npc-dialog:body', cp['replay']['control_names'])

    def test_map_cover(self):
        """城镇地图阻断背包物品说明，收起后同一格恢复悬停。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability,avatar_sockets,expires_at) '
                       'SELECT character_id,0,9,27000,123,25,?,0 FROM characters', (b'',))
        hover = dict(type='pointer', x=348, y=220)
        events = ENTER + [tap('I'), hover, save('bag'), menu(0), click('myinfo:map'), hover,
                          save('covered'), tap('Escape'), hover, save('restored')]
        cp = self.ui(events)[0]['checkpoints']
        for name in ['bag', 'restored']:
            self.assertEqual(cp[name]['ui']['item_info']['id'], 27000)
        self.assertNotIn('item_hover', cp['covered']['ui'])
        self.assertNotIn('item_info', cp['covered']['ui'])

    def test_favor(self):
        """20 级角色从服务器获取 NPC 关系，翻页只更换首名下方的名单。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute("UPDATE characters SET level=20")
        events = ENTER + [menu(0), click('myinfo:favor'), shot('relations'),
                          dict(type='pointer', x=154, y=268), dict(type='wheel', lines=-2),
                          shot('relations-next')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertIn('personal:favor-scroll', cp['relations']['control_names'])
        self.assertGreater(cp['relations-next']['game_ui']['personal']['favor_scroll'], 0)

    def test_community(self):
        """本地页签与师徒帮助，实际队伍列表、邮箱打开请求和快速组队界面。"""
        events = ENTER.copy()
        for row, target in [('cafe', 'partner'), ('partner', 'partner'), ('friends', 'community'),
                            ('guild', 'community'), ('mentor', 'community'), ('block', 'community'),
                            ('rapid', 'rapid')]:
            events += [menu(1), click('community:' + row), shot(row)]
            if row == 'mentor':
                events += [click('game-window:community:help'), shot('help'), click('game-window:community:back')]
            events += [click('game-window:' + target + ':close')]
        events += [menu(1), click('community:party'), shot('party'), tap('Escape'),
                   menu(1), click('community:mail'), dict(type='wait_server'), shot('mail'), click('mail:close')]
        result, _ = self.ui(events)
        self.assertIn('game-window:community:line:0', result['checkpoints']['help']['control_names'])
        self.assertFalse(any('COF' in (state.get('text') or '').upper() for state in result['checkpoints']['help']['ui']['states']))
        self.assertIn('party-close', result['checkpoints']['party']['control_names'])

    def test_guild(self):
        """已入会角色从菜单和社区页签进入同一成员窗口，每次都读取实际成员。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'Citris')")
            db.execute('INSERT INTO guild_state(guild_id,master) SELECT 1,character_id FROM characters')
            db.execute('INSERT INTO guild_members SELECT character_id,1,1 FROM characters')
        events = ENTER + [menu(1), click('community:guild'), dict(type='wait_server'), shot('guild-menu'),
                          click('guild:close'), menu(1), click('community:friends'),
                          click('game-window:community:tab:1'), dict(type='wait_server'), shot('guild-tab'),
                          click('guild:close')]
        cp = self.ui(events)[0]['checkpoints']
        for name in ('guild-menu', 'guild-tab'):
            self.assertIn('guild:row:0', cp[name]['control_names'])
            self.assertNotIn('game-window:community:close', cp[name]['control_names'])

    def test_contents(self):
        """切换拍卖行页签并关闭，决斗场只查询频道，未选频道时不切换。"""
        events = ENTER.copy()
        for row in ('pvp', 'war', 'auction'):
            events += [menu(2), click('contents:' + row)]
            if row == 'pvp':
                events += [dict(type='wait_status', control='game-window:pvp:channel:51')]
            events += [shot(row)]
            if row == 'auction':
                events += [click('game-window:auction:name'), dict(type='text', text='太刀'),
                           save('typed'), click('game-window:auction:reset'), save('reset'),
                           click('game-window:auction:tab:1'), dict(type='wait_server'), shot('records')]
            events += [click('war:level:close' if row == 'war' else 'game-window:' + row + ':close')]
        result, _ = self.ui(events)
        self.assertIn('game-window:auction:record:0', result['checkpoints']['records']['control_names'])
        for name, value in [('typed', '太刀'), ('reset', '')]:
            state = result['checkpoints'][name]
            controls = dict(zip(state['control_names'], state['ui']['states']))
            self.assertEqual(controls['game-window:auction:name']['editor']['text'], value)
            self.assertFalse(controls['game-window:auction:search']['disabled'])
            self.assertFalse(controls['game-window:auction:action:0']['disabled'])
        self.assertEqual(result['flow']['page'], 'town')

    def test_service(self):
        """商城沿用正式退出控件，新手教程列表与说明可分别关闭。"""
        events = ENTER + [menu(3), click('service:shop'), shot('shop'), click('cash:exit'),
                          menu(3), click('service:tutorial'), shot('tutorial'),
                          click('game-window:tutorial:row:0'), shot('explain'),
                          click('game-window:explain:close'), click('game-window:tutorial:close')]
        result, _ = self.ui(events)
        self.assertIn('game-window:explain:line:0', result['checkpoints']['explain']['control_names'])

    def test_enchanter(self):
        """附魔师走附魔列表与背包，未选卡无确认请求。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('INSERT INTO character_expert_recipes SELECT character_id,2600157 FROM characters')
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability,avatar_sockets,expires_at) '
                       'SELECT character_id,0,137,3639,1,0,?,0 FROM characters', (b'',))
        self.check_expert(1)

    def test_alchemist(self):
        """炼金术师复用原有的生产窗口。"""
        self.check_expert(2)

    def test_puppeteer(self):
        """控偶师从 HUD 进入相应生产窗口。"""
        self.check_expert(4)

    def test_disjoint(self):
        """分解师进入摆摊设置，关闭时不提交开店。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_expert_jobs SELECT character_id,3,0 FROM characters')
            db.execute('INSERT INTO character_disjoint_machines SELECT character_id,1,299 FROM characters')
        events = ENTER + [menu(0), click('myinfo:expert'), shot('expert-3'),
                          click('disjoint:cancel'), save('closed')]
        setup = [menu(0), click('myinfo:expert'), click('disjoint:title'),
                 dict(type='text', text='分解'), click('disjoint:fee'), dict(type='text', text='1'),
                 click('disjoint:ok'), opts.pointer(165, 305)]
        events += setup + [dict(type='tick', milliseconds=2100), shot('placing'),
                           dict(type='right_mouse', down=True), dict(type='right_mouse', down=False),
                           save('cancelled')]
        events += setup + point(165, 305) + [dict(type='wait_server'), shot('placed')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertIn('disjoint:title', cp['expert-3']['control_names'])
        self.assertNotIn('disjoint:title', cp['closed']['control_names'])
        self.assertNotIn('disjoint:title', cp['placing']['control_names'])
        self.assertTrue(cp['placing']['ui']['cursor']['visible'])
        self.assertFalse(any(key.startswith('disjoint:enter:') for key in cp['cancelled']['control_names']))
        self.assertTrue(any(key.startswith('disjoint:enter:') for key in cp['placed']['control_names']))

    def check_expert(self, job):
        """从正式选角消息装入副职业。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_expert_jobs SELECT character_id,?,0 FROM characters', (job,))
        name = f'expert-{job}'
        events = ENTER + [menu(0), click('myinfo:expert'), shot(name)]
        if job == 1:
            events += [click('expert:recipe:2600157'), shot('card'), click('enchant:cancel')]
        events += [click('game-window:expert:close'), save('closed')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertIn('expert:header', cp[name]['control_names'])
        self.assertNotIn('expert:header', cp['closed']['control_names'])
        if job == 1:
            self.assertIn('game-window:inventory:close', cp[name]['control_names'])
            self.assertIn('enchant:equipment slot', cp[name]['control_names'])
            self.assertNotIn('enchant:accept', cp['card']['control_names'])
            self.assertNotIn('enchant:close', cp['closed']['control_names'])

    def test_exit(self):
        """只让临时离屏实例走原有退出请求。"""
        result, _ = self.ui(ENTER + [menu(4), click('system:exit')])
        self.assertTrue(result['flow']['close_requested'])

    def test_dungeon(self):
        """副本中只允许打开对应窗口，菜单地图复用 92 号窗，回城由会话确认。"""
        from test_dungeon_session import gate_events
        events = gate_events() + [click('worldmap-start'), dict(type='wait_server'),
            dict(type='tick', milliseconds=1000), dict(type='wait_server'),
            dict(type='tick', milliseconds=2400), menu(1), save('social'), menu(2), save('activities'),
            menu(3), save('services'), menu(0), save('personal'), click('myinfo:map'), shot('dungeon'),
            click('game-window:dungeon-map:close'), menu(4), save('return'), click('system:town'),
            dict(type='wait_server')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        for name, key in [('social', 'community:party'), ('activities', 'contents:auction'),
                          ('services', 'service:shop'), ('personal', 'myinfo:expert'),
                          ('return', 'system:channel')]:
            state = cp[name]
            self.assertTrue(state['ui']['states'][state['control_names'].index(key)]['disabled'])
        self.assertIn('dungeon-map-player', cp['dungeon']['control_names'])
        self.assertEqual(result['flow']['page'], 'town')


class NavigationResources(unittest.TestCase):
    """用独立解码和 Rust 只读工具核对窗口实际引用的 IMG。"""

    def test_original_dispatch(self):
        """隔离执行原 954010，停在每行的第一条业务指令，避免执行外部服务。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_ESP
        original = OriginalGameWindows()
        targets = [
            (0x95403B, 0x95405D, 0x95407F, 0x954150, 0x95416E, 0x954190, 0x95415F, 0x9541F2),
            (0x954299, 0x9542BE, 0x9542E3, 0x954306, 0x95433A, 0x95436E, 0x9543A2, 0x9543C7, 0x954423),
            (0x954476, 0x954462, 0x954450),
            (0x95453C, 0x954493, 0x95450B, 0x95455C),
            (0x954581, 0x954585, 0x9545A8, 0x9545DA, 0x9545F9, 0x954765),
        ]
        for group, rows in enumerate(targets):
            for row, target in enumerate(rows):
                original.write(original.stack, original.stop, group, row)
                original.cpu.reg_write(UC_X86_REG_ESP, original.stack)
                original.cpu.emu_start(0x954010, target, count=24)
                self.assertEqual(original.cpu.reg_read(UC_X86_REG_EIP), target, (group, row))

    def test_original_tracking(self):
        """在原 989280 中切换复选框，停在刷新提示、读取上限词条或取消追踪边界。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_ESP, UC_X86_REG_ECX
        original = OriginalGameWindows()
        cpu = original.cpu
        panel, quests, active, tracked, boxes = [original.manager + 0x1000*i for i in range(5)]
        original.write(0x108C70C, quests)
        original.write(quests + 8, active, active + 4*12)
        original.write(quests + 0x194, tracked, tracked, tracked + 4*4)
        original.write(panel + 0xF8, boxes, boxes + 4*4)
        self.assertEqual(original.read(0x1059A60), 3)
        for i in range(4):
            control = boxes + (i+1)*256
            quest = active + (i+1)*1024
            original.write(boxes + 4*i, control)
            original.write(active + 12*i, quest)
            original.write(quest, 101+i)
            original.write(control+12, i+1, 0x101)
        for i, stop in enumerate([0x552420, 0x552420, 0x552420, 0x989365, 0x553D50]):
            row = i if i < 4 else 1
            original.write(0x107F0A0, row + 1)
            original.write(boxes + (row+1)*256 + 0xC4, int(i < 4))
            original.write(original.stack, original.stop)
            cpu.reg_write(UC_X86_REG_ECX, panel)
            cpu.reg_write(UC_X86_REG_ESP, original.stack)
            cpu.emu_start(0x989280, stop, count=2000)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), stop)
            if i < 3:
                self.assertEqual(original.read(tracked + i*4), 101+i)
            elif i == 3:
                self.assertEqual(original.read(boxes + 4*256 + 0xC4), 0)
                self.assertEqual(original.read(cpu.reg_read(UC_X86_REG_ESP)), 42137)
            else:
                self.assertEqual(original.read(cpu.reg_read(UC_X86_REG_ESP)+4), 102)

    def test_packed_images(self):
        """精简包只保留十份 IMG，目录、名称、顺序和正文均与 Citris-60 对照。"""
        import json
        import subprocess
        from reference_npk import filename_key, read_index, sha256
        from version_manifest import load_sources

        output = opts.characters.ROOT / 'dnf-client'
        client = load_sources()['client']
        key_data = filename_key(opts.characters.ROOT/'raw-exe/DNF.exe')
        tool = opts.characters.CLIENT.with_name('npk-tool' + opts.characters.CLIENT.suffix)
        manifest = json.loads((output/'navigation-resources.json').read_bytes())
        needed = {'sprite/interface/'+name+'.img' for name in (
            'globalnavigation/myinfomenu', 'globalnavigation/communitymenu',
            'globalnavigation/contentsmenu', 'globalnavigation/servicemenu',
            'auctionwindow', 'quest/questguide', 'community_comrade', 'newwindowui/favornpcface',
            'minimap_minimap_town', 'pvp/pvp_channel_window')}
        # 城镇地图在原目录有同名 IMG，复用打包器记录的最终来源，逐份核对正文。
        self.assertEqual(set(manifest['image_candidates']), needed)
        owners = {name: rows[-1]['source'] for name, rows in manifest['image_candidates'].items()}
        actual = []
        for package in manifest['packages']:
            source, packed = client/package['source'], output/package['output']
            self.assertEqual(sha256(source), package['source_sha256'])
            self.assertEqual(sha256(packed), package['sha256'])
            with source.open('rb') as before, packed.open('rb') as after:
                entries = read_index(before, source.stat().st_size, key_data)
                selected = [e for e in entries if owners.get(e['path'].lower()) == package['source']]
                kept = read_index(after, packed.stat().st_size, key_data)
                rust = json.loads(subprocess.check_output([tool, 'list', packed]))
                for old, new, check in zip(selected, kept, rust, strict=True):
                    self.assertEqual((old['path'], new['path']), (check['path'], check['path']))
                    before.seek(old['offset'])
                    after.seek(new['offset'])
                    self.assertEqual(before.read(old['bytes']), after.read(new['bytes']))
                    actual.append(new['path'].lower())
        self.assertCountEqual(actual, needed)
