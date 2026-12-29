"""核对原版奖励窗口关闭回调和临时频道的主线交付、续接与声音。"""
from contextlib import closing
import re
import mysql_database
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EIP
from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_pvf import Archive
import test_options as opts
from test_options import ENTER, click, point, save, tap


class NativeChain(unittest.TestCase):
    """执行原版章节索引、相邻查找、完成记录、进行中及可接受任务的查询。"""

    def test_reward_close(self):
        """第一章 103 后是阶段奖励 4301，不能跳到 104，也不能跨章或重复提示。"""
        m = OriginalGameWindows()
        reward, manager, windows = m.manager, m.manager + 0x1000, m.manager + 0x2000
        old, offer, active = manager + 0x200, manager + 0x500, manager + 0x800
        head = windows + 0x100
        available, row, buckets, done = windows + 0x400, windows + 0x500, windows + 0x600, windows + 0x700
        m.write(0x108C70C, manager)
        m.write(0x108C6F0, windows)
        m.write(0x108D694, 0)
        m.write(reward + 0xF4, old)
        m.write(old, 103)
        m.write(old + 0x84, 2)
        m.write(old + 0x1E4, -1)
        # 按原表顺序构造完整章节链表，保留同编号在不同章节出现的情况。
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        script = pvf.read('quest/epicquest.lst').decode('utf-8-sig')
        episodes = re.findall(r'\[episode\]\s+(\d+)\s+(\d+).*?\[epic_index\](.*?)\[/epic_index\]', script, re.S)
        self.assertEqual(len(episodes), 106)
        m.write(manager + 0xA8, head)
        prev, expected = head, {}
        for i, (low, high, rows) in enumerate(episodes):
            ids = list(map(int, rows.split()))
            node = windows + 0x1000 + i * 0x200
            entries = node + 0x80
            end = entries + 8 * len(ids)
            self.assertLessEqual(end, node + 0x200)
            m.write(prev, node)
            m.write(node, head, prev, (int(low) << 16) | int(high))
            m.write(node + 0x48, entries, end, end)
            for index, quest in enumerate(ids):
                m.write(entries + 8 * index, quest, 0)
                expected.setdefault(quest, ids[index + 1] if index + 1 < len(ids) else None)
            prev = node
        m.write(head + 4, prev)
        m.write(manager + 0x78, available, 1)
        m.write(available, row, row)
        m.write(row, available, available, offer)
        m.write(offer, 4301)
        m.write(offer + 0x84, 2)
        m.write(manager + 0x54, done)
        m.write(manager + 0x60, buckets)
        m.write(manager + 0x6C, 0, 1)
        m.write(buckets, done, done)
        # 隔离章节标题格式化、字符串写入和窗口显示，只记录原指令传递的参数。
        m.cpu.mem_write(0x401CD0, b'\xc3')
        m.cpu.mem_write(0xC5ABCD, b'\x31\xc0\xc3')
        m.cpu.mem_write(0x403410, b'\xc2\x08\x00')
        calls = []

        def record(cpu, address, size, argc):
            """记录详情、常驻窗、对白与章节处理的调用顺序。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            calls.append((address, tuple(m.read(sp + 4 * (i + 1)) for i in range(argc))))

        for address, count in ((0x987790, 1), (0x953440, 2), (0x951100, 3), (0x5564C0, 3)):
            m.cpu.mem_write(address, bytes((0xC2, 4 * count, 0)))
            m.cpu.hook_add(UC_HOOK_CODE, record, count, begin=address, end=address)

        def close():
            """从奖励窗口虚表取出关闭入口，确保指令已正常返回。"""
            calls.clear()
            entry = m.read(0xEB0134 + 0x14)
            self.assertEqual(entry, 0xA22320)
            m.call(entry, reward)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
            return calls

        prompt = [(0x987790, (offer,)), (0x953440, (9, 0)),
                  (0x951100, (107, offer, 1)), (0x5564C0, (offer, 1, 0))]
        self.assertEqual(close(), prompt)
        self.assertEqual([m.read(old + i) for i in range(0x1E4, 0x1F4, 4)], [1, 5, 3, 10])
        m.write(offer, 104)
        self.assertFalse(close())
        m.write(offer, 4301)
        m.write(buckets, done + 0x20)
        m.write(done + 0x20, done, done, 4301)
        self.assertFalse(close())
        m.write(buckets, done)
        m.write(active, old)
        m.write(manager + 8, active, active + 12)
        self.assertFalse(close())
        m.write(manager + 8, 0, 0)
        m.write(old + 0x1E4, -1)
        m.write(old + 0x84, 0)
        self.assertFalse(close())
        m.write(old + 0x84, 2)
        m.write(old, 4302)
        self.assertFalse(close())
        self.assertEqual(m.read(old + 0x1EC), 10)
        # 单独控制可接列表，仅验证全部章节的寻址、重复编号和章末行为。
        self.assertEqual(len(expected), 604)
        for quest, following in expected.items():
            with self.subTest(quest=quest, following=following):
                m.write(old, quest)
                m.write(old + 0x1E4, -1)
                m.write(offer, following if following is not None else 101)
                self.assertEqual(close(), prompt if following is not None else [])


class ChainSession(unittest.TestCase):
    """通过离屏事件和独立频道核对是否真的发送了接取请求。"""
    setUp, start, stop, peer, ui = opts.Options.setUp, opts.Options.start, opts.Options.stop, opts.Options.peer, opts.Options.ui

    def prepare(self, old, level):
        """在选角前准备一条可交付的第一章主线和此前的完成记录。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute("UPDATE characters SET level=?", (level,))
            db.executemany("INSERT INTO character_completed_quests SELECT character_id,? FROM characters",
                           [(i,) for i in range(101, old)])
            db.execute("INSERT INTO character_quests SELECT character_id,?,0 FROM characters", (old,))

    def active(self):
        """只读取服务器最终在途记录。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            return db.execute("SELECT quest_id FROM character_quests").fetchall()

    def test_accept_stage(self):
        """交付 103 后用回车关闭奖励，检查阶段任务的委托、选择页和确认后的命令 33。"""
        self.prepare(103, 5)
        events = ENTER + [click('hud:quest-complete'), click('game-window:active:row:103'), tap('Escape')]
        events += point(99, 362) + [click('game-window:quest-info:finish'), dict(type='wait_server'),
                                  save('reward'), tap('Enter'), save('offer'), tap('Enter'), tap('Enter'),
                                  save('prompt'), click('npc-dialog:accept'), dict(type='wait_server'), save('accepted')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertIn('quest-result:accept', cp['reward']['control_names'])
        self.assertNotIn('npc-dialog:body', cp['reward']['control_names'])
        self.assertNotIn('quest-result:accept', cp['offer']['control_names'])
        self.assertIn('先去找赛丽亚告别', cp['offer']['game_ui']['npc_dialog']['message'])
        self.assertFalse(cp['offer']['game_ui']['npc_dialog']['complete'])
        self.assertIn('game-window:quest-info:accept', cp['offer']['control_names'])
        self.assertIn('npc-dialog:decline', cp['prompt']['control_names'])
        self.assertNotIn('npc-dialog:body', cp['accepted']['control_names'])
        for stage in ('reward', 'offer', 'prompt', 'accepted'):
            tags = [c['Play']['tag'] for c in cp[stage]['audio']['commands'] if 'Play' in c]
            self.assertEqual(tags.count('QUEST_COMPLETE2'), 1, stage)
            self.assertEqual(tags.count('QUEST_ACCEPT'), int(stage == 'accepted'), stage)
        self.assertEqual(self.active(), [(4301,)])

    def test_decline(self):
        """鼠标确认奖励后直接进入 102 的委托，拒绝后仍可从详情接取且没有写入频道。"""
        self.prepare(101, 1)
        events = ENTER + [click('hud:quest-complete'), click('game-window:active:row:101'), tap('Escape'),
                          click('game-window:quest-info:finish'), dict(type='wait_server'),
                          click('quest-result:accept'), save('offer')]
        events += [tap('Enter')] * 6 + [click('npc-dialog:decline'), dict(type='wait_server'), save('declined')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertIn('你还不熟悉艾尔文防线', cp['offer']['game_ui']['npc_dialog']['message'])
        self.assertNotIn('npc-dialog:body', cp['declined']['control_names'])
        self.assertIn('game-window:quest-info:accept', cp['declined']['control_names'])
        self.assertFalse(self.active())

    def test_npc_list(self):
        """在林纳斯任务列表交付 102，仍在同一列表右侧打开 103，关闭对白不接取。"""
        from test_town_presence import enter_street
        self.prepare(102, 5)
        events = ENTER + enter_street() + point(30, 235) + [click('npc:quest'), click('quest:row:102'),
                  tap('Escape'), click('quest:finish'), dict(type='wait_server'), click('quest-result:close'),
                  save('offer'), tap('Escape'), save('detail')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertIn('npc-dialog:body', cp['offer']['control_names'])
        self.assertIn('quest:row:103', cp['detail']['control_names'])
        self.assertIn('quest:accept', cp['detail']['control_names'])
        self.assertFalse(self.active())
