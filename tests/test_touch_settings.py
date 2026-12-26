"""从屏幕齿轮进入真实触控设置，回放拖放、透明度、尺寸、角色存档和技能编排。"""
import json
from contextlib import closing
import sqlite3
import unittest

import test_mobile_touch as mobile

RIGHT = 640 + mobile.INSET
GEAR = (RIGHT - 224,34)
STICK = mobile.STICK
RING = (RIGHT - 214,308)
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

    def test_four_skills(self):
        """四个方向均取真实的角色技能。边移动边选技、跨扇区、回中、满蓄和释放独立判定。"""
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
        entries=(self.root/'DNF.cfg').read_text('utf-16').splitlines()
        profile=[v for v in entries if v.startswith('LOCAL TOUCH V1=')]
        self.assertEqual(len(profile),1)
        self.assertEqual(json.loads(profile[0].split('=',1)[1]),settings)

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
