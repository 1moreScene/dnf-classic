"""固定版本 NPC 标志选择、绘制参数及临时频道端到端回放。"""
from contextlib import closing
import hashlib
import json
import mysql_database
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP, UC_X86_REG_ESI
from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_npk import filename_key, read_index, parse_img
import test_options as opts
from test_options import ENTER, click, point, save, tap
from test_town_presence import enter_street
from version_manifest import load_sources


class OriginalMarks(OriginalGameWindows):
    """在私有映像执行 4A2620，替代时钟和渲染器，记录交给图像管理器的帧号。"""

    def __init__(self):
        """固定两个时钟，保留原频道过滤、分支、图层顺序和坐标计算。"""
        super().__init__()
        self.write(0x108BDD8, self.manager)
        self.write(0x1091EC0, self.manager)
        self.write(0xD015F8, self.stop + 16)
        self.write(0x10DC138, self.manager)
        self.frames, self.cycles, self.positions = [], [], []
        for addr, pop in [(0xBAC6E0, 4), (0xBB1B10, 4), (0xBCBBE0, 36), (0xBCBAF0, 12),
                          (0xBA9E40, 0), (0xBA9EB0, 0), (0xBC3B90, 0),
                          (self.stop + 16, 0), (0x4A2510, 0)]:
            self.cpu.mem_write(addr, bytes([0xC2, pop, 0]))
        self.cpu.hook_add(UC_HOOK_CODE, self.capture)

    def capture(self, cpu, address, size, data):
        """读取真实绘制调用的参数，插值函数返回值设为起点。"""
        args = cpu.reg_read(UC_X86_REG_ESP) + 4
        if address == 0xBAC6E0:
            self.frames.append(self.read(args))
        elif address == 0x4A2510:
            self.cycles.append((self.read(args), self.read(args+4), self.read(args+12)))
            cpu.reg_write(UC_X86_REG_EAX, self.read(args))
        elif address in (0xBCBBE0, 0xBCBAF0):
            self.positions.append((self.read(args), self.read(args+4)))

    def draw(self, kind, blink, channel=0):
        """用同一点和两种闪烁位执行指定类别。"""
        self.frames.clear()
        self.positions.clear()
        self.cycles.clear()
        self.write(self.manager + 0x4E8, channel)
        self.call(0x4A2620, self.manager, 160, 200, kind, blink)
        return self.frames


class NativeOverhead(unittest.TestCase):
    """从原指令及原包独立核对所有实际取帧。"""

    def test_hud_ready_and_tracking_frame(self):
        """执行 553B10 和 A214B0，独立检查零剩余量、追踪窗样式和标题热区。"""
        exe = OriginalGameWindows()
        ui, slots, title, body = [exe.manager + 0x1000 * i for i in range(4)]
        exe.cpu.mem_write(0x4A4CA0, bytes([0xC2, 4, 0]))

        def remaining(cpu, addr, size, data):
            """隔离进度存储，只替换按在途槽号读取的字段。"""
            index = exe.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
            cpu.reg_write(UC_X86_REG_EAX, values[index])

        exe.cpu.hook_add(UC_HOOK_CODE, remaining, begin=0x4A4CA0, end=0x4A4CA0)
        for values in ([], [1], [1, 0], [0, 0], [2, 3]):
            exe.write(ui+8, slots, slots+len(values)*12)
            self.assertEqual(exe.call(0x553B10, ui) & 255, int(0 in values))

        exe.write(ui, 0xEB3314)
        exe.write(ui+8, body)
        exe.write(ui+0x64, title, 0)
        exe.write(body+0xC, 51)
        exe.write(title+0xC, 52)
        exe.cpu.mem_write(body+0x11, bytes([1]))
        exe.write(title+0x14, 471, 108, 168, 26)
        exe.cpu.mem_write(0x991800, bytes([0xC3]))

        def style(cpu, addr, size, data):
            """只截取 +34 的样式号，省略底板资源加载。"""
            exe.write(ui+0x1C, exe.read(cpu.reg_read(UC_X86_REG_ESP)+4))

        exe.cpu.mem_write(0x991460, bytes([0xC2, 4, 0]))
        exe.cpu.hook_add(UC_HOOK_CODE, style, begin=0x991460, end=0x991460)
        for fn, address in [(0xBCF120, slots), (0xBCF130, slots+4)]:
            exe.cpu.mem_write(fn, bytes([0xA1]) + address.to_bytes(4, 'little') + bytes([0xC3]))
        for hover, x, y, expected in [(0, 400, 200, 6), (51, 520, 154, 0),
                                      (0, 400, 200, 6), (0, 530, 118, 0), (0, 400, 200, 6)]:
            exe.write(0x107F0A8, hover)
            exe.write(slots, x, y)
            exe.call(0xA214B0, ui)
            self.assertEqual(exe.read(ui+0x1C), expected, (hover, x, y))

    def test_visit_and_reply(self):
        """分别执行 553610 与 554E5D 的条件分支，截获 35 发送和 4A28E0 入口。"""
        exe = OriginalGameWindows()
        manager = exe.manager
        slot, quest, target, npc, vtable = [manager+i*0x1000 for i in range(1,6)]
        exe.write(manager+8, slot, slot+12)
        exe.write(slot, quest)
        exe.write(quest, 26)
        exe.write(quest+0x94, 19)
        exe.write(quest+0x12C, 4)
        exe.write(quest+0x138, target)
        exe.write(target, 34)
        sent, opened = [], []
        for addr, pop in [(0x4A4CA0,4),(0x552840,8),(0xC5BA03,0),(exe.stop+16,0),(0x4A28E0,4)]:
            exe.cpu.mem_write(addr, bytes([0xC2,pop,0]))

        def record(cpu, addr, size, data):
            """替换剩余量读取、发送、类型转换、NPC 编号查询及窗口创建边界。"""
            args = cpu.reg_read(UC_X86_REG_ESP)+4
            if addr == 0x4A4CA0:
                cpu.reg_write(UC_X86_REG_EAX, remaining)
            elif addr == 0x552840:
                sent.append((exe.read(args),exe.read(args+4)))
            elif addr == 0xC5BA03:
                cpu.reg_write(UC_X86_REG_EAX,exe.read(args))
            elif addr == exe.stop+16:
                cpu.reg_write(UC_X86_REG_EAX,selected)
            elif addr == 0x4A28E0:
                opened.append(exe.read(args))

        exe.cpu.hook_add(UC_HOOK_CODE,record)
        for remaining, clicked, count in [(1,19,0),(1,34,1),(0,34,0)]:
            sent.clear()
            self.assertEqual(exe.call(0x553610,manager,clicked)&255,0)
            self.assertEqual(sent,[(26,0)]*count)
        exe.write(0x108C6F0, manager)
        exe.write(manager+0x68, target)
        exe.write(npc,vtable)
        exe.write(vtable+0x198,exe.stop+16)
        for selected in [0,34,19]:
            exe.write(target+8,npc if selected else 0)
            exe.cpu.reg_write(UC_X86_REG_ESI,slot)
            exe.cpu.reg_write(UC_X86_REG_ESP,exe.stack)
            exe.cpu.emu_start(0x554E5D,0x554EA6,count=100)
            self.assertEqual(opened,[quest] if selected == 19 else [])

    def test_frames(self):
        """核对 13 种标记、隐藏状态、特殊频道和转职附加教学箭头。"""
        exe = OriginalMarks()
        for kind, first in enumerate([8, 6, 0, 10, 2, 12, 14, 16, 18, 26, 20, 24, 22]):
            for blink in (0, 1):
                extra = [26, 25, 24] if kind == 1 else []
                self.assertEqual(exe.draw(kind, blink), [first, first+1] + extra)
                self.assertEqual(exe.positions, [(130, 170)]*2 + [(150, 110)]*len(extra))
                self.assertEqual(exe.cycles, [(255, 0 if blink else 130, 400)]
                                 + ([(100, 255, 500)] if extra else []))
        self.assertEqual(exe.draw(13, 1), [])
        for channel in range(4, 11):
            self.assertEqual(exe.draw(0, 1, channel), [])

    def test_images(self):
        """逐个比对来源 IMG 与独立新包的正文和可用帧范围。"""
        manifest = json.loads((ROOT/'dnf-client/npc-overhead-resources.json').read_bytes())
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        for pack in manifest['packages']:
            self.assertEqual(len(pack['entries']), 1)
            entry = pack['entries'][0]
            for root, field in [(load_sources()['client'], 'source'), (ROOT/'dnf-client', 'output')]:
                path = root / pack[field]
                with path.open('rb') as handle:
                    rows = read_index(handle, path.stat().st_size, key)
                    row = next(r for r in rows if r['path'].lower() == entry['path'].lower())
                    handle.seek(row['offset'])
                    body = handle.read(row['bytes'])
                    self.assertEqual(hashlib.sha256(body).hexdigest(), entry['sha256'])
                    self.assertGreaterEqual(len(parse_img(body)['frames']), 27 if 'tutorial' in entry['path'].lower() else 28)


def marks(checkpoint, npc):
    """取离屏帧中指定 NPC 真正登记的图层、帧号与当前透明度。"""
    return {name.split(':')[-2]:(int(name.split(':')[-1]), state['alpha'])
            for name,state in zip(checkpoint['control_names'],checkpoint['ui']['states'])
            if name.startswith(f'npc-mark:{npc}:') and name.split(':')[-2] in ('light','face')}


def completion_sounds(checkpoint):
    """保留达成、交付和金币脚本声明的移动声，检查完整播放次序。"""
    return [tag for cmd in checkpoint['audio']['commands']
            if (tag := cmd.get('Play', {}).get('tag')) in ('QUEST_COMPLETE1', 'QUEST_COMPLETE2', 'IRON_TOUCH')]


class OverheadSession(unittest.TestCase):
    """正式角色流、临时频道与隔离角色库，使用原始屏幕坐标。"""
    setUp, start, stop, peer, ui = opts.Options.setUp, opts.Options.start, opts.Options.stop, opts.Options.peer, opts.Options.ui

    def test_menu_reopen(self):
        """连续两次点赛丽亚主体，再点头顶任务标志，只有前两次弹出菜单并发声。"""
        events = ENTER + point(373, 202) + [save('first'), tap('Escape')]
        events += point(373, 202) + [save('again'), tap('Escape')] + point(373, 132) + [save('offer')]
        cp = self.ui(events)[0]['checkpoints']
        for name, count in [('first', 1), ('again', 2), ('offer', 2)]:
            self.assertEqual('npc:menu' in cp[name]['control_names'], name != 'offer')
            tags = [c['Play']['tag'] for c in cp[name]['audio']['commands'] if 'Play' in c]
            self.assertEqual(tags.count('COMMAND_SHOW'), count, name)
        self.assertIn('npc-dialog:body', cp['offer']['control_names'])

    def test_visit(self):
        """从赛丽亚头顶接取 101，到林纳斯交付，关闭奖励后显示 102 且不自动接取。"""
        wait = dict(type='wait_server')
        events = ENTER + [opts.pointer(373,132),save('start'),dict(type='tick',milliseconds=400),save('blink')]
        events += point(373,132) + [save('offer'), tap('Escape'),click('game-window:quest-info:accept'),
                   wait,save('accepted'),click('game-window:quest-info:close'),click('game-window:active:close')]
        events += enter_street() + point(30,235) + [wait,tap('Enter'),save('solve'),tap('Enter'),
                   save('reward'),click('npc-dialog:finish'),wait,save('done'),
                   click('quest-result:accept'),save('next')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertEqual(marks(cp['start'],2),{'light':(0,255),'face':(1,255)})
        self.assertIn(cp['start']['ui']['cursor']['frame'],range(216,220))
        self.assertEqual(marks(cp['blink'],2),{'light':(0,0),'face':(1,0)})
        self.assertIn('npc-dialog:body',cp['offer']['control_names'])
        self.assertFalse(marks(cp['accepted'],2))
        self.assertNotIn('hud:quest-complete', cp['accepted']['control_names'])
        self.assertEqual(completion_sounds(cp['accepted']), [])
        for step in ('solve', 'reward'):
            self.assertIn('hud:quest-complete', cp[step]['control_names'])
            self.assertEqual(completion_sounds(cp[step]), ['QUEST_COMPLETE1'])
        self.assertEqual(completion_sounds(cp['done']), ['QUEST_COMPLETE1', 'QUEST_COMPLETE2', 'IRON_TOUCH'])
        self.assertNotIn('hud:quest-complete', cp['done']['control_names'])
        self.assertNotIn('npc:menu',cp['solve']['control_names'])
        self.assertIn('你就是赛丽亚的救命恩人',cp['solve']['game_ui']['npc_dialog']['message'])
        self.assertEqual(marks(cp['solve'],1)['face'][0],9)
        self.assertIn('npc-dialog:finish',cp['reward']['control_names'])
        self.assertIn('quest-result:accept',cp['done']['control_names'])
        self.assertEqual(marks(cp['done'],1)['face'][0],25)
        self.assertIn('你还不熟悉艾尔文防线', cp['next']['game_ui']['npc_dialog']['message'])
        self.assertEqual(completion_sounds(cp['next']), completion_sounds(cp['done']))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT quest_id FROM character_completed_quests').fetchall(),[(101,)])
            self.assertFalse(db.execute('SELECT * FROM character_quests').fetchall())

    def test_completed_targets(self):
        """选角顺序优先于编号。身体菜单和头顶直达都显示正确的完成对白。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db,db:
            db.executemany('INSERT INTO character_quests SELECT character_id,?,0 FROM characters',[(103,),(102,)])
        events = ENTER + enter_street() + point(30,235) + [save('menu'),click('npc:quest'),
                 click('quest:row:102'),save('clear'),tap('Escape'),tap('Escape'),tap('Escape')]
        events += point(30,141) + [save('hunt')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertTrue(any(k.endswith(':selected') for k in cp['menu']['control_names']))
        self.assertIn('quest:finish',cp['clear']['control_names'])
        self.assertIn('game-window:quest-info:finish',cp['hunt']['control_names'])
        self.assertNotEqual(cp['clear']['game_ui']['npc_dialog']['message'],cp['hunt']['game_ui']['npc_dialog']['message'])
        self.assertIn('npc-dialog:body',cp['hunt']['control_names'])

    def test_seeking(self):
        """任务 7 在进城后按材料自动报告进度，头顶打开完成窗口。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db,db:
            db.execute('UPDATE characters SET level=12')
            db.execute('INSERT INTO character_quests SELECT character_id,7,1 FROM characters')
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                       'SELECT character_id,0,105,3079,1,0 FROM characters')
        cp=self.ui(ENTER+[dict(type='wait_server'),save('ready')]+point(373,132)+[save('dialog')])[0]['checkpoints']
        self.assertEqual(marks(cp['ready'],2)['face'][0],9)
        self.assertEqual(completion_sounds(cp['ready']), ['QUEST_COMPLETE1'])
        self.assertIn('hud:quest-complete', cp['ready']['control_names'])
        self.assertIn('game-window:quest-info:finish',cp['dialog']['control_names'])
        self.assertIn('npc-dialog:body',cp['dialog']['control_names'])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT progress FROM character_quests').fetchone(),(0,))

    def test_insufficient(self):
        """收集物已不足时撤销完成标志，不能遗留可交付的零剩余量。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=12')
            db.execute('INSERT INTO character_quests SELECT character_id,7,0 FROM characters')
        ready = self.ui(ENTER + [dict(type='wait_server'), save('checked')])[0]['checkpoints']['checked']
        self.assertNotEqual(marks(ready, 2).get('face', (None,))[0], 9)
        self.assertEqual(completion_sounds(ready), [])
        self.assertNotIn('hud:quest-complete', ready['control_names'])
        self.assertIsNone(ready['game_ui']['npc_dialog'])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT progress FROM character_quests').fetchone(), (1,))

    def test_teacher(self):
        """教学 17 优先于可交付标志，确认跳过后重新显示交付标志。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=3')
            db.execute('INSERT INTO character_tutorial_modules SELECT character_id,16 FROM characters')
            db.execute('INSERT INTO character_quests SELECT character_id,101,0 FROM characters')
        events = ENTER + enter_street() + [save('before')] + point(30,235)
        events += [save('teacher'), tap('Escape'), tap('Enter'), dict(type='wait_server'), save('after')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertEqual(marks(cp['before'], 1)['face'][0], 11)
        self.assertEqual(cp['teacher']['game_ui']['npc_dialog']['tutorial'], 17)
        self.assertNotIn('COMMAND_SHOW', [c['Play']['tag'] for c in cp['teacher']['audio']['commands'] if 'Play' in c])
        self.assertIn(17, cp['after']['game_ui']['completed_modules'])
        self.assertEqual(marks(cp['after'], 1)['face'][0], 9)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT module FROM character_tutorial_modules ORDER BY module').fetchall(),
                             [(16,), (17,)])
