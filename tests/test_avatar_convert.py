"""使用真实的永久装扮脚本和原版 215 命令验证达芙妮装扮转换。"""
import mysql_database
import struct
import unittest
from contextlib import closing
import test_npc
import test_town_presence


class AvatarConvert(unittest.TestCase):
    """测试角色只有两件不同镶嵌栏的帽子。"""
    setUp,tearDown=test_npc.NpcSession.setUp,test_npc.NpcSession.tearDown
    start,stop=test_npc.NpcSession.start,test_npc.NpcSession.stop
    peer,seed=test_npc.NpcSession.peer,test_npc.NpcSession.seed

    ui=test_npc.NpcSession.ui

    def test_windows(self):
        """西海岸点击达芙妮，取消后再次选同一件装扮，确认后显示实际徽章。"""
        self.seed([(1,0,39000,1,1,bytes(30),0)]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db,db:
            db.execute("INSERT INTO character_area SELECT character_id,3,2,474,234,5 FROM characters")
            db.execute("UPDATE characters SET level=20")
            db.execute("INSERT INTO dungeon_permissions SELECT character_id,2,1 FROM characters")
        click=test_npc.click
        walk=test_town_presence.walk
        actions=test_npc.ENTER+test_npc.enter_street()+walk('Down',630)+walk('Right',8200)
        actions+=click(182,217)+[dict(type='click',control='npc:convert')]
        actions+=click(360,282)+[dict(type='click',control='convert:cancel')]
        actions+=click(360,282)+[dict(type='click',control='convert:accept'),dict(type='wait_server'),
                                dict(type='checkpoint',name='awards')]
        controls=self.ui(actions,'daphne')[0]['checkpoints']['awards']['control_names']
        self.assertIn('convert:icon:0',controls)
        self.assertNotIn('inventory:avatar-item:0',controls)

    def test_convert(self):
        """无孔按部位、有孔按孔色。错号、错槽和二次领取均不能获得徽章。"""
        sockets=struct.pack('<HIHI',1,0,1,0)+bytes(18)
        p=self.seed([(1,0,39000,1,1,bytes(30),0),(1,1,39000,1,1,sockets,0)])
        test_town_presence.TownPresence.select(self,p,0)
        for slot,key in [(0,39001),(3,39000)]:
            p.send(215,struct.pack('<HI',slot,key))
            self.assertEqual(p.receive(),(1,215,bytes([0,17])))
        results={}
        for slot in range(2):
            cmd=struct.pack('<HI',slot,39000)
            p.send(215,cmd)
            kind,op,removed=p.receive()
            self.assertEqual((kind,op,removed[:9]),(0,14,struct.pack('<BHHI',1,1,slot,0xffffffff)))
            self.assertEqual(p.receive()[:2],(0,14))
            kind,op,body=p.receive()
            self.assertEqual((kind,op,body[:3]),(1,215,struct.pack('<BH',1,slot)))
            rows=list(struct.iter_unpack('<BII',body[5:]))
            self.assertEqual(len(rows),struct.unpack_from('<H',body,3)[0])
            self.assertTrue(rows)
            for pos,key,n in rows:
                self.assertGreaterEqual(pos,169)
                results[pos]=(key,n)
            p.send(215,cmd)
            self.assertEqual(p.receive(),(1,215,bytes([0,17])))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual([(s,key,n) for s,key,n in db.execute('SELECT slot,item_id,additional FROM character_items ORDER BY slot')],[(s,*results[s]) for s in sorted(results)])
