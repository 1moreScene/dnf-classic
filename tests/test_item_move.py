"""原指令、离屏鼠标、真实 TCP 及持久化库存共同验证普通物品移动。"""
from viewport import HEIGHT, INSET, WIDTH
from contextlib import closing
import json
import mysql_database
import struct
import unittest
from reference_item_move_exe import OriginalItemMove
import test_characters as characters
import test_equipment as equipment
from test_equipment import right_click
from test_skill_quickslot import ENTER, drag, key, pointer


class OriginalItemMoveTest(unittest.TestCase):
    """直接执行原命中和边框选择，不用 Rust 规则产生期望值。"""

    def test_item_keys(self):
        """原绘制循环读取设置 32～37，未绑定及超过 0x6A 的键不提交图像。"""
        self.assertEqual(OriginalItemMove().item_keys(range(46,52)),
                         [(84+30*i,441,46+i) for i in range(6)])
        self.assertEqual(OriginalItemMove().item_keys([51,134,106,107,-1,0]),
                         [(84,441,51),(144,441,106),(234,441,0)])

    def test_use_slot(self):
        """六格、普通背包、空格与在途请求均进入原公共分派。"""
        original = OriginalItemMove()
        for slot in [*range(3,9),9,40,41]:
            self.assertEqual(original.use_slot(slot,2,17),[(0x488A20,slot,17,1)])
            self.assertEqual(original.use_slot(slot,1),[(0x48A400,slot)])
            self.assertEqual(original.use_slot(slot,0),[])
            self.assertEqual(original.use_slot(slot,2,busy=True),[])

    def test_wear_time(self):
        """原整数乘除和严格截止时间，疾影手对其他部位无效。"""
        for part,level,expected in [(9,0,10001),(9,1,5000),(17,1,10001)]:
            self.assertEqual(OriginalItemMove().wear_time(part,10001,level,50),(expected,[1,0,0]))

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
    """每例拥有独立测试账号、回环端口和 MySQL 文件。"""
    setUp = characters.CharacterTests.setUp
    tearDown = characters.CharacterTests.tearDown
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui
    seed = equipment.EquipmentSession.seed

    def test_all_inventory_categories(self):
        """主背包五页和徽章可上栏，装扮、宠物装备与饲料仍保持独立空间。"""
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
        for source,target in [(42,3),(74,4),(138,5),(10,6),(106,7),(170,8)]:
            move(0,source,target)
        move(0,6,8)
        move(0,8,73,False)
        move(0,6,41,False)
        move(0,7,105)
        move(0,6,169)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            actual=db.execute('SELECT space,slot,item_id,additional,durability FROM character_items ORDER BY space,slot').fetchall()
        # 限时装扮的 wire additional 是期限投影，本例永久装扮在数据库仍保持原实例值。
        self.assertEqual(actual,[(space,slot,*item) for (space,slot),item in sorted(current.items())])

    def test_item_activation(self):
        """跨页覆盖、物理键按下沿、失焦、右键及两向穿戴拖放都使用真实槽位。"""
        self.seed([(0,9,27000,123,25,b'',0),(3,9,27000,456,12,b'',0),
                   (0,3,1,7,0,b'',0),(0,8,2,5,0,b'',0)]).close()
        events = ENTER + [dict(type='key', key='I')]
        events += drag((348,220),(98,455))
        events += [dict(type='checkpoint',name='placed'), key('Digit6',True), key('Digit6',False),
                   dict(type='window_focus',value=False), key('Digit1',True),
                   dict(type='window_focus',value=True), key('Digit1',False),
                   dict(type='wait_server'),dict(type='checkpoint',name='blocked'),
                   key('Digit1',True),dict(type='wait_server'),key('Digit1',True),
                   dict(type='wait_server'),key('Digit1',False),dict(type='checkpoint',name='key')]
        events += right_click(98,455) + [dict(type='checkpoint',name='right')]
        events += drag((98,455),(523,132)) + [dict(type='checkpoint',name='drag')]
        events += drag((523,132),(128,455)) + [dict(type='checkpoint',name='off')]
        points = self.ui(events,'quick-activation')[0]['checkpoints']
        for name, expected in [('placed',123),('blocked',123),('key',456),('right',123),
                               ('drag',456),('off',456)]:
            main = points[name]['game_ui']['data']['inventory']['spaces']['0']
            self.assertEqual(main['3']['additional'],expected,name)
            self.assertEqual((main['41']['id'],main['41']['additional']),(1,7))
            self.assertEqual(main['8']['additional'],5)
        self.assertEqual(points['off']['game_ui']['data']['inventory']['spaces']['0']['4']['additional'],123)

    def test_item_key_binding(self):
        """交换账户中首末两个物品键后，按第六键只穿入第一格的装备。"""
        from reference_characters import region
        from test_town import TownReference
        from test_ui_runtime import png
        peer = self.seed([(0,3,27000,123,25,b'',0)])
        keys = bytearray(peer.options[88:])
        first, last = 4 + 2 * 32, 4 + 2 * 37
        keys[first:first+2], keys[last:last+2] = keys[last:last+2], keys[first:first+2]
        struct.pack_into('<H', keys, first+2, 134)
        peer.send(211,bytes(keys))
        peer.roster()
        self.assertEqual(peer.options[88:],keys)
        peer.close()
        events = ENTER.copy()
        for digit in ('Digit1','Digit6'):
            events += [key(digit,True),key(digit,False),dict(type='wait_server'),
                       dict(type='checkpoint',name=digit,screenshot=str(self.root/(digit+'.png')))]
        points = self.ui(events,'quick-binding')[0]['checkpoints']
        self.assertIn('3',points['Digit1']['game_ui']['data']['inventory']['spaces']['0'])
        self.assertNotIn('3',points['Digit6']['game_ui']['data']['inventory']['spaces']['0'])
        self.assertEqual(points['Digit6']['game_ui']['data']['details'][0]['equipment'][0]['additional'],123)
        # 首格从有物品到空格，第二格解除绑定。按原底板和键盘帧逐格比较。
        reference = TownReference()
        reference.canvas = bytearray(WIDTH*HEIGHT*3)
        reference.sprite('interface/mainhud.img',0,(0,392))
        actual = b''.join(png(self.root/'Digit6.png')[2])
        for index, frame in enumerate((51,None,48,49,50,46)):
            x = 84 + 30*index
            if frame is not None:
                reference.sprite('interface/option/shortcut.img',frame,(x,441))
            rect = (x,441,28,28)
            self.assertEqual(region(actual,rect),region(reference.canvas,rect),index)
        reference.canvas = bytearray(b''.join(png(self.root/'Digit1.png')[2]))
        occupied = bytes(reference.canvas)
        reference.sprite('interface/option/shortcut.img',51,(84,441))
        self.assertEqual(occupied,bytes(reference.canvas))

    def test_menu_item_borders(self):
        """在洛兰用底栏按钮打开菜单，核对封装与绑定边框，并确认菜单接管物品输入。"""
        from reference_characters import region
        from test_dungeon_session import gate_events
        from test_ui_runtime import png
        self.seed([(0, 3, 27044, 123, 25, b'', 0), (0, 4, 27044, 456, 25, b'', 0)]).close()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE character_items SET sealed=1 WHERE slot=3')

        def shot(name):
            """固定指针在栏外，避免快捷格悬停高亮影响边框像素。"""
            return [dict(type='pointer_leave'),
                    dict(type='checkpoint', name=name, screenshot=str(self.root / (name + '.png')))]

        events = gate_events() + [
            dict(type='click', control='worldmap-start'), dict(type='wait_server'),
            dict(type='tick', milliseconds=1000), dict(type='wait_server'),
            dict(type='tick', milliseconds=2400),
            *shot('before'), dict(type='click', control='hud:navigation:4'), *shot('menu'),
            pointer(98, 455), dict(type='checkpoint', name='blocked'),
            dict(type='key', key='Escape'), *shot('closed'),
            pointer(98, 455), dict(type='checkpoint', name='restored')]
        points = self.ui(events, 'menu-borders')[0]['checkpoints']
        self.assertEqual(points['menu']['flow']['page'], 'dungeon')
        self.assertIn('system:town', points['menu']['control_names'])
        self.assertNotIn('item_hover', points['blocked']['ui'])
        self.assertNotIn('item_info', points['blocked']['ui'])
        self.assertEqual(points['restored']['ui']['item_info']['id'], 27044)
        images = {name: b''.join(png(self.root / (name + '.png'))[2])
                  for name in ('before', 'menu', 'closed')}
        for x in (84, 114):
            rect = (x, 441, 28, 28)
            for name in ('menu', 'closed'):
                self.assertEqual(region(images[name], rect), region(images['before'], rect), (name, x))

    def test_item_cooldown_pixels(self):
        """实际换武器和使用草莓，核对快捷栏、同组面包、背包武器及穿戴格的同帧读秒。"""
        self.check_item_cooldown(False)

    def test_touch_item_cooldown_pixels(self):
        """触屏六格使用独立布局，同组消耗品和换装沿用桌面读秒。"""
        self.check_item_cooldown(True)

    def check_item_cooldown(self, touch):
        """从结束闪光后的原图叠加遮罩、字形和键帽，分别对照使用与到期前后的画面。"""
        from reference_characters import region
        from reference_skill_quickslot import QuickSlotMachine
        from test_dungeon_session import gate_events
        from test_mobile_touch import LORIEN, play, save, tick
        from test_town import TownReference
        from test_ui_runtime import png
        self.seed([(0, 3, 1000, 3, 0, b'', 0), (0, 4, 1001, 2, 0, b'', 0),
                   (0, 5, 27000, 123, 25, b'', 0), (3, 9, 27000, 456, 12, b'', 0),
                   (0, 9, 27000, 789, 25, b'', 0), (0, 41, 1001, 2, 0, b'', 0),
                   (0, 42, 1002, 2, 0, b'', 0)]).close()
        events = gate_events() + LORIEN
        for button in ('Digit1', 'Digit3'):
            events += [key(button, True), key(button, False), dict(type='wait_server')]
        pages = (0,) if touch else (0, 1)
        if not touch:
            events.append(dict(type='key', key='I'))
        for name, elapsed in [('used', 0), ('tenths', 9401), ('end', 599), ('ready', 450)]:
            if elapsed:
                events.append(tick(elapsed))
            for page in pages:
                if not touch:
                    events += [dict(type='click', control=f'inventory:page:{page}'), dict(type='pointer_leave')]
                events.append(save(f'{name}-{page}', self.root))
        points = play(self.root, events, self.address) if touch else self.ui(events, 'item-clocks')[0]['checkpoints']
        used = points['used-0']
        self.assertEqual(used['game_ui']['data']['inventory']['spaces']['0']['3']['additional'], 2)
        self.assertEqual(used['dungeon']['equipment_cool_times']['9'][0], 10000)
        native, ref = QuickSlotMachine(), TownReference()
        slots = ([(201 + i*42, 421, None) for i in range(3)] if touch else
                 [(84, 441, 46), (114, 441, 47), (144, 441, 48), (334, 206, None), (509, 118, None)])
        for page in pages:
            ready = b''.join(png(self.root/f'ready-{page}.png')[2])
            for name, left, text in [('used', 10000, '10'), ('tenths', 599, '0.6'), ('end', 0, '')]:
                path = self.root/f'{name}-{page}.png'
                actual = b''.join(png(path)[2])
                ref.canvas = bytearray(ready)
                mask, alpha, flash = native.cooldown(10000, left)
                for x, y, cap in slots:
                    if mask is not None:
                        ref.sprite('interface/base.img', 84, (x, y), alpha=alpha, clip=(x, y, x+28, y+mask))
                    if flash is not None:
                        ref.sprite('common/etc/cooltimeend.img', flash, (x, y), effect=2)
                    if text:
                        height = max(font.height for font in ref.fonts)
                        ref.outlined_text(text, (x+14-ref.text_width(text)//2, y+14-height//2))
                    if cap is not None:
                        ref.sprite('interface/option/shortcut.img', cap, (x, y))
                    rect = (x, y, 28, 28)
                    self.assertEqual(region(actual, rect), region(ref.canvas, rect), (name, page, rect))
                if page == 1:
                    # 朗姆酒与草莓分组不同，图标始终不应出现数字或遮罩。
                    rect = (364, 206, 28, 28)
                    self.assertEqual(region(actual, rect), region(ready, rect), name)

    def test_dungeon_equipment(self):
        """城镇上栏后带入首房，换装、移回背包、右键脱下并检查频道持久化。"""
        from reference_characters import region
        from reference_skill_quickslot import QuickSlotMachine
        from test_dungeon_session import gate_events
        from test_town import TownReference
        from test_ui_runtime import png
        self.seed([(0,9,27000,123,25,b'',0),(3,9,27000,456,12,b'',0)]).close()
        events = gate_events()
        events[3:3] = [dict(type='key',key='I'), *drag((348,220),(248,455)), dict(type='key',key='I')]
        events += [dict(type='click',control='worldmap-dungeon-0'),dict(type='wait_server'),
                   dict(type='tick',milliseconds=1000),dict(type='wait_server'),
                   dict(type='tick',milliseconds=2400),dict(type='pointer_leave'),
                   dict(type='checkpoint',name='entry',screenshot=str(self.root/'entry.png')),
                   key('Digit6',True),key('Digit6',False),dict(type='wait_server'),
                   dict(type='checkpoint',name='wear',screenshot=str(self.root/'wear.png')),
                   dict(type='key',key='Escape'),
                   dict(type='checkpoint',name='menu',screenshot=str(self.root/'menu.png')),
                   dict(type='key',key='Escape'), dict(type='key',key='I')]
        events += drag((248,455),(348,220)) + right_click(523,132)
        events += [dict(type='checkpoint',name='cooling'), dict(type='tick',milliseconds=10000)]
        events += right_click(523,132)
        events += [dict(type='checkpoint',name='off')]
        points = self.ui(events,'quick-room')[0]['checkpoints']
        entry, wear, off = (points[k] for k in ('entry','wear','off'))
        self.assertEqual(wear['flow']['page'],'dungeon')
        self.assertEqual(entry['dungeon']['position'],wear['dungeon']['position'])
        self.assertEqual(entry['dungeon']['hp'],wear['dungeon']['hp'])
        self.assertEqual(wear['game_ui']['data']['inventory']['spaces']['0']['8']['additional'],456)
        self.assertEqual(wear['dungeon']['equipment_cool_times']['9'][0],10000)
        # 两件同图标武器互换，以入场底图叠加原 483A20 的遮罩，核对旧武器所在的第六格。
        reference = TownReference()
        reference.canvas = bytearray(b''.join(png(self.root/'entry.png')[2]))
        height, alpha, _ = QuickSlotMachine().cooldown(10000,10000)
        reference.sprite('interface/base.img',84,(234,441),alpha=alpha,clip=(234,441,262,441+height))
        height = max(font.height for font in reference.fonts)
        reference.outlined_text('10', (248-reference.text_width('10')//2, 455-height//2))
        reference.sprite('interface/option/shortcut.img',51,(234,441))
        actual = b''.join(png(self.root/'wear.png')[2])
        rect = (234,441,28,28)
        self.assertEqual(region(actual,rect),region(reference.canvas,rect))
        # 菜单在宽屏下可能完全高于第六格，只排除实际遮挡的部分。
        menu = points['menu']
        panel = menu['ui']['states'][menu['control_names'].index('system:panel-2-0')]
        left, top = panel['position']
        bottom = top + panel['size'][1]
        opened = b''.join(png(self.root/'menu.png')[2])
        bottom = min(469, max(441, bottom))
        for visible in [(234, 441, min(28, max(0, left - 234)), bottom - 441), (234, bottom, 28, 469 - bottom)]:
            if not visible[2] or not visible[3]:
                continue
            self.assertEqual(region(opened, visible), region(reference.canvas, visible))
        self.assertEqual(points['cooling']['game_ui']['data']['details'][0]['equipment'][0]['additional'],123)
        self.assertFalse(off['game_ui']['data']['details'][0]['equipment'])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT space,slot,additional,durability FROM character_items ORDER BY slot').fetchall(),
                             [(0,9,456,12),(0,10,123,25)])

    def test_fast_equip(self):
        """疾影手只缩短武器冷却，移格和改用右键不能绕过，到期当帧可再次换装。"""
        from test_dungeon_session import gate_events
        self.seed([(0,3,27044,123,25,b'',0),(3,9,27000,456,12,b'',0),
                   (0,4,22000,789,10,b'',0)]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=5')
            db.execute('INSERT INTO character_skills SELECT character_id,37,1 FROM characters')
        sync = dict(type='wait_server')
        events = gate_events() + [dict(type='click',control='worldmap-start'),sync,
                  dict(type='tick',milliseconds=1000),sync,dict(type='tick',milliseconds=2400),
                  key('Digit1',True),key('Digit1',False),sync,key('Digit2',True),key('Digit2',False),sync,
                  dict(type='checkpoint',name='wear')]
        events += drag((98,455),(158,455)) + [dict(type='tick',milliseconds=4999)]
        events += right_click(158,455) + [dict(type='checkpoint',name='before'),
                   dict(type='tick',milliseconds=1), key('Digit3',True), key('Digit3',False), sync,
                   dict(type='checkpoint',name='after')]
        points = self.ui(events,'fast-equip')[0]['checkpoints']
        times = points['wear']['dungeon']['equipment_cool_times']
        self.assertEqual((times['9'][0],times['17'][0]),(5000,10000))
        for name, expected, stored in [('before',27044,27000),('after',27000,27044)]:
            view = points[name]['dungeon']['appearance']
            self.assertEqual(next(i['item'] for i in view if i['slot']==9),expected)
            self.assertEqual(points[name]['game_ui']['data']['inventory']['spaces']['0']['5']['id'],stored)

    def test_party_equipment(self):
        """两台正式离屏客户端先后穿入，队友收到实际穿戴耐久，彼此背包不会相互覆盖。"""
        import test_party as party
        accounts = [party.PartyTests.player(self,name,False) for name in ('换装甲','换装乙')]
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,durability) '
                           'SELECT character_id,0,3,27000,? FROM characters WHERE name=?',
                           [(17,'换装甲'),(22,'换装乙')])
        gate = party.gate_events()
        sync = dict(type='wait_server')
        wait = dict(type='wait_status')
        load = [dict(wait,room=True),dict(type='tick',milliseconds=1000),sync,
                dict(type='tick',milliseconds=2400)]
        wear = [key('Digit1',True),key('Digit1',False),sync]
        done = dict(type='checkpoint',name='done')
        host = gate[:-6] + party.town.walk('Right',970) + [dict(wait,town_player='换装乙'),
                party.gate_pointer(8),dict(type='mouse',down=True),dict(type='mouse',down=False),
                dict(type='click',control='party-request'),sync,dict(wait,party_size=2,connected=True)]
        host += gate[-6:] + [dict(type='click',control='worldmap-start'),sync] + load + wear
        host += [dict(wait,member_durability=22),done,key('ArrowRight',True),
                 dict(type='tick',milliseconds=160),dict(wait,party_size=1)]
        guest = gate[:-6] + [dict(wait,invitation=True),dict(type='click',control='party-yes'),
                sync,dict(wait,party_size=2,connected=True)] + load
        guest += [dict(wait,member_durability=17)] + wear + [dict(wait,member_moving=True),done]
        results = party.PartyTests.clients(self,accounts,[host,guest])
        for result, other in zip(results,[22,17]):
            state = result['done']
            self.assertEqual(state['dungeon']['others'][0]['equipment'][0]['durability'],other)
            self.assertNotIn('3',state['game_ui']['data']['inventory']['spaces']['0'])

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
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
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
            with closing(mysql_database.Session(self.root/'characters.json')) as db:
                self.assertEqual(db.execute('SELECT space,slot,item_id FROM character_items ORDER BY slot').fetchall(),
                                 [(0,9,27000),(0,42,1)])
        # 合法上栏之后，伪造穿戴请求也不能把 STK 穿到武器位，失败后连接仍可继续换位。
        peer.send(19, struct.pack('<BHIIBHII',0,3,0,0,0,42,1,check))
        self.assertEqual(peer.receive()[:2],(1,19))
        self.assertEqual(peer.receive()[:2],(0,14))
        check = DungeonMachine().inventory(currency, [], [(3,1,7,None,0),(9,27000,1,0,25)], 7)
        peer.send(19,struct.pack('<BHIIBHII',0,3,1,1,3,9,0,check))
        self.assertEqual(peer.receive(),(1,19,bytes([0,21,0,3])))
        peer.send(19,struct.pack('<BHIIBHII',0,42,0,0,0,3,1,check))
        self.assertEqual(peer.receive(),(1,19,struct.pack('<BBHIBH',1,0,42,0,0,3)))
        self.assertEqual(peer.receive()[:2],(0,14))

    def test_seal_confirmation_and_pixels(self):
        """原确认窗取消不改库存，确认后绑定持久化，封装和绑定边框按原 IMG 逐像素核对。"""
        from reference_npk import read_index, filename_key, parse_img
        from test_town import TownReference
        from reference_characters import region
        from test_ui_runtime import png
        peer = self.seed([(0,9,27044,123,25,b'',0)])
        peer.close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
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
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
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
                dst = ((206+y)*WIDTH+INSET+334)*3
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
