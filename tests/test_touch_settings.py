"""从屏幕齿轮进入触控设置，回放拖放、角色存档、技能环与独立技能键的混用。"""
import json
from contextlib import closing
import sqlite3
import unittest

import test_mobile_touch as mobile

RIGHT = mobile.RIGHT
GEAR = (RIGHT - 224,34)
STICK = mobile.STICK
RING = (RIGHT - 214,308)
RING_UP = (RING[0], RING[1] - 124 * 26 // 100)
SECOND_RIGHT = (RIGHT - 155 + 86 * 26 // 100, 199)
SINGLE = (330, 255)
SAVE = (603,28)
CANCEL = (549,28)
ARRANGE = (488,102)
BACK = (507,392)


def tap(p):
    """点按原始屏幕坐标，按下沿和抬起沿都经正式触点分派。"""
    return [mobile.touch(15, 'start', p), mobile.touch(15, 'end', p)]


def drag(p,q,cancel=False):
    """验证跨越 UI 范围后的捕获，取消不得保留未完成的位移。"""
    return [mobile.touch(16, 'start', p), mobile.touch(16, 'move', q),
            mobile.touch(16, 'cancel' if cancel else 'end', q)]


class TouchSettings(unittest.TestCase):
    """只在临时角色配置目录读写。"""
    setUp = mobile.MobileWorld.setUp
    start = mobile.MobileWorld.start
    stop = mobile.MobileWorld.stop
    tearDown = mobile.MobileWorld.tearDown
    peer = mobile.MobileWorld.peer
    create = mobile.MobileWorld.create

    def asura(self):
        """为临时角色装入十二个普通和扩展快捷槽，第一环上方为可蓄力的邪光斩。"""
        peer = self.peer()
        peer.roster()
        peer.create('阿修罗')
        peer.close()
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
            role, = db.execute('SELECT character_id FROM characters WHERE name=?', ('阿修罗',)).fetchone()
            db.execute('UPDATE characters SET level=60,grow_type=4 WHERE character_id=?', (role,))
            db.execute('DELETE FROM character_skill_slots WHERE character_id=?', (role,))
            for slot, skill in enumerate([50, 22, 20, 21, 46, 58, 5, 65, 52, 64, 16, 25]):
                db.execute('INSERT OR REPLACE INTO character_skills VALUES(?,?,1)',
                           (role, skill))
                db.execute('INSERT INTO character_skill_slots VALUES(?,?,?)',
                           (role, skill, slot if slot < 6 else slot + 210))
            for skill in (47, 51):
                db.execute('INSERT OR REPLACE INTO character_skills VALUES(?,?,1)',
                           (role, skill))
            for i, item in enumerate([1000, 1001, 1002, 1003, 1004, 1005]):
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                           'VALUES(?,0,?,?,?,0)', (role, 3+i, item, i+1))

    def test_four_skills(self):
        """四个方向均取真实的角色技能。边移动边选技、跨扇区、回中、满蓄和释放独立判定。"""
        self.asura()
        x,y=RING
        events=mobile.session.gate_events()+mobile.LORIEN+[
            mobile.stick('start'),mobile.stick('move',21,72),*mobile.advance(448),
            mobile.stick('move',16,72),*mobile.advance(400),mobile.save('travel'),
            mobile.touch(7,'start',RING),mobile.touch(7,'move',(x+39,y)),
            *mobile.advance(16),mobile.save('east'),
            mobile.touch(7,'move',(x+39,y+40)),mobile.save('diagonal'),
            mobile.touch(7,'move',(x,y+39)),mobile.save('south'),
            mobile.touch(7,'move',(x-39,y)),mobile.save('west'),
            mobile.touch(7,'move',RING),mobile.touch(7,'end',RING),
            mobile.stick('end'),*mobile.advance(208),mobile.save('three-rings',self.root),
            mobile.touch(8,'start',RING),mobile.touch(8,'move',(x,y-39)),*mobile.advance(976),
            mobile.save('asura-charge',self.root),*mobile.advance(760),mobile.save('asura-full',self.root),
            mobile.touch(8,'end',RING),*mobile.advance(176),mobile.save('asura-release',self.root)]
        states=mobile.play(self.root,events,self.address)
        pad={k:v['touch_pad'] for k,v in states.items()}
        rings=pad['three-rings']['rings']
        self.assertEqual(len(rings),3)
        self.assertEqual([s['id'] for s in rings[0]['slots']],[50,22,20,21])
        self.assertEqual(pad['east']['mode'],'run')
        for key,direction in [('east',1),('diagonal',1),('south',2),('west',3)]:
            self.assertEqual(pad[key]['rings'][0]['selected'],direction,key)
        self.assertEqual(pad['diagonal']['haptic'],pad['east']['haptic'])
        self.assertEqual(states['travel']['dungeon']['mp'],states['three-rings']['dungeon']['mp'])
        self.assertTrue(pad['asura-full']['rings'][0]['full'])
        self.assertGreater(pad['asura-release']['rings'][0]['slots'][0]['remaining_ms'],0)

    def test_layout(self):
        """调整后换角重进，保持布局和槽位顺序。编辑中不发动角色动作。"""
        self.create()
        desired=(STICK[0]+25,STICK[1]-20)
        steps=mobile.ENTER+[
            mobile.save('town-base',self.root),*tap(GEAR),mobile.save('edit',self.root),
            *tap((128,103)),mobile.save('left'),*tap((169,103)),mobile.save('up'),
            *tap((210,103)),mobile.save('down'),*tap((251,103)),mobile.save('right'),
            *drag(RING,mobile.ATTACK),mobile.save('conflict',self.root),
            *tap(SAVE),mobile.save('refused'),*tap(CANCEL),mobile.save('cancelled'),
            *tap(GEAR),*drag(STICK,desired,True),mobile.save('lost'),
            *drag(STICK,desired),*tap((165,65)),*tap((455,65)),*tap((318,104)),
            mobile.save('changed',self.root),*tap(ARRANGE),mobile.save('arrange',self.root),
            *tap((126,126)),*tap((254,126)),*tap(BACK),*tap(SAVE),
            mobile.save('saved',self.root),mobile.MENU,dict(type='click',control='system:character'),
            mobile.WAIT,dict(type='click',control='character-0'),dict(type='key', key='Enter'),
            mobile.WAIT,mobile.save('restored'),
        ]
        states=mobile.play(self.root,steps,self.address)
        pad={k:v['touch_pad'] for k,v in states.items()}
        self.assertIsNotNone(pad['edit']['editing'])
        self.assertFalse(pad['edit']['editing']['conflict'])
        # 逐个检查旧微调按钮，避免相反方向的偏移刚好抵消。
        for key in ('left','up','down','right'):
            self.assertEqual(pad[key]['settings'],pad['edit']['settings'],key)
            self.assertEqual(pad[key]['circles'],pad['edit']['circles'],key)
        for k in ['conflict','refused']:
            self.assertTrue(pad[k]['editing']['conflict'])
        self.assertIsNone(pad['cancelled']['editing'])
        self.assertEqual(pad['lost']['center'],list(STICK))
        self.assertEqual(pad['changed']['center'],list(desired))
        self.assertTrue(pad['arrange']['editing']['assigning'])
        settings=pad['saved']['settings']
        self.assertEqual(settings['controls'][0],[25,-20,96,60])
        self.assertFalse(settings['buzz'])
        self.assertEqual(settings['order'][:4],[1,0,2,3])
        self.assertEqual(pad['restored']['settings'],settings)
        self.assertIsNone(pad['restored']['editing'])
        self.assertEqual(pad['restored']['center'],list(desired))
        self.assertEqual(states['town-base']['town']['player']['axes'],states['saved']['town']['player']['axes'])
        config = self.root / 'DNF.cfg'
        entries = config.read_text('utf-16')
        profile=[v for v in entries.splitlines() if v.startswith('LOCAL TOUCH V1=')]
        self.assertEqual(len(profile),1)
        self.assertEqual(json.loads(profile[0].split('=',1)[1]),settings)

        # 用旧版触控设置重新登录，已有的拖动、振动和编排必须原样生效。
        legacy = {k: v for k, v in settings.items() if k not in ('detached', 'buff', 'buff_hidden')}
        config.write_text(entries.replace(profile[0], 'LOCAL TOUCH V1=' + json.dumps(legacy)), 'utf-16')
        old = mobile.play(self.root, mobile.ENTER + [mobile.save('legacy')], self.address)
        self.assertEqual(old['legacy']['touch_pad']['settings'], settings)

    def test_buff_layout(self):
        """仅调整第二技能键，重登后验证独立位置、大小、透明度和可恢复的隐藏状态。"""
        self.create()
        tab, toggle = (447, 27), (582, 103)
        moved = (mobile.BUFF[0] + 12, mobile.BUFF[1] - 2)
        steps = mobile.ENTER + [
            *tap(GEAR), mobile.save('initial'), *drag(mobile.BUFF, moved),
            *tap((165, 65)), *tap((455, 65)), mobile.save('buff-layout', self.root),
            *tap(toggle), mobile.save('hidden'), *tap(SAVE), mobile.save('saved'),
        ]
        states = mobile.play(self.root, steps, self.address)
        pads = {k: v['touch_pad'] for k, v in states.items()}
        edited = pads['buff-layout']
        self.assertEqual(edited['buff'], list(moved))
        self.assertEqual(edited['settings']['buff'], [12, -2, 96, 60])
        self.assertEqual(edited['skill'], pads['initial']['skill'])
        self.assertIsNone(pads['hidden']['buff'])
        self.assertTrue(pads['saved']['settings']['buff_hidden'])
        restored = mobile.play(self.root, mobile.ENTER + [
            *tap(GEAR), mobile.save('reopened'), *tap(tab), *tap(toggle), mobile.save('shown'),
            *tap(SAVE), mobile.save('committed')], self.address)
        self.assertIsNone(restored['reopened']['touch_pad']['buff'])
        self.assertEqual(restored['shown']['touch_pad']['buff'], list(moved))
        self.assertEqual(restored['committed']['touch_pad']['settings'], edited['settings'])

    def test_detached_layout(self):
        """从技能环拖出、移动和调整独立键，取消、重叠或放弃编辑均不得提交意外位置。"""
        self.asura()
        moved = (305, 318)
        steps = mobile.ENTER + [
            *tap(GEAR), mobile.save('initial'),
            *drag(RING_UP, SINGLE, True), mobile.save('cancel-drag'),
            *drag(RING_UP, mobile.ATTACK), mobile.save('overlap'),
            *drag(RING_UP, SINGLE), mobile.save('split', self.root),
            *tap(CANCEL), mobile.save('discard'),
            *tap(GEAR), *drag(RING_UP, SINGLE), *drag(SINGLE, moved),
            *tap((165, 65)), *tap((455, 65)), mobile.save('moved', self.root),
            *drag(moved, SINGLE, True), mobile.save('cancel-move'),
            *drag(moved, mobile.ATTACK), mobile.save('blocked-move'),
            *tap(SAVE), mobile.save('saved'),
        ]
        states = mobile.play(self.root, steps, self.address)
        pad = {k: v['touch_pad'] for k, v in states.items()}
        initial = pad['initial']['settings']
        self.assertEqual(initial['detached'], [None] * 12)
        for key in ('cancel-drag', 'overlap', 'discard'):
            self.assertEqual(pad[key]['settings'], initial, key)
        self.assertIsNone(pad['discard']['editing'])
        self.assertIsNotNone(pad['split']['settings']['detached'][0])
        saved = pad['saved']['settings']
        self.assertIsNone(pad['saved']['editing'])
        self.assertEqual(saved['detached'][0][2:], [96, 60])
        self.assertEqual(saved['detached'][1:], [None] * 11)
        self.assertEqual(saved['controls'], initial['controls'])
        self.assertEqual(saved['order'], initial['order'])
        for key in ('moved', 'cancel-move', 'blocked-move'):
            self.assertEqual(pad[key]['settings'], saved, key)
            self.assertFalse(pad[key]['editing']['conflict'], key)

        # 重启离屏客户端，从同一角色的配置恢复，进图后同时检查环和独立键。
        events = mobile.session.gate_events() + mobile.LORIEN + [mobile.save('restored', self.root)]
        restored = mobile.play(self.root, events, self.address)['restored']['touch_pad']
        self.assertEqual(restored['settings'], saved)
        self.assertEqual(len(restored['singles']), 1)
        button = restored['singles'][0]
        self.assertEqual(button['geometry'][:2], list(moved))
        self.assertEqual(button['slots'][0]['id'], 50)
        self.assertIsNone(restored['rings'][0]['slots'][0])
        self.assertEqual([s['id'] for s in restored['rings'][0]['slots'][1:]], [22, 20, 21])

    def test_detached_exchange(self):
        """拖回已用方向时互换两个技能，拖回空位时收回独立键，十二个快捷槽不能丢失或重复。"""
        self.asura()
        events = mobile.session.gate_events() + mobile.LORIEN + [
            mobile.save('before'), *tap(GEAR), *drag(RING_UP, SINGLE),
            *drag(SINGLE, SECOND_RIGHT), *tap(SAVE), mobile.save('exchanged', self.root),
            *tap(GEAR), *drag(SINGLE, RING_UP), *tap(SAVE), mobile.save('joined', self.root),
        ]
        states = mobile.play(self.root, events, self.address)
        pad = {k: v['touch_pad'] for k, v in states.items()}
        swapped = pad['exchanged']
        self.assertIsNone(swapped['rings'][0]['slots'][0])
        self.assertEqual(swapped['rings'][1]['slots'][1]['id'], 50)
        self.assertEqual(swapped['singles'][0]['slots'][0]['id'], 58)
        joined = pad['joined']
        self.assertEqual(joined['settings']['detached'], [None] * 12)
        self.assertEqual(joined['singles'], [])
        self.assertEqual(joined['rings'][0]['slots'][0]['id'], 58)
        self.assertEqual(joined['rings'][1]['slots'][1]['id'], 50)
        for key in ('before', 'exchanged', 'joined'):
            groups = pad[key]['rings'] + pad[key]['singles']
            slots = [s['index'] for group in groups for s in group['slots'] if s]
            self.assertEqual(sorted(slots), list(range(12)), key)
            self.assertEqual(states[key]['dungeon']['mp'], states['before']['dungeon']['mp'])

    def test_detached_picker(self):
        """编排页能拖动换位、自动放置多个独立键，并可单独收回或恢复默认编排。"""
        self.asura()
        first, second = (126, 126), (254, 126)
        toggle, quick = (320, 392), (582, 103)
        events = mobile.session.gate_events() + mobile.LORIEN + [
            *tap(GEAR), *tap(RING_UP), mobile.save('ring-selected', self.root),
            *tap(quick), mobile.save('quick-split', self.root), *tap(quick), mobile.save('returned'),
            *tap(ARRANGE), *tap(first), *tap(toggle), mobile.save('auto'), *tap(quick),
            *tap(ARRANGE), *drag(first, second), *tap(first), *tap(toggle),
            *tap(ARRANGE), *tap(second), *tap(toggle), *tap(SAVE), mobile.save('pair', self.root),
            *tap(GEAR),
        ]
        for pos in range(2, 12):
            events += tap(ARRANGE) + tap((126 + pos % 4 * 127, 126 + pos // 4 * 88)) + tap(toggle)
        events += [
            *tap(SAVE), mobile.save('all-buttons', self.root),
            *tap(GEAR), *tap(ARRANGE), *tap((120, 392)), *tap(BACK), *tap(SAVE),
            mobile.save('default'),
        ]
        states = mobile.play(self.root, events, self.address)
        self.assertEqual(states['ring-selected']['touch_pad']['settings']['detached'], [None] * 12)
        for key in ('quick-split', 'auto'):
            self.assertIsNotNone(states[key]['touch_pad']['settings']['detached'][0], key)
            self.assertFalse(states[key]['touch_pad']['editing']['conflict'], key)
        self.assertEqual(states['returned']['touch_pad']['settings']['detached'], [None] * 12)
        pair = states['pair']['touch_pad']
        self.assertIsNone(pair['editing'])
        self.assertEqual([s['slots'][0]['id'] for s in pair['singles']], [22, 50])
        self.assertEqual(pair['rings'][0]['slots'][:2], [None, None])
        (x, y, d), (u, v, w) = [s['geometry'] for s in pair['singles']]
        self.assertGreaterEqual(4 * ((x - u)**2 + (y - v)**2), (d + w)**2)
        buttons = states['all-buttons']['touch_pad']
        self.assertIsNone(buttons['editing'])
        self.assertFalse(any(slot for r in buttons['rings'] for slot in r['slots']))
        self.assertEqual(sorted(k['slots'][0]['index'] for k in buttons['singles']), list(range(12)))
        self.assertEqual(states['all-buttons']['dungeon']['mp'], states['pair']['dungeon']['mp'])
        default = states['default']['touch_pad']
        self.assertEqual(default['settings']['order'], list(range(12)))
        self.assertEqual(default['singles'], [])
        self.assertEqual([s['id'] for s in default['rings'][0]['slots']], [50, 22, 20, 21])

    def test_detached_charge(self):
        """混用时原环仍可选技，独立键按下即蓄力，满蓄松手只释放一次，冷却期间不能重发。"""
        self.asura()
        right = (RING[0] + 40, RING[1])
        events = mobile.session.gate_events() + mobile.LORIEN + [
            *tap(GEAR), *drag(RING_UP, SINGLE), *tap(SAVE), mobile.save('ready'),
            mobile.touch(7, 'start', RING), mobile.touch(7, 'move', right), mobile.save('ring'),
            mobile.touch(7, 'cancel', right), mobile.touch(8, 'start', SINGLE),
            *mobile.advance(80), mobile.save('cast'), *mobile.advance(720), mobile.save('charge'),
            *mobile.advance(928), mobile.save('full', self.root),
            mobile.touch(8, 'end', SINGLE), *mobile.advance(176), mobile.save('released', self.root),
            *mobile.advance(1152), mobile.save('cooldown'), *tap(SINGLE),
            *mobile.advance(64), mobile.save('blocked'),
        ]
        states = mobile.play(self.root, events, self.address)
        self.assertEqual(states['ring']['touch_pad']['rings'][0]['selected'], 1)
        buttons = {key: states[key]['touch_pad']['singles'][0]
                   for key in ('ready', 'cast', 'charge', 'full', 'released', 'cooldown')}
        cost = buttons['ready']['slots'][0]['mp']
        self.assertTrue(buttons['ready']['slots'][0]['charge'])
        self.assertTrue(buttons['cast']['pressed'])
        self.assertEqual(states['cast']['dungeon']['state'], 'JobSpecific(27)')
        self.assertEqual(states['ready']['dungeon']['mp'] - states['cast']['dungeon']['mp'], cost)
        self.assertGreater(buttons['charge']['progress'], 0.)
        self.assertLess(buttons['charge']['progress'], 1.)
        self.assertTrue(buttons['full']['full'])
        self.assertFalse(buttons['released']['pressed'])
        self.assertGreater(states['released']['dungeon']['frame'], 0)
        cooldown = buttons['cooldown']['slots'][0]
        self.assertEqual(cooldown['reason'], 'cooldown')
        blocked = states['blocked']['touch_pad']['singles'][0]['slots'][0]
        self.assertEqual(blocked['remaining_ms'], cooldown['remaining_ms'] - 64)
        # 阿修罗会自然回蓝。再次点击不能扣蓝，也不得重置冷却或进入施放动作。
        self.assertGreaterEqual(states['blocked']['dungeon']['mp'], states['cooldown']['dungeon']['mp'])
        self.assertEqual(states['blocked']['dungeon']['state'], 'Standing')
        self.assertEqual(states['blocked']['touch_pad']['haptic'], states['cooldown']['touch_pad']['haptic'])

    def test_detached_tap(self):
        """空位不生成战斗键。独立鬼斩立即抬手仍可释放，冷却中按下再取消不能重发。"""
        self.create()
        empty = (RING[0] - 124 * 26 // 100, RING[1])
        events = mobile.session.gate_events() + mobile.LORIEN + [
            *tap(GEAR), *drag(RING_UP, SINGLE), *drag(empty, (205, 310)), *tap(SAVE),
            mobile.save('ready'), *tap(SINGLE), *mobile.advance(176), mobile.save('hit', self.root),
            mobile.touch(8, 'start', SINGLE), mobile.touch(8, 'cancel', SINGLE),
            *mobile.advance(32), mobile.save('cancelled'),
        ]
        states = mobile.play(self.root, events, self.address)
        self.assertEqual(len(states['ready']['touch_pad']['singles']), 1)
        self.assertIsNone(states['ready']['touch_pad']['settings']['detached'][3])
        slot = states['ready']['touch_pad']['singles'][0]['slots'][0]
        self.assertEqual(slot['id'], 5)
        self.assertEqual(states['ready']['dungeon']['mp'] - states['hit']['dungeon']['mp'], slot['mp'])
        self.assertTrue(states['hit']['dungeon']['motion'].endswith('/hardattack.ani'))
        hit = states['hit']['touch_pad']['singles'][0]
        cancelled = states['cancelled']['touch_pad']['singles'][0]
        self.assertFalse(hit['pressed'])
        self.assertFalse(cancelled['pressed'])
        self.assertEqual(cancelled['slots'][0]['remaining_ms'], hit['slots'][0]['remaining_ms'] - 32)

    def test_battle(self):
        """战斗中编排后，实际快捷槽跟随新扇区。关闭振动仍可选中并出招。"""
        self.create()
        point=(RING[0]+40,RING[1])
        events=mobile.session.gate_events()+mobile.LORIEN+[
            mobile.save('battle-start',self.root),*tap(GEAR),mobile.save('battle-edit',self.root),
            *tap((318,104)),*tap(ARRANGE),*tap((126,126)),*tap((254,126)),*tap(BACK),*tap(SAVE),
            mobile.save('battle-rebound'),mobile.touch(9,'start',RING),mobile.touch(9,'move',point),
            mobile.save('battle-selected',self.root),mobile.touch(9,'end',point),*mobile.advance(80),
            mobile.save('battle-fired',self.root)]
        states=mobile.play(self.root,events,self.address)
        before=states['battle-start']
        edit=states['battle-edit']['touch_pad']
        self.assertTrue(edit['blocked'])
        self.assertIsNotNone(edit['editing'])
        after=states['battle-selected']['touch_pad']
        self.assertEqual(after['rings'][0]['selected'],1)
        self.assertEqual(after['rings'][0]['slots'][1]['id'],before['touch_pad']['rings'][0]['slots'][0]['id'])
        self.assertEqual(after['haptic'],[0,0])
        self.assertLess(states['battle-fired']['dungeon']['mp'],before['dungeon']['mp'])


if __name__=='__main__':
    unittest.main()
