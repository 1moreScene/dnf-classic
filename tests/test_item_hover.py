"""以真实物品实例、原始脚本和离屏像素检查 42、119 号说明及公共格子命中。"""
from viewport import INSET, WIDTH
import json
import mysql_database
from contextlib import closing
import struct
import subprocess
import unittest

import test_equipment as equipment
from test_pvf import ROOT, BINARY
from test_skill_info import checkpoint, texts
from test_skill_quickslot import ENTER, key, pointer
from test_ui_runtime import png


def click(control):
    """使用控件真实点击路径切换窗口和页签。"""
    return dict(type='click', control=control)


OPEN = ENTER + [dict(type='key', key='I')]


class ItemHover(unittest.TestCase):
    """在隔离数据库中插入实例，经真实服务端登录下发。"""
    setUp = equipment.EquipmentSession.setUp
    start = equipment.EquipmentSession.start
    stop = equipment.EquipmentSession.stop
    tearDown = equipment.EquipmentSession.tearDown
    peer = equipment.EquipmentSession.peer
    ui = equipment.EquipmentSession.ui
    seed = equipment.EquipmentSession.seed

    def test_weapon_upgrade(self):
        """同编号不同实例，按原版强化、增幅指令复核背包及穿戴说明的数值和顺序。"""
        from reference_equipment_stats_exe import OriginalEquipment
        from reference_pvf import Archive
        from test_equipment_stats import item
        native = OriginalEquipment(Archive.open(ROOT / 'dnf-client/Script.pvf'))
        self.seed([(0, 9, 27040, 0, 17, b'', 0), (0, 10, 27040, 0, 17, b'', 0),
                   (3, 9, 27040, 0, 17, b'', 0)]).close()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('UPDATE character_items SET attribute=32 WHERE space=0 AND slot=9')
            db.execute('UPDATE character_items SET attribute=44 WHERE space=0 AND slot=10')
            db.execute('UPDATE character_items SET attribute=12,enhance_type=3,enhance_value=17 WHERE space=3')
        events = OPEN + [pointer(334, 206), checkpoint('plain'), pointer(364, 206), checkpoint('up'),
                         pointer(509, 118), checkpoint('amp'), dict(type='key', key='M'),
                         pointer(246, 163), checkpoint('personal'), key('F6', True), checkpoint('detail')]
        points = self.ui(events, 'weapon-upgrade')[0]['checkpoints']
        for name, level, option in [('plain', 32, 0), ('up', 44, 0), ('amp', 12, 3),
                                   ('personal', 12, 3), ('detail', 12, 3)]:
            page = points[name]['ui']['item_info']
            lines = texts(page)
            ignore, _, addition = native.evaluate(item(27040, 9, level, option))
            expected = []
            for label, value in zip(('物理攻击力', '魔法攻击力'), ignore):
                if value:
                    bonus = f' 无视防御的{label} +{value}'
                    expected.append(bonus)
                    index = lines.index(bonus)
                    self.assertTrue(lines[index - 1].startswith(label), lines)
                    self.assertEqual(page['entries'][index]['color'], 0xffedd568)
            self.assertEqual([line for line in lines if '无视防御' in line], expected)
            self.assertEqual([line for line in lines if '异次元力量' in line],
                             [f'增幅 : 异次元力量 + {addition}'] if option else [])

    def test_defense_upgrade(self):
        """同一绑腿在背包和穿戴栏分别取实例，腕部取魔法减伤，零整数不挤掉百分比。"""
        from reference_equipment_stats_exe import OriginalEquipment
        from reference_pvf import Archive
        from test_equipment_stats import item
        native = OriginalEquipment(Archive.open(ROOT / 'dnf-client/Script.pvf'))
        self.seed([(0, 9, 12912, 0, 32, b'', 0), (0, 10, 12912, 0, 32, b'', 0),
                   (3, 13, 12912, 0, 32, b'', 0), (3, 17, 22065, 0, 0, b'', 0)]).close()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.executemany('UPDATE character_items SET attribute=? WHERE space=0 AND slot=?', [(32, 9), (33, 10)])
            db.execute('UPDATE character_items SET attribute=31 WHERE space=3')
        events = OPEN + [pointer(334, 206), checkpoint('plain'), pointer(364, 206), checkpoint('low'),
                         pointer(403, 86), checkpoint('pants'), key('F6', True), checkpoint('detail'),
                         key('F6', False), pointer(477, 86), checkpoint('bracelet')]
        points = self.ui(events, 'defense-upgrade')[0]['checkpoints']
        for name, level in [('plain', 32), ('low', 33), ('pants', 31), ('detail', 31), ('bracelet', 31)]:
            with self.subTest(name=name):
                page = points[name]['ui']['item_info']
                lines = texts(page)
                number, slot, kind = (22065, 17, 1) if name == 'bracelet' else (12912, 13, 0)
                label = ('物理', '魔法')[kind]
                fixed, rates, _ = native.evaluate(item(number, slot, level))
                expected = []
                if fixed[kind]:
                    expected.append(f' 所受{label}伤害 -{fixed[kind]}')
                if rates[kind]:
                    rate = f'{rates[kind]:.2f}'.rstrip('0').rstrip('.')
                    expected.append(f' 所受{label}伤害追加减少 {rate}%')
                self.assertEqual([line for line in lines if line.startswith(' 所受')], expected)
                start = next(i for i, line in enumerate(lines) if line.startswith(label + '防御力')) + 1
                self.assertEqual(lines[start:start + len(expected)], expected)
                for entry in page['entries'][start:start + len(expected)]:
                    self.assertEqual(entry['color'], 0xffedd568)

    def test_weapon_attack_speed(self):
        """巨剑和太刀只显示攻速档位，保留施放速度和戒指的攻速百分比。"""
        self.seed([(0, 9, 27540, 0, 50, b'', 0), (0, 10, 27685, 0, 50, b'', 0),
                   (0, 11, 24032, 0, 0, b'', 0)]).close()
        result, _ = self.ui(OPEN + [
            pointer(334, 206), checkpoint('slow'), pointer(364, 206), checkpoint('fast'),
            pointer(394, 206), checkpoint('ring')], 'speed')
        pages = {k: texts(v['ui']['item_info']) for k, v in result['checkpoints'].items()}
        for key, speed, cast in [('slow', '缓慢攻击速度', '施放速度 -2%'),
                                 ('fast', '快速攻击速度', '施放速度 +4%')]:
            with self.subTest(key=key):
                self.assertEqual([line for line in pages[key] if '攻击速度' in line], [speed])
                self.assertIn(cast, pages[key])
        self.assertIn('攻击速度 +3%', pages['ring'])

    def test_quality_and_price(self):
        """同件上衣用五个实例种子覆盖五档品级，分别检查耐久折价与左右栏。"""
        native = json.loads((ROOT/'docs/resources/evidence/item-hover.json').read_bytes())['grade_and_price']
        cases = [(s['seed'], n) for s, n in zip(native['samples'], (0, 1, 40, 20, 40), strict=True)]
        self.seed([(0, 9+i, 11307, seed, durability, b'', 0)
                   for i, (seed, durability) in enumerate(cases)]).close()
        events = OPEN.copy()
        for i in range(len(cases)):
            events += [pointer(334+30*i, 206), checkpoint(f'grade{i}')]
        result, _ = self.ui(events, 'grade')
        pages = [result['checkpoints'][f'grade{i}']['ui']['item_info'] for i in range(len(cases))]
        for i, page in enumerate(pages):
            rows = page['entries']
            for name, value in zip(('力量', '体力', '物理防御力'), native['samples'][i]['stats'], strict=True):
                self.assertIn(f'{name} {value:+}', texts(page))
            self.assertEqual([(r['text'], r['color'], r['alignment']) for r in rows if r['row'] == 7],
                             [(native['labels'][i], native['colors'][i], 2)])
            price = native['prices'][i]
            self.assertEqual([(r['text'], r['alignment']) for r in rows if r['row'] == 4],
                             [('4.2kg', 0)] + ([(f'{price:,}金币', 2)] if price else []))
        page = pages[2]
        self.assertEqual(page['rows'], 15)
        self.assertEqual([(r['row'], r['alignment'], r['text']) for r in page['entries']], [
            (0, 0, '守护者的意志之衣'), (1, 0, 'Steady Will Coat of Defending Pe'), (2, 0, 'rson'),
            (4, 0, '4.2kg'), (4, 2, '8,480金币'), (5, 0, '重甲'), (5, 2, '上衣'),
            (6, 0, '耐久度 40/40'), (6, 2, '无法交易'), (7, 2, '中级'),
            (9, 0, '物理防御力 +2736'), (10, 0, '力量 +24'), (11, 0, '体力 +15'),
            (12, 0, '抗魔值 +12'), (14, 0, '硬直 +24')])
        self.assertEqual([r['color'] for r in page['entries'] if r['row'] >= 9],
                         [0xffffffff]*4 + [0xffedd568])
        entries = page['set']['entries']
        self.assertEqual((entries[1]['row'], entries[1]['text']), (2, '守护者的意志项链'))
        self.assertEqual([r['row'] for r in entries if '套装效果' in r['text']], [11, 14, 18])

    def test_main(self):
        """空穿戴、同编号不同耐久、切换简详、套装以及使用效果。"""
        self.seed([(0, 3, 1000, 7, 0, b'', 0), (0, 9, 27000, 0, 17, b'', 0),
                   (0, 10, 10034, 0, 16, b'', 0), (0, 11, 10020, 0, 3, b'', 0),
                   (0, 13, 26495, 0, 0, b'', 0), (0, 41, 10314572, 1, 0, b'', 0),
                   (3, 9, 27000, 0, 23, b'', 0)]).close()
        result, _ = self.ui(OPEN + [
            pointer(84, 441), checkpoint('stack'),
            pointer(509, 118), checkpoint('weapon'),
            pointer(371, 86), checkpoint('coat'),
            pointer(334, 206), checkpoint('bag'),
            pointer(362, 206), checkpoint('gap'),
            pointer(364, 206), checkpoint('short'),
            key('F6', True), key('F6', True), checkpoint('long'), key('F6', False),
            pointer(394, 206), checkpoint('set'),
            pointer(425, 207), checkpoint('empty'),
            pointer(364, 206), checkpoint('reset'),
            pointer(455, 207), checkpoint('missing-frame'),
            click('inventory:page:1'), pointer(334, 206), checkpoint('missing-image'),
            pointer(84, 441), dict(type='window_focus', value=False), checkpoint('blur'),
            dict(type='window_focus', value=True), pointer(114, 441)], 'items')
        points = {k: v['ui'] for k, v in result['checkpoints'].items()}
        stack = texts(points['stack']['item_info'])
        self.assertIn('野草莓', stack)
        # 数量为七，脚本没有 [value]，仍显示一件的重量及 [price] 折算后的单价。
        self.assertIn('0.02kg', stack)
        self.assertIn('20金币', stack)
        self.assertIn('恢复HP50点', ''.join(stack))
        self.assertIn('耐久度 23/35', texts(points['weapon']['item_info']))
        self.assertEqual(points['coat']['help']['text'], '[上衣]穿戴栏')
        self.assertNotIn('item_info', points['coat'])
        self.assertIn('破损的铁剑', texts(points['bag']['item_info']))
        self.assertIn('3.1kg', texts(points['bag']['item_info']))
        self.assertIn('54金币', texts(points['bag']['item_info']))
        self.assertIn('73金币', texts(points['weapon']['item_info']))
        self.assertIn('耐久度 17/35', texts(points['bag']['item_info']))
        weapon = texts(points['bag']['item_info'])
        self.assertIn('武器魔法技能 MP+15% 冷却时间+5%', ''.join(weapon))
        self.assertNotIn('武器魔法技能 MP+15% 冷却时间+5%', weapon)
        self.assertNotIn('item_hover', points['gap'])
        self.assertNotIn('item_info', points['gap'])
        # 同版本 45B5B0 以零为显式种子，先抽智力、精神、物防，再抽火冰抗与冰冻抗性。
        record = json.loads((ROOT/'docs/resources/evidence/item-hover.json').read_bytes())
        _, intelligence, spirit, defense, fire, water, freeze = record['quality'][0]['values']
        for stat, value in [('智力', intelligence), ('精神', spirit), ('物理防御力', defense),
                            ('火属性抗性', fire), ('冰属性抗性', water), ('冰冻抗性', freeze)]:
            self.assertIn(f'{stat} {value:+}', texts(points['short']['item_info']))
        self.assertFalse(points['short']['item_info']['detailed'])
        self.assertTrue(points['long']['item_info']['detailed'])
        self.assertNotEqual(texts(points['short']['item_info']), texts(points['long']['item_info']))
        self.assertEqual(points['short']['item_info'], points['reset']['item_info'])
        self.assertTrue(points['set']['item_info']['set']['entries'])
        self.assertNotIn('item_info', points['empty'])
        self.assertEqual(points['empty']['item_hover']['slot'], 12)
        for name, item in [('missing-frame', 26495), ('missing-image', 10314572)]:
            self.assertEqual(points[name]['item_info']['id'], item)
            self.assertTrue(points[name]['item_info']['entries'])
        self.assertNotIn('item_info', points['blur'])
        self.assertNotIn('item_hover', points['blur'])
        self.assertEqual(result['ui']['item_hover']['slot'], 4)

    def test_avatar_part_labels(self):
        """从原图、物品栏格框和中文点阵独立重画两页，逐像素比较格缝、边框及部位名。"""
        from reference_characters import region
        from test_town import TownReference

        self.seed([]).close()
        lines = (ROOT/'dnf-client/native/ui-numbered-zh.str').read_text('gbk').splitlines()
        strings = dict(line.split('>', 1) for line in lines if '>' in line)
        # 每行从左至右的 EQU 槽号和短名编号，以及原格区左上角和格框边长。
        parts = [(1, 23030), (0, 23031), (2, 23032),
                 (6, 23033), (3, 23028), (8, 23036),
                 (7, 23034), (4, 23029), (5, 23035)]
        grids = [('personal', 'personal:avatar-background', 'newwindowui/profile', 5, 158, 30),
                 ('inventory', 'inventory:decoration:11', 'newiteminventory', 11, 139, 32)]
        before = self.root/'labels.png'
        events = OPEN + [click('inventory:kind:1'), dict(type='key', key='M'),
                         click('personal:page:1'), dict(type='pointer_leave'),
                         dict(type='checkpoint', name='both', screenshot=str(before))]
        for group, bg, *_ in grids:
            controls = [f'{group}:avatar-worn-{kind}:{slot}' for slot, _ in parts
                        for kind in ('label', 'slot')]
            controls += [bg + suffix for suffix in (':grid:0', ':grid:1', ':grid:2', ':gap-left', ':gap-right')]
            events.extend(dict(type='visible', control=k, value=False) for k in controls)
        report, base = self.ui(events, 'no-slots')
        both = report['checkpoints']['both']
        states = dict(zip(both['control_names'], both['ui']['states']))
        actual, bare = (b''.join(png(path)[2]) for path in (before, base))
        ref = TownReference()
        ref.canvas = bytearray(bare)
        height = max(face.height for face in ref.fonts)
        shade = bytes((v * 127 + 127) // 255 for v in range(256))
        for group, bg, image, frame, dx, side in grids:
            origin = states[bg]['position']
            left, top = origin[0] + dx, origin[1] + 27
            w, h = 66 + side, 68 + side
            ref.sprite(f'interface/{image}.img', frame, origin, clip=(left, top, left+w, top+h))
            for index, (slot, number) in enumerate(parts):
                self.assertIsNone(states[f'{group}:avatar-worn-label:{slot}']['text'])
                x, y = left + index % 3 * 33, top + index // 3 * 34
                # 仅替换原格框范围，保留来自原图的每一个间隔像素。
                for row in range(y, y + side):
                    start = (row * WIDTH + INSET + x) * 3
                    end = start + side * 3
                    ref.canvas[start:end] = bare[start:end].translate(shade)
                ref.sprite('interface/windowcommon.img', 57, (x + side//2 - 15, y + side//2 - 15))
                label = strings[str(number)]
                ref.text(label, (x + (side-ref.text_width(label))//2, y + (side-height)//2),
                         (0x4d, 0x4b, 0x42))
            area = (left, top, w, h)
            self.assertTrue(region(ref.canvas, area) == region(actual, area), group)

    def test_personal_worn_items(self):
        """比较两个窗口的绑定边框、实际穿戴实例、原版命中和换页后的装扮预览。"""
        from reference_characters import region
        from reference_item_move_exe import OriginalItemMove

        sockets = struct.pack('<HIHI', 1, 2050, 1, 0) + bytes(18)
        self.seed([(3, 9, 27044, 123, 23, b'', 0), (3, 0, 39000, 0, 1, sockets, 0)]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=5')
        screen = self.root/'personal.png'
        empty = self.root/'personal-empty.png'
        events = OPEN + [
            dict(type='key', key='M'), dict(type='pointer_leave'),
            dict(type='checkpoint', name='both', screenshot=str(screen)),
            pointer(509, 118), checkpoint('inventory'),
            pointer(246, 163), checkpoint('weapon'),
            key('F6', True), checkpoint('detail'), key('F6', False),
            pointer(273, 190), checkpoint('edge'), pointer(274, 190), checkpoint('gap'),
            pointer(72, 160), dict(type='checkpoint', name='empty', screenshot=str(empty)),
            click('personal:page:1'), checkpoint('avatar'),
            dict(type='tick', milliseconds=800), pointer(233, 158), checkpoint('head'),
            pointer(261, 158), checkpoint('outside'),
            pointer(160, 78), dict(type='mouse', down=True), pointer(220, 110),
            dict(type='mouse', down=False), pointer(293, 190), checkpoint('moved'),
            click('personal:page:0'), pointer(293, 190), checkpoint('back'),
            dict(type='key', key='M'), checkpoint('closed')]
        report, _ = self.ui(events, 'personal-items')
        points = report['checkpoints']
        ui = {k: p['ui'] for k, p in points.items()}
        native = OriginalItemMove()
        for name, page, x, y in [('weapon', 0, 246, 163), ('edge', 0, 273, 190),
                                 ('gap', 0, 274, 190), ('empty', 0, 72, 160),
                                 ('head', 1, 233, 158), ('outside', 1, 261, 158)]:
            slot = native.personal_hit(page, (42, 88), x, y)
            hit = ui[name].get('item_hover')
            if slot == 23:
                self.assertIsNone(hit, name)
            else:
                self.assertEqual((hit['context'], hit['space'], hit['slot']), (19, 3, slot), name)
        self.assertEqual(ui['weapon']['item_info']['entries'], ui['inventory']['item_info']['entries'])
        self.assertEqual(ui['weapon']['item_info']['id'], 27044)
        self.assertTrue(ui['detail']['item_info']['detailed'])
        pixels = b''.join(png(screen)[2])
        # 指针在空位右下角，左上区域不应出现物品栏的蓝色高亮。
        corner = (45, 133, 20, 20)
        self.assertEqual(region(pixels, corner), region(b''.join(png(empty)[2]), corner))
        # AttachIcon 四角透明，两个窗口底图不同。其余像素包含四条完整的实色边。
        for dx, dy, width, height in [(1, 0, 26, 1), (0, 1, 28, 26), (1, 27, 26, 1)]:
            self.assertEqual(region(pixels, (246+dx, 163+dy, width, height)),
                             region(pixels, (509+dx, 118+dy, width, height)))
        for name in ('gap', 'empty', 'avatar', 'outside', 'back', 'closed'):
            self.assertNotIn('item_info', ui[name], name)
        for name, frame in [('avatar', 0), ('head', 2)]:
            states = dict(zip(points[name]['control_names'], ui[name]['states']))
            self.assertNotIn('personal:equipment:9', states)
            self.assertEqual(states['personal:avatar:0']['position'], [233, 158])
            self.assertNotIn('personal:avatar-worn-label:0', states)
            self.assertEqual(states['personal:circle']['position'], [42, 237])
            preview = states['personal:preview:0-0']
            self.assertEqual(preview['position'], [102, 268])
            self.assertEqual(preview['animation']['frame'], frame)
        for name, position in [('head', [233, 158]), ('moved', [293, 190])]:
            self.assertEqual(ui[name]['item_hover']['position'], position)
            self.assertEqual(ui[name]['item_info']['id'], 39000)
            self.assertIn('HP MAX +100', texts(ui[name]['item_info']))
        self.assertNotIn('personal:avatar:0', points['back']['control_names'])

    def test_set_windows(self):
        """穿戴整套和三件首饰，分别悬停主件、从件、同编号背包副本与计件装备。"""
        worn = [(11, 10073), (13, 12072), (12, 14067), (14, 18059), (15, 16058),
                (16, 20120), (17, 22115), (18, 24125)]
        self.seed([(3, slot, item, 0, int(slot < 16), b'', 0) for slot, item in worn] +
                  [(0, 9, 10073, 0, 1, b'', 0), (0, 10, 10134, 0, 1, b'', 0)]).close()
        # 防具要求 30 或 35 级，使用符合穿戴条件的临时角色通过登录校验。
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=35')
        report, _ = self.ui(OPEN + [
            pointer(371, 86), checkpoint('master'),
            key('F6', True), checkpoint('detail'), key('F6', False),
            pointer(403, 86), checkpoint('member'),
            pointer(334, 206), checkpoint('copy'),
            pointer(364, 206), checkpoint('pieces')], 'sets')
        entries = {key: point['ui']['item_info']['set']['entries']
                   for key, point in report['checkpoints'].items()}
        self.assertEqual(entries['master'], entries['member'])
        self.assertIn('20秒', ''.join(row['text'] for row in entries['detail']))
        self.assertNotIn('20秒', ''.join(row['text'] for row in entries['master']))
        for name, color in [('master', 0xffedd568), ('copy', 0xff808080)]:
            rows = entries[name]
            self.assertEqual(sum(row['color'] == 0xff1eff78 for row in rows), 6)
            self.assertEqual(next(row['color'] for row in rows if '攻击时' in row['text']), color)
        self.assertEqual([(row['text'], row['color']) for row in entries['pieces']
                          if '套装效果' in row['text']],
                         [('[3]套装效果', 0xff1eff96), ('[5]套装效果', 0xff808080),
                          ('[8]套装效果', 0xff808080)])

    def test_inventory_pages(self):
        """五页真实槽号、六个快捷格和装扮、徽章、宠物各页。"""
        sockets = struct.pack('<HIHI', 1, 2050, 1, 0) + bytes(18)
        self.seed([(1, 0, 39000, 0, 1, sockets, 0), (0, 169, 2050, 1, 0, b'', 0),
                   (7, 0, 63000, 1, 0, b'', 0)]).close()
        events = OPEN.copy()
        expected = {}
        for i in range(6):
            name = f'hud{i}'
            events += [pointer(84+30*i+27, 468), checkpoint(name)]
            expected[name] = (0, 0, 3+i)
        for i, slot in enumerate([9, 41, 73, 137, 105]):
            name = f'main{i}'
            events += [click(f'inventory:page:{i}'), pointer(334, 206), checkpoint(name)]
            expected[name] = (1, 0, slot)
        events += [click('inventory:kind:1'), pointer(507, 111), checkpoint('head'),
                   pointer(344, 271), checkpoint('avatar'), click('inventory:avatar-page:1'),
                   pointer(344, 271), checkpoint('jewel'), click('inventory:kind:2'),
                   pointer(341, 90), checkpoint('pet'), pointer(344, 247), checkpoint('creature')]
        expected.update(head=(2, 3, 0), avatar=(2, 1, 0), jewel=(2, 0, 169),
                        pet=(3, 3, 19), creature=(3, 7, 0))
        for i, slot in enumerate([140, 189], 1):
            name = f'pet{i}'
            events += [click(f'inventory:creature-page:{i}'), pointer(344, 247), checkpoint(name)]
            expected[name] = (3, 7, slot)
        events += [dict(type='wheel', lines=-100), pointer(551, 352), checkpoint('pet-last')]
        expected['pet-last'] = (3, 7, 237)
        result, _ = self.ui(events + [dict(type='key', key='I')], 'pages')
        for name, (ctx, space, slot) in expected.items():
            ui = result['checkpoints'][name]['ui']
            hit = ui['item_hover']
            self.assertEqual((hit['context'], hit['space'], hit['slot']), (ctx, space, slot), name)
            self.assertEqual('item_info' in ui, name in ('avatar', 'jewel', 'creature'), name)
            self.assertNotIn('help', ui, name)
        self.assertNotIn('item_hover', result['ui'])
        self.assertIn('HP MAX +100', texts(result['checkpoints']['avatar']['ui']['item_info']))
        creature = texts(result['checkpoints']['creature']['ui']['item_info'])
        self.assertIn('勇猛突击', creature)
        self.assertIn('六向箭羽', creature)
        self.assertIn('MP MAX +5%', creature)

    def test_additive(self):
        """避开光标，比较空格左上象限的加法混合与格间缝隙。"""
        self.seed([]).close()
        rows = []
        for x in (361, 362):
            _, path = self.ui(OPEN + [pointer(x, 233)], f'empty{x}')
            rows.append(png(path)[2])
        for ch in range(3):
            delta = [rows[0][y][(INSET+x)*3+ch]-rows[1][y][(INSET+x)*3+ch]
                     for y in range(206, 226) for x in range(334, 354)]
            self.assertGreaterEqual(min(delta), 0)
            self.assertEqual(max(delta) > 0, ch != 0)


class ItemResources(unittest.TestCase):
    def test_packages(self):
        """用 Rust NPK 工具交叉核对 Python 生成的新包与逐项索引。"""
        root = ROOT / 'dnf-client'
        manifest = json.loads((root / 'item-info-resources.json').read_bytes())
        names = set()
        for package in manifest['packages']:
            result = subprocess.run([BINARY.with_name('npk-tool'+BINARY.suffix), 'list', root/package['output']],
                                    capture_output=True, check=True, timeout=30)
            entries = {v['path'].lower() for v in json.loads(result.stdout)}
            self.assertEqual(entries, {v['path'].lower() for v in package['entries']})
            self.assertTrue(names.isdisjoint(entries))
            names.update(entries)
        self.assertEqual(names, set(manifest['image_candidates']))
        self.assertEqual(manifest['scripts']['missing_icons'], {
            'sprite/item/stackable/cash_2.img': [10314572],
            'sprite/item/title/title.img#546': [26495],
        })
