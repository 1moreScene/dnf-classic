"""以同版原指令、真实鼠标沿、TCP 与临时 MySQL 核对徽章的完整提交边界。"""
from viewport import INSET, WIDTH
from contextlib import closing
import hashlib
import json
import mysql_database
import struct
import subprocess
import unittest

from unicorn.x86_const import UC_X86_REG_ECX

import test_equipment as equipment
from reference_dungeon_exe import DungeonMachine
from reference_npk import filename_key, read_index, parse_img, decode_pixels
from test_dungeon_session import gate_events
from test_item_hover import click
from test_pvf import ROOT, BINARY
from test_skill_info import checkpoint, texts
from test_skill_quickslot import ENTER, drag, key, pointer
from version_manifest import load_sources


def sockets(*pairs):
    """以物理孔序写入颜色与编号，尾部保留未开放的单元。"""
    return b''.join(struct.pack('<HI', *pair) for pair in pairs).ljust(30, b'\0')


def open_window():
    """以原装扮页的 Shift 和右键释放沿打开第零格。"""
    return [key('ShiftRight', True), *equipment.right_click(358, 285), key('ShiftRight', False)]


def state(point, name):
    """按业务名称取当帧的实际控件，避免依赖面板装饰数量。"""
    return point['ui']['states'][point['control_names'].index(name)]


def inventory(point):
    """只读双方确认过的正式快照。"""
    return point['game_ui']['data']['inventory']['spaces']


OPEN = ENTER + [dict(type='key', key='I'), click('inventory:kind:1')]
WAIT = dict(type='wait_server')
FIRST, SECOND = (129, 292), (196, 292)


def icon_layers(pairs, part=0):
    """执行 460D10 和 45A410，替代字段读取和图像设备，返回原指令提交的坐标与帧号。"""
    from unicorn import UC_HOOK_CODE
    from unicorn.x86_const import UC_X86_REG_ESP
    m = DungeonMachine()
    m.write_i(m.owner, m.owner_table)
    m.write_i(m.owner_table + 0xf8, m.code + 0x400)
    m.cpu.mem_write(m.code + 0x400, b'\xb8' + struct.pack('<I', m.table) + b'\xc3')
    m.write_i(m.table, part)
    m.write_i(m.owner + 0x834, m.vector)
    m.write_i(m.owner + 0x838, m.vector + len(pairs) * 24)
    for i, (mask, jewel) in enumerate(pairs):
        m.write_i(m.vector + i*24, mask)
        m.write_i(m.vector + i*24 + 8, jewel)
    m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
    m.cpu.mem_write(0xBB1B10, bytes.fromhex('8b442404 c20400'))
    m.cpu.mem_write(0xBAC6E0, bytes.fromhex('8b442404 c20400'))
    m.cpu.mem_write(0xBCBAF0, bytes.fromhex('c20c00'))
    layers = []

    def draw(cpu, address, size, data):
        """记录绘图设备收到的三个参数。"""
        layers.append(struct.unpack('<III', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP)+4, 12)))

    m.cpu.hook_add(UC_HOOK_CODE, draw, begin=0xBCBAF0, end=0xBCBAF0)
    m.cpu.reg_write(UC_X86_REG_ECX, m.owner)
    m.integer(0x460D10, 0, 0)
    return layers


def check_icon_pixels(case, rows, position, pairs):
    """按原指令顺序合成不透明孔位像素，包含 IMG 裁剪偏移和相邻边框重叠。"""
    root = ROOT/'dnf-client'
    pack, = json.loads((root/'avatar-iconslot-resources.json').read_bytes())['packages']
    entry, = pack['entries']
    raw = (root/pack['output']).read_bytes()[entry['offset']:][:entry['bytes']]
    image = parse_img(raw)
    expected = {}
    for dx, dy, index in icon_layers(pairs):
        frame = image['frames'][index]
        case.assertEqual(frame['color'], 14)
        pixels = decode_pixels(raw, image, index)[1]
        for i, (p,) in enumerate(struct.iter_unpack('<H', pixels)):
            if p & 0x8000:
                v, u = divmod(i, frame['width'])
                x = position[0] + dx + frame['trim_x'] + u
                y = position[1] + dy + frame['trim_y'] + v
                rgb = [(p >> shift) & 31 for shift in (10, 5, 0)]
                expected[x, y] = bytes((n << 3) | (n >> 2) for n in rgb)
    case.assertTrue(expected)
    for (x, y), rgb in expected.items():
        case.assertEqual(rows[y][3*(INSET+x):3*(INSET+x+1)], rgb, (x, y, pairs))


class NativeEmblem(unittest.TestCase):
    """在同版 EXE 私有映像执行命中、图像选择与请求序列化。"""

    def test_icon_layers(self):
        """核对五色空孔、填充叠层、无孔与普通装备不绘制的分支。"""
        self.assertEqual(icon_layers([]), [])
        self.assertEqual(icon_layers([(0, 0)]*5), [])
        self.assertEqual(icon_layers([(1, 0)], 9), [])
        for mask, base, fill in [(1, 3, 7), (2, 1, 5), (4, 2, 6), (8, 0, 4)]:
            self.assertEqual(icon_layers([(mask, 0), (mask, 1)]),
                             [(21, 21, base), (15, 21, base), (15, 21, fill)])
        self.assertEqual(icon_layers([(16, 2054), (4, 2056), (4, 0)]),
                         [(0, 20, 8), (0, 20, 9), (21, 21, 2), (21, 21, 6), (15, 21, 2)])

    def test_hit_and_images(self):
        """只替换鼠标读取，直接比较图标、宽拖放区域、间隙与三孔顺序。"""
        m = DungeonMachine()
        m.write_i(m.owner + 8, m.table)
        m.write_i(m.table + 0x14, 55)
        m.write_i(m.table + 0x18, 200)
        m.write_i(0x11628C8, m.vector)
        m.write_i(0x11628CC, m.vector + 72)
        for i, dx in enumerate((71, 4, 138)):
            m.write_i(m.owner + 0xEC + 4*i, dx)
        for i, addr in enumerate((0xBCF120, 0xBCF130)):
            m.cpu.mem_write(addr, b'\xa1' + struct.pack('<I', m.vector + 4*i) + b'\xc3')
        for x, y, hover, drop in [(64, 246, -1, 1), (130, 332, -1, 1), (131, 246, -1, 0),
                                   (198, 246, -1, 2), (265, 246, -1, -1), (147, 276, 0, 0),
                                   (179, 308, -1, 0), (224, 333, -1, -1)]:
            m.write_i(m.vector, x)
            m.write_i(m.vector + 4, y)
            for address, expected in [(0xA299B0, hover), (0xA29AA0, drop)]:
                m.cpu.reg_write(UC_X86_REG_ECX, m.owner)
                self.assertEqual(m.integer(address), expected & 0xffffffff, (x, y))
        self.assertEqual([m.integer(0xA29850, 1 << i) for i in range(5)], [3, 1, 5, 7, 9])

    def test_native_request(self):
        """提供背包槽和普通字段读取桩，保留原 A29CE0 的跳孔、打包和 B3CB00。"""
        m = DungeonMachine()
        m.parts = []
        m.write_i(0x11628BC, m.owner)
        m.write_i(m.owner, m.owner_table)
        m.write_i(m.owner_table + 0x18, m.code + 0x400)
        m.write_i(m.owner_table + 0x120, m.code + 0x420)
        m.write_i(m.owner + 8, 40681)
        m.cpu.mem_write(m.code + 0x400, bytes.fromhex('8b c1 c3'))
        m.cpu.mem_write(m.code + 0x420, bytes.fromhex('b8 c4281601 c3'))
        m.cpu.mem_write(0x486430, bytes.fromhex('b8 04000000 c20400'))
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.write_i(0x11628C8, m.vector)
        m.write_i(0x11628CC, m.vector + 72)
        m.write_i(0x11628C0, m.table)
        m.write_i(m.table + 0x10, 5)
        m.write_i(m.table + 0x20, m.table + 0x200)
        for i, (slot, item) in enumerate([(173, 2054), (-1, 2052), (169, 2056)]):
            m.write_i(m.table + 0x200 + i*4, int(slot != -1))
            m.write_i(0x11628A8 + i*4, slot)
            m.write_i(m.vector + i*24 + 8, item)
            m.write_i(m.vector + i*24 + 16, i)
        m.run(0xA29CE0, 0xA29F60)
        self.assertEqual(struct.unpack_from('<H', m.parts[0], 1)[0], 214)
        self.assertEqual(b''.join(m.parts[1:]), struct.pack('<HIBHIBHIB', 4, 40681, 2, 173, 2054, 0, 169, 2056, 2))

    def test_native_reply(self):
        """执行 414F38 到公共出口，保留原读游标、循环、余量和报错分派，截取实际消费者参数。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        m = DungeonMachine()
        m.write_i(0x108C6F4, m.owner)
        m.write_i(0x108C6F0, m.owner)
        m.write_i(m.owner + 0x74, m.owner)
        m.write_i(m.owner, m.owner_table)
        set_count = m.code + 0x440
        m.write_i(m.owner_table + 0x30, set_count)
        m.write_i(0x107F5AC, m.code + 0x480)
        calls = []

        def record(cpu, address, size, data):
            """记录查槽、设数量、回装扮页、读错误词条或撤销暂放时传入的第一个参数。"""
            value = None if address == 0xA2AFD0 else m.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4)
            calls.append((address, value))

        for address in (0x421590, 0x4498C0, 0xA298C0, 0xB2EB90, 0xA2AFD0, m.code + 0x480):
            m.cpu.mem_write(address, b'\xc3')
        m.cpu.mem_write(0x404320, b'\xb8' + struct.pack('<I', m.owner) + bytes.fromhex('c20400'))
        for address in (0x968520, set_count):
            m.cpu.mem_write(address, bytes.fromhex('c20400'))
        m.cpu.mem_write(0x951100, bytes.fromhex('c20800'))
        for address in (0x404320, set_count, 0x968520, 0xB2EB90, 0xA2AFD0):
            m.cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)
        m.write_i(m.bp + 12, 1)
        m.packet(struct.pack('<BHIHI', 2, 171, 0, 169, 7), [(0x414F38, 0x41FFD5, 0)])
        self.assertEqual(calls, [(0x404320, 171), (set_count, 0), (0x404320, 169),
                                 (set_count, 7), (0x968520, 0)])
        m.write_i(m.bp + 12, 0)
        for error, message in [(17, 0xA454), (4, 0xA455)]:
            calls.clear()
            m.packet(bytes([error]), [(0x414F38, 0x41FFD5, 0)])
            self.assertEqual(calls, [(0xB2EB90, message), (0xA2AFD0, None)])

    def test_packages(self):
        """分别通过独立 Python 目录与 Rust 只读工具复核新包和原包正文。"""
        root = ROOT / 'dnf-client'
        client = load_sources()['client']
        key_data = filename_key(ROOT / 'raw-exe/DNF.exe')

        def entries(path):
            """保留相同文件的原归档位置。"""
            with path.open('rb') as f:
                return {e['path'].lower(): e for e in read_index(f, path.stat().st_size, key_data)}

        def read(path, entry):
            """按目录偏移读取单个正文。"""
            with path.open('rb') as f:
                f.seek(entry['offset'])
                return f.read(entry['bytes'])

        for name in ('emblem-window-resources.json', 'avatar-iconslot-resources.json',
                     'item-count-resources.json', 'emblem-window-audio.json'):
            manifest = json.loads((root / name).read_bytes())
            for pack in manifest['packages']:
                target = root / (pack.get('output') or pack['path'])
                source = client / (pack.get('source') or 'SoundPacks/sounds_ui.npk')
                self.assertEqual(hashlib.sha256(source.read_bytes()).hexdigest(), pack['source_sha256'])
                self.assertEqual(hashlib.sha256(target.read_bytes()).hexdigest(), pack['sha256'])
                before, after = entries(source), entries(target)
                self.assertLess(after.keys(), before.keys())
                result = subprocess.run([BINARY.with_name('npk-tool'+BINARY.suffix), 'list', target],
                                        capture_output=True, check=True, timeout=30)
                self.assertCountEqual([e['path'].lower() for e in json.loads(result.stdout)], after)
                for path, entry in after.items():
                    body = read(target, entry)
                    self.assertEqual(body, read(source, before[path]))
                    if path.endswith('.img'):
                        expected = {'sprite/interface/avatar_inchant.img': 11, 'sprite/interface/mininumberset.img': 10,
                                    'sprite/interface/avatar_iconslot.img': 10}
                        self.assertEqual(len(parse_img(body)['frames']), expected[path])


class EmblemSession(unittest.TestCase):
    """正式服务端使用独占的角色数据库，不连接用户服。"""
    setUp = equipment.EquipmentSession.setUp
    start = equipment.EquipmentSession.start
    stop = equipment.EquipmentSession.stop
    tearDown = equipment.EquipmentSession.tearDown
    peer = equipment.EquipmentSession.peer
    ui = equipment.EquipmentSession.ui
    seed = equipment.EquipmentSession.seed

    def test_icon_pixels(self):
        """相同编号的空孔、半满孔和穿戴三孔各由自身实例决定，逐像素与 EXE 和 IMG 比较。"""
        empty = [(1, 0), (1, 0)]
        half = [(1, 0), (1, 2050)]
        worn = [(16, 2054), (4, 2056), (4, 0)]
        self.seed([(1, 0, 39000, 0, 0, sockets(*empty), 0),
                   (1, 1, 39000, 0, 0, sockets(*half), 0),
                   (3, 3, 40681, 0, 0, sockets(*worn), 0)]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=30')
        report, path = self.ui(OPEN + [pointer(310, 200)], 'icon-slots')
        rows = equipment.png(path)[2]
        for control, pairs in [('avatar-item:0', empty), ('avatar-item:1', half), ('worn:3', worn)]:
            check_icon_pixels(self, rows, state(report, 'inventory:' + control)['position'], pairs)

    def test_overwrite(self):
        """临时替换、取回、二次确认取消和成功覆盖，原徽章不返还，重登保留同一实例。"""
        original = sockets((1, 2055), (1, 0))
        self.seed([(1, 0, 39000, 1, 1, original, 0), (0, 169, 2050, 1, 0, b'', 0),
                   (0, 170, 2056, 2, 0, b'', 0)]).close()
        events = OPEN + open_window() + [checkpoint('empty')]
        events += drag((358, 285), FIRST) + [pointer(*FIRST), checkpoint('held')]
        events += drag((388, 285), FIRST) + [pointer(*FIRST), checkpoint('replaced')]
        events += drag(FIRST, FIRST) + [pointer(*FIRST), checkpoint('returned')]
        events += drag((358, 285), FIRST) + [click('jewel:accept'), checkpoint('confirm'),
                                           click('jewel:confirm:cancel'), checkpoint('cancelled')]
        events += [click('inventory:avatar-page:0')] + open_window()
        events += drag((388, 285), SECOND) + drag((358, 285), FIRST)
        events += [click('jewel:accept'), click('jewel:confirm:accept'), WAIT, checkpoint('done')]
        report, _ = self.ui(events, 'replace')
        points = report['checkpoints']
        self.assertTrue(state(points['empty'], 'jewel:accept')['disabled'])
        self.assertEqual(state(points['empty'], 'jewel:socket:0')['position'], [92, 246])
        self.assertNotIn('inventory:avatar-item:169', points['held']['control_names'])
        self.assertIn('inventory:avatar-item:169', points['replaced']['control_names'])
        self.assertIn('点击鼠标左键可取出', ''.join(texts(points['held']['ui']['item_info'])))
        self.assertEqual(points['replaced']['ui']['item_info']['id'], 2056)
        self.assertEqual(points['returned']['ui']['item_info']['id'], 2055)
        self.assertTrue(state(points['returned'], 'jewel:accept')['disabled'])
        self.assertIn('jewel:confirm:accept', points['confirm']['control_names'])
        self.assertNotIn('jewel:accept', points['confirm']['control_names'])
        for name in ['held', 'replaced', 'returned', 'confirm', 'cancelled']:
            self.assertEqual(inventory(points[name]), inventory(points['empty']), name)
        expected = sockets((1, 2050), (1, 2056))
        for p in (points['done'], self.ui(ENTER, 'relogin')[0]):
            bag = inventory(p)
            self.assertEqual(bytes(bag['1']['0']['avatar_sockets']), expected)
            self.assertEqual({slot: (i['id'], i['additional']) for slot, i in bag['0'].items()
                              if int(slot) >= 169}, {'170': (2056, 1)})

    def test_wrong_color_and_cancel(self):
        """错误色弹窗、边界、最后一枚被暂存、关闭与重新打开不泄露旧孔状态。"""
        original = sockets((1, 0), (1, 0))
        self.seed([(1, 0, 39000, 1, 1, original, 0), (0, 169, 2051, 1, 0, b'', 0),
                   (0, 170, 2050, 1, 0, b'', 0)]).close()
        events = OPEN + open_window() + drag((358, 285), FIRST) + [checkpoint('bad'), click('dialog-ok')]
        events += drag((388, 285), (97, 333)) + [checkpoint('outside')]
        events += drag((388, 285), (97, 246)) + [checkpoint('inside'), dict(type='key', key='Escape'),
                                             checkpoint('closed'), click('inventory:avatar-page:0')]
        events += open_window() + [checkpoint('again'), click('jewel:cancel')]
        result, _ = self.ui(events, 'cancel')
        points = result['checkpoints']
        self.assertIn('只能镶嵌红色的徽章', json.dumps(points['bad'], ensure_ascii=False))
        for name in ('outside', 'again'):
            self.assertTrue(state(points[name], 'jewel:accept')['disabled'])
        self.assertFalse(state(points['inside'], 'jewel:accept')['disabled'])
        self.assertIn('inventory:avatar-item:170', points['closed']['control_names'])
        self.assertEqual(bytes(inventory(result)['1']['0']['avatar_sockets']), original)

    def test_three_slots(self):
        """白金居中、左右绿孔共用一堆；装扮在背包时无技能加级，穿脱后加级和属性均可还原。"""
        self.seed([(1, 0, 40681, 1, 0, sockets((16, 0), (4, 0), (4, 0)), 0),
                   (0, 169, 2054, 1, 0, b'', 0), (0, 170, 2056, 2, 0, b'', 0)]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=30')
        events = OPEN + [checkpoint('base')] + equipment.right_click(358, 285) + [checkpoint('coat')]
        events += equipment.right_click(520, 158) + open_window()
        for src, dst in [(388, 227), (358, 163), (388, 96)]:
            events += drag((src, 285), (dst, 292))
        events += [checkpoint('three'), click('jewel:accept'), WAIT, checkpoint('bag')]
        events += equipment.right_click(358, 285) + [checkpoint('worn')]
        events += equipment.right_click(520, 158)
        result, _ = self.ui(events, 'platinum')
        points = result['checkpoints']
        self.assertEqual([state(points['three'], f'jewel:socket:{i}')['position'][0] for i in range(3)],
                         [126, 59, 193])
        self.assertNotIn('169', inventory(points['bag'])['0'])
        self.assertNotIn('170', inventory(points['bag'])['0'])
        self.assertEqual(bytes(inventory(result)['1']['0']['avatar_sockets']),
                         sockets((16, 2054), (4, 2056), (4, 2056)))
        # 40681 自身的 [skill levelup] 和 2054 的 [enchant] 各给技能 46 一级。
        for p, level in [(points['base'], 1), (points['coat'], 2), (points['bag'], 1),
                         (points['worn'], 3), (result, 1)]:
            skill = next(s['icon'] for s in p['game_ui']['hud']['skill_slots'] if s['icon'] and s['icon']['id'] == 46)
            self.assertEqual((skill['level'], skill['learned_level']), (level, 1))
        self.assertEqual(result['game_ui']['status']['attributes'], points['base']['game_ui']['status']['attributes'])

    def test_reserved_count(self):
        """用只剩一枚的图标作底，在同一位置按原 IMG 合成两枚、三枚的角标，再逐像素比较。"""
        from reference_npk import resolve
        original = sockets((1, 0), (1, 0))
        self.seed([(1, 0, 39000, 1, 0, original, 0), (0, 169, 2050, 3, 0, b'', 0)]).close()
        events = OPEN + open_window()
        for count, slot in [(3, None), (2, FIRST), (1, SECOND)]:
            if slot:
                events += drag((358, 285), slot)
            events += [pointer(304, 195), dict(type='checkpoint', name=str(count),
                                              screenshot=str(self.root/f'count{count}.png'))]
        events += [dict(type='key', key='I'), dict(type='key', key='I')]
        result, _ = self.ui(events, 'counts')
        self.assertNotIn('jewel:accept', result['control_names'])
        for point in [*result['checkpoints'].values(), result]:
            self.assertEqual(inventory(point)['0']['169']['additional'], 3)
            self.assertEqual(bytes(inventory(point)['1']['0']['avatar_sockets']), original)
        base = b''.join(equipment.png(self.root/'count1.png')[2])
        ref = equipment.Reference()
        path = 'sprite/interface/skillbuywindow.img'
        for count in (2, 3):
            digit = 13 + 1 + count
            frame = resolve(ref.images[path][1], digit)[1]
            x, y = 344 + 27 - frame['canvas_width'], 271 + 1
            ref.canvas = bytearray(base)
            ref.sprite(path, digit, (x, y))
            actual = b''.join(equipment.png(self.root/f'count{count}.png')[2])
            for line in range(y, y + frame['canvas_height']):
                start = (WIDTH * line + INSET + x) * 3
                end = start + 3 * frame['canvas_width']
                self.assertEqual(actual[start:end], ref.canvas[start:end], (count, line))

    def test_rejected(self):
        """频道返回 17 时保留原孔和来源，关闭错误提示后可以按原数量重试。"""
        original = sockets((1, 0), (1, 0))
        self.seed([(1, 0, 39000, 1, 0, original, 0), (0, 169, 2050, 1, 0, b'', 0)]).close()
        mysql_database.ddl(self.root/'characters.json',
                           "CREATE TRIGGER refuse BEFORE DELETE ON character_items FOR EACH ROW "
                           "BEGIN IF OLD.slot=169 THEN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='test rollback'; END IF; END")
        events = OPEN + open_window() + drag((358, 285), FIRST)
        events += [click('jewel:accept'), WAIT, checkpoint('refused'), click('dialog-ok'),
                   click('inventory:avatar-page:0')] + open_window() + drag((358, 285), SECOND)
        result, _ = self.ui(events, 'refused')
        refused = result['checkpoints']['refused']
        self.assertIn('缺少需要镶嵌的徽章', json.dumps(refused, ensure_ascii=False))
        self.assertIn('inventory:avatar-item:169', refused['control_names'])
        self.assertFalse(state(result, 'jewel:accept')['disabled'])
        for point in (refused, result):
            self.assertEqual(inventory(point)['0']['169']['additional'], 1)
            self.assertEqual(bytes(inventory(point)['1']['0']['avatar_sockets']), original)

    def test_stack_limit(self):
        """2050 未声明上限，验证 +218 的默认值以及超出上限一枚时拒绝下发。"""
        from test_town_presence import TownPresence
        p = self.seed([(1, 0, 39000, 1, 0, sockets((1, 0), (1, 0)), 0),
                       (0, 169, 2050, 1_000_001, 0, b'', 0)])
        p.send(4, bytes(1))
        with self.assertRaises((EOFError, ConnectionError)):
            p.receive()
        p.close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE character_items SET additional=1000000 WHERE space=0 AND slot=169')
        p = self.peer()
        p.roster()
        TownPresence.select(self, p, 0)
        p.send(214, struct.pack('<HIBHIB', 0, 39000, 1, 169, 2050, 1))
        self.assertEqual(p.receive(), (1, 214, struct.pack('<BBHI', 1, 1, 169, 999999)))
        self.assertEqual(p.receive()[2][-30:], sockets((1, 0), (1, 2050)))

    def test_atomic(self):
        """真实 214 的非法第二项、重复旧编号、同堆不足和 SQL 拒写都须回滚，随后仍能提交。"""
        from test_town_presence import TownPresence
        original = sockets((1, 2055), (1, 0))
        p = self.seed([(1, 0, 39000, 1, 0, original, 0), (0, 169, 2050, 1, 0, b'', 0),
                       (0, 170, 2055, 2, 0, b'', 0), (0, 171, 2051, 1, 0, b'', 0)])
        TownPresence.select(self, p, 0)

        def send(*items):
            """直接对照原 2、4、1 字节顺序写出按孔请求。"""
            p.send(214, struct.pack('<HIB', 0, 39000, len(items))
                   + b''.join(struct.pack('<HIB', *i) for i in items))
            return p.receive()

        first = (169, 2050, 0)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            def rows():
                """在独立连接上观察已提交的记录。"""
                return db.execute('SELECT * FROM character_items ORDER BY space,slot').fetchall()

            old = rows()
            for pair in [(169, 2050, 1), (170, 2050, 1), (171, 2051, 1), (170, 2055, 0), (170, 2055, 2)]:
                self.assertEqual(send(first, pair), (1, 214, bytes([0, 17])))
                self.assertEqual(rows(), old)
            self.assertEqual(send((170, 2055, 0)), (1, 214, bytes([0, 17])))
            mysql_database.ddl(self.root/'characters.json',
                               "CREATE TRIGGER refuse BEFORE UPDATE ON character_items FOR EACH ROW "
                               "BEGIN IF OLD.slot=170 THEN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='test rollback'; END IF; END")
            self.assertEqual(send(first, (170, 2055, 1)), (1, 214, bytes([0, 17])))
            self.assertEqual(rows(), old)
            mysql_database.ddl(self.root/'characters.json', 'DROP TRIGGER refuse')
            self.assertEqual(send(first, (170, 2055, 1)), (1, 214, struct.pack('<BBHIHI', 1, 2, 169, 0, 170, 1)))
            notice = p.receive()
            self.assertEqual((notice[0], notice[1], notice[2][0]), (0, 14, 1))
            self.assertEqual(notice[2][-30:], sockets((1, 2050), (1, 2055)))

    def test_entry(self):
        """214 耗尽徽章后仍可使用同一频道校验进入洛兰。"""
        self.seed([(1, 0, 39000, 1, 0, sockets((1, 0), (1, 0)), 0),
                   (0, 169, 2050, 2, 0, b'', 0)]).close()
        events = gate_events()
        events[3:3] = (OPEN[3:] + open_window() + drag((358, 285), FIRST) + drag((358, 285), SECOND)
                       + [click('jewel:accept'), WAIT, checkpoint('done'), dict(type='key', key='Escape')])
        events += [click('worldmap-dungeon-0'), WAIT, dict(type='tick', milliseconds=1000),
                   WAIT, dict(type='tick', milliseconds=2400)]
        result, _ = self.ui(events, 'emblem-entry')
        self.assertNotIn('169', inventory(result['checkpoints']['done'])['0'])
        self.assertEqual(result['flow']['page'], 'dungeon')
