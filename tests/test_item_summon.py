"""用原 PVF、临时角色和独立频道校验物品召唤、扣料和通关经验。"""
from contextlib import closing
import json
import os
import sqlite3
import struct
import subprocess
import unittest

import test_consumable_recovery as recovery
import test_dungeon_battle
from test_characters import ROOT
from reference_dungeon_exe import DungeonMachine, loading_data


class Channel(unittest.TestCase):
    """只使用临时频道与临时角色，结束时回收本用例数据库。"""
    for method in ('setUp','start','stop','tearDown','peer','create','ui','loading_peer'):
        locals()[method] = getattr(recovery.RecoveryChannel,method)

    def test_shortcuts(self):
        """同一局由快捷键实际使用怪物、人偶、德利拉和经验药，核对客户端与频道。"""
        self.create()
        rows=[(3,1015,1),(4,1145,1),(5,2600154,1),(6,7559,1),(73,3035,1)]
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
            db.execute('UPDATE characters SET level=50')
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                           'SELECT character_id,0,?,?,? FROM characters',rows)
        events=recovery.dungeon.gate_events()
        events += [dict(type='click', control='worldmap-dungeon-0'), dict(type='wait_server'),
                   dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                   dict(type='tick', milliseconds=2400), dict(type='tick', milliseconds=16),
                   dict(type='wait_server'), dict(type='tick', milliseconds=16)]
        for number in range(1,5):
            name='Digit'+str(number)
            events += [recovery.key(name, True), recovery.key(name, False), dict(type='wait_server'),
                       dict(type='tick', milliseconds=32)]
        events += [dict(type='tick', milliseconds=1700),dict(type='wait_server'),
                   dict(type='tick', milliseconds=280),dict(type='checkpoint', name='used')]
        used=self.ui(events,'summon')[0]['checkpoints']['used']
        bag=used['game_ui']['data']['inventory']['spaces']['0']
        self.assertEqual({int(i):v['additional'] for i,v in bag.items() if int(i)>=3},{4:1})
        room=used['dungeon']
        self.assertEqual(sorted(v['index'] for v in room['summons']),[1,5603])
        self.assertEqual(len(room['field_npcs']),1)
        self.assertEqual(room['experience_percent'],100)
        self.assertTrue(all(v['network'] for v in room['summons']))
        self.assertEqual([v['index'] for v in room['apcs']],[5603])
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT item_id FROM character_timed_items WHERE kind=1').fetchall(),[(7559,)])

    def test_resume(self):
        """使用同一角色两次登录，确认剩余药效经过城镇进入房间，截止时不再恢复。"""
        self.create()
        events=recovery.dungeon.gate_events()
        events += [dict(type='click',control='worldmap-dungeon-0'),dict(type='wait_server'),
                   dict(type='tick',milliseconds=1000),dict(type='wait_server'),
                   dict(type='tick',milliseconds=2400),dict(type='tick',milliseconds=16),
                   dict(type='wait_server'),dict(type='tick',milliseconds=300),
                   dict(type='checkpoint',name='entered')]
        for left,percent in [(600,100),(0,None)]:
            with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
                db.execute('INSERT OR REPLACE INTO character_timed_items(character_id,item_id,kind,group_id,expires_at) '
                           'SELECT character_id,7559,1,?,unixepoch()+? FROM characters',((1<<32)|99,left))
            entered=self.ui(events,'resume'+str(left))[0]['checkpoints']['entered']
            self.assertEqual(entered['dungeon']['experience_percent'],percent)
            self.stop()
            self.start()
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT count(*) FROM character_timed_items').fetchone(),(0,))

    def test_potion(self):
        """真实首房使用、换图、通关、通知 35、总经验和落库均来自同一局。"""
        test_dungeon_battle.DungeonBattle.settlement(self, None, 10, potion=True)

    def test_unlimited(self):
        """核对原文声明的一枚白色小晶块与无限本体，验证材料用尽后的库存。"""
        rows=[(3,1125,1),(73,3034,1)]
        peer,values=self.loading_peer(materials=rows, level=30)
        peer.send(40,values)
        self.assertEqual(peer.receive(),(0,30,b''))
        currency,_=loading_data(self.root,'加载校验')
        check=DungeonMachine().inventory(currency,[],[(*r,None,0) for r in rows],0x5566)
        peer.send(47,struct.pack('<HBI',3,0,check))
        self.assertEqual(peer.receive(),(1,47,bytes([1,3,0,0])))
        self.assertEqual(peer.receive()[:2],(0,14))
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items WHERE space=0 AND slot>=3').fetchall(),rows[:1])

    def test_expiration(self):
        """同时核对绝对截止、领用三天和仍在期限内的库存。"""
        peer=self.peer()
        peer.roster()
        peer.create('到期验证')
        path=self.root/'characters.sqlite'
        with closing(sqlite3.connect(path)) as db, db:
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional,acquired_at) '
                           'SELECT character_id,0,?,?,1,unixepoch()-? FROM characters',
                           [(3,7583,3*86400),(4,7584,1),(5,7378,0),(6,7607,0)])
        peer.send(4,bytes(1))
        self.assertEqual(peer.receive()[:2],(1,4))
        peer.read_player_sync()
        with closing(sqlite3.connect(path)) as db:
            self.assertEqual(db.execute('SELECT slot,item_id FROM character_items WHERE space=0 AND slot>=3').fetchall(),[(4,7584)])

    def test_costs(self):
        """验证材料不足不扣件，跨堆扣料、无限本体、禁用模板和持久冷却。"""
        rows = [(3,1143,1),(4,1144,1),(5,7440,1),(6,7559,2),(7,1198,1),
                (73,3037,4),(74,3037,6),(75,3036,1)]
        p, values = self.loading_peer(materials=rows,level=56)
        p.send(40,values)
        self.assertEqual(p.receive(),(0,30,b''))
        currency,_ = loading_data(self.root,'加载校验')
        db_path=self.root/'characters.sqlite'

        def use(slot):
            """每次使用之前从数据库快照重新计算库存校验。"""
            with closing(sqlite3.connect(db_path)) as db:
                bag=db.execute('SELECT slot,item_id,additional,NULL,0 FROM character_items WHERE space=0 AND slot>=3 ORDER BY slot').fetchall()
            check=DungeonMachine().inventory(currency,[],bag,0x5566)
            p.send(47,struct.pack('<HBI',slot,0,check))
            return p.receive()

        denied=(1,47,bytes([0,19,0]))
        self.assertEqual(use(3),denied)
        self.assertEqual(use(5),denied)
        self.assertEqual(use(7),(1,47,bytes([1,7,0,0])))
        kind,opcode,body=p.receive()
        self.assertEqual((kind,opcode,body[:3]),(0,14,bytes([0,2,0])))
        self.assertEqual(use(4),denied)
        self.assertEqual(use(6),(1,47,bytes([1,6,0,0])))
        self.assertEqual(p.receive()[:2],(0,14))
        self.assertEqual(use(6),denied)
        with closing(sqlite3.connect(db_path)) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items WHERE space=0 AND slot>=3 ORDER BY slot').fetchall(),rows[:3]+[(6,7559,1),rows[4],rows[-1]])
            self.assertEqual(db.execute('SELECT kind FROM character_timed_items WHERE item_id=7559 AND expires_at>unixepoch() ORDER BY kind').fetchall(),[(0,),(1,)])
        p.close()
        self.stop()
        self.start()
        p=self.peer()
        p.roster()
        p.send(4,b'\0')
        self.assertEqual(p.receive()[:2],(1,4))
        p.read_player_sync()
        for code in (185,188):
            kind,op,body=p.receive()
            self.assertEqual((kind,op),(0,code))
            count,id,left=struct.unpack('<BII',body)
            self.assertEqual((count,id),(1,7559))
            self.assertTrue(0<left<=600)


class Templates(unittest.TestCase):
    """启动实际角色和战斗对象，独立检查资源包。"""
    def test_runtime(self):
        """确认全部未禁用且未过期的模板均能安装到房间。"""
        subprocess.run(['cargo','--config','profile.dev.package.dnf-game.opt-level=0',
                        '--config','profile.dev.package.dnf-client.opt-level=0','test','--offline',
                        '-p','dnf-client','--lib','consumable_summons','--','--ignored','--nocapture'],
                       cwd=ROOT,check=True)

    def test_images(self):
        """从原目录独立核对重封条目和 Rust 图像读取器的解码结果。"""
        from reference_npk import filename_key,read_index,parse_img,decode_pixels,hashlib
        from version_manifest import load_sources
        root=ROOT/'dnf-client'
        key=filename_key(ROOT/'raw-exe/DNF.exe')
        tool=ROOT/'target/debug'/('npk-tool.exe' if os.name=='nt' else 'npk-tool')
        report=json.loads((root/'item-summon-resources.json').read_bytes())
        for pkg in report['packages']:
            output=root/pkg['output']
            source=load_sources()['client']/pkg['source']
            with source.open('rb') as original,output.open('rb') as packed:
                refs={v['path']:v for v in read_index(original,source.stat().st_size,key)}
                entries=read_index(packed,output.stat().st_size,key)
                self.assertEqual(len(entries),len(pkg['entries']))
                for row in entries:
                    ref=refs[row['path']]
                    original.seek(ref['offset'])
                    packed.seek(row['offset'])
                    data=packed.read(row['bytes'])
                    self.assertEqual(data,original.read(ref['bytes']))
                    img=parse_img(data)
                    for i in range(len(img['frames'])):
                        _,pixels=decode_pixels(data,img,i)
                        if pixels:
                            result=json.loads(subprocess.check_output([tool,'frame',output,row['path'],str(i)]))
                            self.assertEqual(hashlib.sha256(pixels).hexdigest(),result['pixel_sha256'])
                            break
