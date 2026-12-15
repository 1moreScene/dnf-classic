"""原指令、离屏鼠标、真实 TCP 及持久化库存共同验证普通物品移动。"""
from contextlib import closing
import json
import sqlite3
import struct
import unittest
from reference_item_move_exe import OriginalItemMove
import test_characters as characters
import test_equipment as equipment
from test_equipment import right_click
from test_skill_quickslot import ENTER, drag, pointer


class OriginalItemMoveTest(unittest.TestCase):
    """直接执行原命中和边框选择，不用 Rust 规则产生期望值。"""

    def test_hits(self):
        """三十二格、十部位及半开边界与两像素释放扩展。"""
        original = OriginalItemMove()
        for index in range(32):
            x, y = 334 + index % 8 * 30, 206 + index // 8 * 30
            for dx, dy in [(0, 0), (27, 27)]:
                self.assertEqual(original.hit(x + dx, y + dy), index)
            self.assertEqual(original.hit(x + 28, y + 14), 0xffffffff)
            self.assertEqual(original.hit(x + 28, y + 14, False), index)
        for i, (x, y) in enumerate(zip([175,207,37,5,69,5,37,175,143,207], [78,78,46,46,46,78,78,46,46,46])):
            self.assertEqual(original.hit(334+x, 40+y, equipment=True), i+9)

    def test_decoration(self):
        """穷举附着类型、封装和胜点价格，原顺序独立核对。"""
        original = OriginalItemMove()
        for attach in range(4):
            for sealed in (False, True):
                for price in (0, 1):
                    expected = [(10,20,119),(11,21,118)] if sealed else (
                        [(10,20,202)] if price else [(10,20,200)] if attach in (1,3)
                        else [(10,20,201)] if attach == 2 else [])
                    self.assertEqual(original.decoration(attach, sealed, price), expected + [(10,20,999)])

    def test_occupied_equipment_drop(self):
        """975570 原循环重复查询同一落点，不能套用装扮栏的首个空格回退。"""
        accepted, slots = OriginalItemMove().occupied_equipment_drop()
        self.assertEqual(accepted,0)
        self.assertEqual(slots,[12]*33)


class ItemMoveResources(unittest.TestCase):
    """对实际重打包结果独立核对来源正文，并由 Rust NPK 读取器复查目录。"""

    def test_selected_images(self):
        """新增外观和边框资源只包含选中 IMG，哈希和原始正文必须与本机来源完全一致。"""
        import hashlib
        import subprocess
        from test_pvf import BINARY
        from reference_npk import read_index, filename_key
        from version_manifest import load_sources
        root = characters.ROOT
        source = load_sources()['client']/'ImagePacks2'
        key = filename_key(root/'raw-exe/DNF.exe')
        files = {path.name.lower():path for path in source.glob('*.npk')}
        seen = set()
        for manifest, prefix in [('item-icon-resources','item_icon_'),('equipment-runtime','equipment_')]:
            data = json.loads((root/'dnf-client'/(manifest+'.json')).read_bytes())
            for package in data['packages']:
                path = root/'dnf-client'/package['output']
                original = files[path.name.removeprefix(prefix)]
                self.assertEqual(hashlib.sha256(original.read_bytes()).hexdigest(),package['source_sha256'])
                self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(),package['sha256'])
                with original.open('rb') as stream:
                    entries = {row['path'].lower():row for row in read_index(stream,original.stat().st_size,key)}
                with path.open('rb') as stream, original.open('rb') as raw:
                    entries_after = read_index(stream,path.stat().st_size,key)
                    for entry in entries_after:
                        name = entry['path'].lower()
                        self.assertNotIn(name,seen)
                        seen.add(name)
                        raw.seek(entries[name]['offset'])
                        stream.seek(entry['offset'])
                        body = stream.read(entry['bytes'])
                        self.assertEqual(body,raw.read(entries[name]['bytes']))
                result = subprocess.run([BINARY.with_name('npk-tool'+BINARY.suffix),'list',path],check=True,capture_output=True)
                self.assertCountEqual([row['path'].lower() for row in json.loads(result.stdout)],
                                      [entry['path'].lower() for entry in entries_after])


class ItemMoveSession(unittest.TestCase):
    """每例拥有独立测试账号、回环端口和 SQLite 文件。"""
    setUp = characters.CharacterTests.setUp
    tearDown = characters.CharacterTests.tearDown
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui
    seed = equipment.EquipmentSession.seed

    def test_all_inventory_categories(self):
        """普通五页、徽章、装扮、宠物装备与饲料都经同一协议换位，快捷槽按类型限制。"""
        import re
        from test_pvf import decode
        from reference_pvf import Archive
        from reference_dungeon_exe import DungeonMachine, loading_data
        from test_town_presence import TownPresence
        archive=Archive.open(characters.ROOT/'dnf-client/Script.pvf')
        kinds={}
        wanted={'[material]','[material expert job]','[quest]','[feed]'}
        for number,path in re.findall(r'(\d+)\s+`([^`]+)`',decode(archive.read('stackable/stackable.lst'))[1]):
            body=decode(archive.read('stackable/'+path.lower().replace('\\','/')))[1]
            kind=re.search(r'\[stackable type\]\s+`([^`]+)`',body)
            if kind and kind[1] in wanted:
                kinds.setdefault(kind[1],int(number))
            if kinds.keys()>=wanted:
                break
        artifact=None
        for number,path in re.findall(r'(\d+)\s+`([^`]+)`',decode(archive.read('equipment/equipment.lst'))[1]):
            body=decode(archive.read('equipment/'+path.lower().replace('\\','/')))[1]
            if re.search(r'\[equipment type\]\s+`\[artifact red\]`',body):
                artifact=int(number);break
        self.assertIsNotNone(artifact)
        rows=[(0,9,27000,123,25,b'',0),(0,41,1,7,0,b'',0),
            (0,73,kinds['[material]'],4,0,b'',0),(0,137,kinds['[material expert job]'],4,0,b'',0),
            (0,105,kinds['[quest]'],1,0,b'',0),(0,169,2050,3,0,b'',0),
            (1,0,39000,0,0,b'',0),(7,140,artifact,123,0,b'',0),(7,189,kinds['[feed]'],4,0,b'',0)]
        peer=self.seed(rows)
        TownPresence.select(self,peer,0)
        currency,_=loading_data(self.root,'装扮甲')
        current={(space,slot):(item,amount,durability) for space,slot,item,amount,durability,_,_ in rows}

        def move(space,source,target,accepted=True):
            """以原 936050 为每一步生成校验，确认失败时实例与校验状态均不改变。"""
            main=[(slot,item,1 if item==27000 else count,0 if item==27000 else None,durability if item==27000 else 0)
                for (s,slot),(item,count,durability) in sorted(current.items()) if s==0]
            check=DungeonMachine().inventory(currency,[],main,7)
            item=current[space,source][0]
            other=current.get((space,target),(0,0,0))[0]
            peer.send(19,struct.pack('<BHIIBHII',space,target,other,0,space,source,item,check))
            reply=peer.receive()
            self.assertEqual(reply[:2],(1,19))
            self.assertEqual(reply[2][0],int(accepted))
            if accepted:
                self.assertEqual(peer.receive()[:2],(0,14))
                a=current.pop((space,source));b=current.pop((space,target),None)
                current[space,target]=a
                if b:current[space,source]=b

        for space,source,target in [(0,9,10),(0,41,42),(0,73,74),(0,137,138),(0,105,106),
            (0,169,170),(1,0,1),(7,140,141),(7,189,190)]:
            move(space,source,target)
        for source,target in [(42,3),(74,4),(138,5)]:
            move(0,source,target)
        for source in (10,106,170):
            move(0,source,6,False)
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            actual=db.execute('SELECT space,slot,item_id,additional,durability FROM character_items ORDER BY space,slot').fetchall()
        # 限时装扮的 wire additional 是期限投影，本例永久装扮在数据库仍保持原实例值。
        self.assertEqual(actual,[(space,slot,*item) for (space,slot),item in sorted(current.items())])

    def test_quickslots_inventory_equipment(self):
        """右键穿脱、指定槽、同页换位、HUD 跨窗口及失焦取消保留实例字段。"""
        self.seed([(0,9,27000,123,25,b'',0), (0,41,1,7,0,b'',0), (0,42,2,3,0,b'',0)]).close()
        events = ENTER + [dict(type='key', key='I')]
        events += right_click(348,220) + [dict(type='checkpoint',name='worn')]
        events += drag((523,132),(378,220)) + [dict(type='checkpoint',name='removed')]
        events += [dict(type='click',control='inventory:page:1')]
        events += drag((348,220),(98,455)) + [dict(type='checkpoint',name='quick')]
        events += drag((98,455),(128,455)) + [dict(type='checkpoint',name='quick-swap')]
        events += drag((128,455),(408,220)) + [dict(type='checkpoint',name='back')]
        events += drag((408,220),(438,220), [dict(type='window_focus', value=False), dict(type='window_focus', value=True)])
        events += [dict(type='checkpoint',name='cancel')]
        points = self.ui(events, 'item-move')[0]['checkpoints']

        def items(name):
            """只提取当前通知快照的主背包物品，不用数据库替代 UI。"""
            return {int(k):v for k,v in points[name]['game_ui']['data']['inventory']['spaces']['0'].items() if int(k)>=3}

        self.assertNotIn(9, items('worn'))
        moved = items('removed')[10]
        self.assertEqual((moved['id'],moved['additional'],moved['durability']), (27000,123,25))
        self.assertEqual(items('quick')[3]['id'], 1)
        self.assertEqual(items('quick-swap')[4]['id'], 1)
        self.assertNotIn(3, items('quick-swap'))
        self.assertEqual(items('back')[43]['id'], 1)
        self.assertEqual(items('back'), items('cancel'))
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT space,slot,item_id,additional,durability FROM character_items ORDER BY slot').fetchall(),
                             [(0,10,27000,123,25),(0,42,2,3,0),(0,43,1,7,0)])

    def test_server_rejects_invalid_swaps(self):
        """跨物品分栏、货币、错编号、错部位和过时请求均不提交部分更新。"""
        from test_town_presence import TownPresence
        from reference_dungeon_exe import DungeonMachine, loading_data
        peer = self.seed([(0,9,27000,123,25,b'',0),(0,41,1,7,0,b'',0)])
        TownPresence.select(self, peer, 0)
        currency, _ = loading_data(self.root, '装扮甲')
        check = DungeonMachine().inventory(currency, [], [(9,27000,1,0,25),(41,1,7,None,0)], 7)
        peer.send(19, struct.pack('<BHIIBHII', 0,42,0,0,0,41,1,check))
        self.assertEqual(peer.receive(), (1,19,struct.pack('<BBHIBH',1,0,42,0,0,41)))
        self.assertEqual(peer.receive()[:2], (0,14))
        check = DungeonMachine().inventory(currency, [], [(9,27000,1,0,25),(42,1,7,None,0)], 7)
        for a, b, count in [((0,42,1),(0,9,27000),0), ((0,9,0),(0,42,1),0),
                             ((0,0,0),(0,42,1),0), ((0,9,27001),(3,9,0),1),
                             ((0,9,27000),(3,10,0),1)]:
            peer.send(19, struct.pack('<BHIIBHII', *a, count, *b, check))
            self.assertEqual(peer.receive(), (1,19,bytes([0,21,a[0],b[0]])))
            with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
                self.assertEqual(db.execute('SELECT space,slot,item_id FROM character_items ORDER BY slot').fetchall(),
                                 [(0,9,27000),(0,42,1)])

    def test_seal_confirmation_and_pixels(self):
        """原确认窗取消不改库存，确认后绑定持久化，封装和绑定边框按原 IMG 逐像素核对。"""
        from reference_npk import read_index, filename_key, parse_img
        from test_town import TownReference
        from reference_characters import region
        from test_ui_runtime import png
        peer = self.seed([(0,9,27044,123,25,b'',0)])
        peer.close()
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
            db.execute('UPDATE characters SET level=5')
            db.execute('UPDATE character_items SET sealed=1')
        events = ENTER + [dict(type='key',key='I'), dict(type='pointer_leave'),
            dict(type='checkpoint',name='sealed',screenshot=str(self.root/'sealed.png'))]
        events += right_click(348,220) + [dict(type='checkpoint',name='question'),
            dict(type='click',control='seal:cancel'), dict(type='checkpoint',name='cancel')]
        events += right_click(348,220) + [dict(type='click',control='seal:accept'), dict(type='wait_server'),
            dict(type='pointer_leave'), dict(type='checkpoint',name='worn',screenshot=str(self.root/'worn.png'))]
        events += right_click(523,132) + [dict(type='pointer_leave'),
            dict(type='checkpoint',name='removed',screenshot=str(self.root/'removed.png'))]
        points = self.ui(events,'seal')[0]['checkpoints']
        for name in ('sealed','cancel'):
            self.assertEqual(points[name]['game_ui']['data']['inventory']['spaces']['0']['9']['sealed'],1)
        self.assertIn('seal:accept', points['question']['control_names'])
        self.assertNotIn('seal:accept', points['cancel']['control_names'])
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT space,slot,item_id,sealed FROM character_items').fetchall(),[(0,9,27044,0)])
        reference = TownReference()
        key = filename_key(characters.ROOT/'raw-exe/DNF.exe')
        needed = {'sprite/item/attachicon.img'}
        from test_pvf import decode
        import re
        text = decode(reference.pvf.read('equipment/character/swordman/weapon/ssword/sswd_rare.equ'))[1]
        path, frame = re.search(r'\[icon\]\s+`([^`]+)`\s+(\d+)',text).groups()
        needed.add('sprite/'+path.lower())
        for manifest in ('item-icon-resources','item-info-resources','avatar-equipment-runtime'):
            for pack in json.loads((characters.ROOT/'dnf-client'/(manifest+'.json')).read_bytes())['packages']:
                with (characters.ROOT/'dnf-client'/pack['output']).open('rb') as stream:
                    for entry in read_index(stream,(characters.ROOT/'dnf-client'/pack['output']).stat().st_size,key):
                        if entry['path'].lower() in needed:
                            stream.seek(entry['offset']); raw = stream.read(entry['bytes'])
                            reference.images[entry['path'].lower()] = (raw,parse_img(raw))
        for name, sealed in [('sealed',True),('removed',False)]:
            actual = b''.join(png(self.root/(name+'.png'))[2])
            background = b''.join(png(self.root/'worn.png')[2])
            reference.canvas = bytearray(actual)
            for y in range(28):
                dst = ((206+y)*640+334)*3
                reference.canvas[dst:dst+28*3] = background[dst:dst+28*3]
            reference.sprite(path,int(frame),(334,206))
            for x,y,sprite in OriginalItemMove().decoration(3,sealed,0,False):
                if sprite in (119,118):
                    reference.sprite('interface/base.img',sprite,(334+x-10,206+y-20),effect=2 if sprite==118 else 0,
                                     clip=(334,206,362,234))
                else:
                    reference.sprite('item/attachicon.img',sprite-200,(334,206))
            self.assertEqual(region(actual,(334,206,28,28)),region(reference.canvas,(334,206,28,28)),name)


if __name__ == '__main__':
    unittest.main()
