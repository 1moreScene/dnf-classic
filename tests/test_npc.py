"""城镇 NPC 拾取、商店及本地 EXE 报价与频道持久化的独立验证。"""
from viewport import INSET
from contextlib import closing
import mysql_database
import struct
import unittest

from reference_skill_exe import OriginalSkills
import test_equipment
from test_skill_quickslot import ENTER, pointer
import test_town_presence
from test_town_presence import enter_street


def click(x, y):
    """按真实鼠标按下及释放选择场地目标。"""
    return [pointer(x, y), dict(type='mouse', down=True), dict(type='mouse', down=False)]


def cost(machine, base, grade, current, maximum=35, rate=1.0):
    """只在隔离 x86 内存执行原 459C30，传入 EQU 读出的基价、耐久、品级和倍率。"""
    bits = struct.unpack('<I', struct.pack('<f', rate))[0]
    return machine.call(0x459c30, [base, current, maximum, grade, 0, bits])


class NativeShopRules(unittest.TestCase):
    """执行同版客户端的出售入口、数量传递和确认后的鼠标切换。"""

    def test_sell_mode(self):
        """替代发包与关闭窗口，分别核对装备、单件和多件在确认前后的模式。"""
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                                       UC_X86_REG_ECX, UC_X86_REG_EDX, UC_X86_REG_ESI, UC_X86_REG_ESP)
        m = OriginalSkills()
        manager, popup, table, number = (m.allocate(length) for length in (0x1a00, 0x100, 0x60, 0x50))
        m.write_i(popup, table)
        m.write_i(table + 0x38, m.code + 0xe00)
        m.cpu.mem_write(m.code + 0xe00, b'\xc3')
        m.write_i(popup + 0x10, manager)
        m.write_i(0x108c6f0, manager)
        m.write_i(popup + 0xd8, m.actor)
        m.cpu.mem_write(0x9aa1e0, b'\xc3')
        for start in (0x952090, 0x952175, 0x952127):
            for mode in (5, 0):
                m.call(0x94e0d0, [mode], manager)
                m.cpu.reg_write(UC_X86_REG_EBX, manager)
                m.cpu.reg_write(UC_X86_REG_ESI, m.actor)
                m.cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
                if start == 0x952127:
                    m.cpu.reg_write(UC_X86_REG_EBP, 0x200e000)
                    m.write_i(0x200e00c, 1)
                    m.cpu.emu_start(start, 0x952149, count=30)
                    # 只传递 A74BA0 写入的入口和确认标记，跳过输入框交互。
                    m.write_i(number + 0x3c, m.cpu.reg_read(UC_X86_REG_EAX))
                    m.write_i(number + 0x40, m.cpu.reg_read(UC_X86_REG_EDX))
                    m.cpu.reg_write(UC_X86_REG_ESI, number)
                    m.cpu.reg_write(UC_X86_REG_ECX, 1)
                    m.cpu.reg_write(UC_X86_REG_EDX, 0)
                    m.cpu.reg_write(UC_X86_REG_EAX, 3)
                    m.cpu.emu_start(0xa757ed, 0xa7580a, count=30)
                else:
                    m.cpu.emu_start(start, 0x952196, count=30)
                self.assertEqual(m.read_i(manager + 0x19a0), 0)
                self.assertEqual(m.cpu.mem_read(0x1160430, 1)[0], int(mode == 5))
                m.call(0x9aa380, [], popup)
                self.assertEqual(m.read_i(manager + 0x19a0), mode)


class NativeSkillRules(unittest.TestCase):
    """隔离执行原技能管理器和学习栏，输入为同版本的鬼剑士技能。"""

    def test_skill_tab_direction(self):
        """执行两侧的页签组、窗口更新和学习列表空页分支，核对联动方向。"""
        from unicorn.x86_const import UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESP
        m = OriginalSkills()
        manager = m.allocate(0x1a00)

        def window(offset):
            """按 98AE5E、98CB65 建立独立的页签组及五个子按钮。"""
            owner, group = m.allocate(0x190), m.allocate(0x78)
            m.write_i(manager + offset, owner)
            m.write_i(owner + 8, manager)
            m.write_i(owner + 0xbc, group)
            m.write_i(group + 4, 1)
            m.write_i(group + 0xc, group)
            m.cpu.mem_write(group + 0x11, b'\x01')
            nodes = [m.allocate(12) for _ in range(6)]
            m.write_i(group + 0x60, nodes[0])
            m.write_i(group + 0x64, 5)
            for i, node in enumerate(nodes):
                button = m.allocate(0xc8) if i else 0
                m.cpu.mem_write(node, struct.pack('<III', nodes[(i + 1) % 6], nodes[i - 1], button))
                if i:
                    m.write_i(owner + 0xc0 + 4 * (i - 1), button)
                    m.write_i(button + 0xc, button)
                    m.cpu.mem_write(button + 0x11, b'\x01')
            m.write_i(group + 0x70, -1)
            m.call(0xbb7cf0, [0], group)
            return owner, group

        left, buy = window(0x80)
        right, inventory = window(0x84)
        scroll, thumb, table = m.allocate(0x80), m.allocate(0x88), m.allocate(0x30)
        m.write_i(left + 0xe0, scroll)
        m.write_i(scroll, table)
        m.write_i(scroll + 0x78, thumb)
        m.write_i(table + 0x28, m.code + 0xe00)
        m.cpu.mem_write(m.code + 0xe00, bytes.fromhex('c20400'))
        # 隔离通用窗口焦点、悬停、音效与角色查询，保留两侧完整的更新入口。
        for addr in (0x98f750, 0x4498c0):
            m.cpu.mem_write(addr, b'\xc3')
        m.cpu.mem_write(0x956e30, bytes.fromhex('31c0 c3'))
        m.cpu.mem_write(0x449aa0, b'\xb8' + struct.pack('<I', m.actor) + b'\xc3')
        m.write_i(0x108bdd8, m.actor)
        m.protect(m.actor + 0x360, 0)
        m.write_i(0x108c6f0, m.allocate(0x68))
        m.write_i(m.read_i(0x108c6f0) + 0x64, m.allocate(0x98))
        for owner, offsets in [(left, (4, 0xe4, 0x178)), (right, (4, 0xd4, 0xd8, 0xdc, 0xe0, 0xe4))]:
            for offset in offsets:
                m.write_i(owner + offset, m.allocate(0x20))

        def pages():
            """读出两个 CNTabGroup 的实际选页。"""
            return m.read_i(buy + 0x70), m.read_i(inventory + 0x70)

        def select(owner, page):
            """按 BC9B52..BC9B83 提交被释放的按钮和组编号，再由原控件和窗口消费。"""
            group = m.read_i(owner + 0xbc)
            button = m.read_i(owner + 0xc0 + 4 * page)
            m.write_i(0x107f0c8, m.read_i(group + 0xc))
            for addr in (0x107f0a0, 0x107f0d4):
                m.write_i(addr, m.read_i(button + 0xc))
            for target in (buy, inventory):
                m.call(0xbb7d90, [], target)
            m.call(0x989fb0, [], left)
            m.call(0x98c370, [], right)

        def refresh_pages():
            """从 98B906 执行列表重建末尾的选页分支。"""
            m.cpu.reg_write(UC_X86_REG_EDI, left)
            m.cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
            m.cpu.emu_start(0x98b906, 0x98b961, count=2000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x98b961)

        m.write_vector(left + 0xe8 + 2 * 16, [m.skill], 4, m.write_i)
        m.write_vector(left + 0xe8 + 4 * 16, [m.allocate(0x400)], 4, m.write_i)
        m.write_i(thumb + 0x80, 3)
        select(left, 2)
        self.assertEqual(pages(), (2, 0))
        self.assertEqual(m.read_i(thumb + 0x80), 0)
        refresh_pages()
        self.assertEqual(pages(), (2, 0))
        select(right, 1)
        self.assertEqual(pages(), (1, 1))
        select(left, 3)
        self.assertEqual(pages(), (3, 1))
        select(right, 1)
        self.assertEqual(pages(), (1, 1))
        refresh_pages()
        self.assertEqual(pages(), (2, 2))

    def test_panel_to_shortcut(self):
        """执行 A45E98 的面板来源分支和原 56B080，记录两次命令并消费回包。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_ESP, UC_X86_REG_EIP
        m = OriginalSkills()
        manager, rapid, capture = m.allocate(0x80), m.allocate(0x400), m.allocate(16)
        slots = [0] * 222
        slots[90], slots[2], slots[48] = m.skill, rapid, m.allocate(0x400)
        m.write_i(manager, len(slots))
        m.write_vector(manager + 4, slots, 4, m.write_i)
        for skill, index, category in [(m.skill, 64, 2), (rapid, 72, 1)]:
            m.protect(skill + 8, index)
            m.protect(skill + 0x68, 0)
            m.protect(skill + 0x70, category)
        m.write_i(capture + 4, 64)
        m.write_i(capture + 8, 90)
        m.cpu.mem_write(0x449aa0, b'\xb8' + struct.pack('<I', manager) + b'\xc3')
        for addr, pop in [(0xb3ca20, 4), (0xb3cb00, 8), (0xb3db10, 0)]:
            m.cpu.mem_write(addr, b'\xc2' + struct.pack('<H', pop))
        m.protect(0x10873b8, 0)
        payload = []

        def record(cpu, address, size, data):
            """记录原 B3CB00 收到的实际槽号字节。"""
            arg = cpu.reg_read(UC_X86_REG_ESP) + 4
            payload.append(cpu.mem_read(m.read_i(arg), 1)[0])

        m.cpu.hook_add(UC_HOOK_CODE, record, begin=0xb3cb00, end=0xb3cb00)
        frame = 0x200f000
        m.write_i(frame - 0x10, capture)
        m.write_i(frame - 0xc, 2)
        m.cpu.reg_write(UC_X86_REG_EBP, frame)
        m.cpu.reg_write(UC_X86_REG_ESP, frame - 0x40)
        m.cpu.reg_write(UC_X86_REG_EDI, capture)
        m.cpu.emu_start(0xa45e98, 0xa45fe0, count=2000)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0xa45fe0)
        self.assertEqual(payload, [49, 2, 2, 90])
        for reply in ([2, 49], [90, 2]):
            self.assertEqual(m.call(0x56ab70, reply, manager) & 255, 1)
        self.assertEqual([m.call(0x56ab50, [i], manager) for i in (2, 49, 90)], [m.skill, rapid, 0])

        # 98C2C0 取快捷来源和窗口命中，原 94E060 依次设置学习、技能两页。
        ui, body = m.allocate(0x1a00), m.allocate(0x70)
        learn, window = m.allocate(0x100), m.allocate(0x100)
        tabs = [m.allocate(0x80), m.allocate(0x80)]
        for owner, tab, offset in zip([learn, window], tabs, [0x80, 0x84]):
            m.write_i(ui + offset, owner)
            m.write_i(owner + 0xbc, tab)
        m.write_i(window + 4, body)
        m.write_i(window + 8, ui)
        m.write_i(body + 0xc, 5)
        m.cpu.mem_write(body + 0x11, b'\x01')
        m.write_i(ui + 0x19a0, 1)
        m.write_i(ui + 0x19ac, 2)
        m.cpu.mem_write(0xbb7cf0, bytes.fromhex('8b442404 894170 c20400'))
        m.cpu.mem_write(0x989f50, b'\xc3')
        m.cpu.mem_write(0x4498c0, b'\xc3')
        for hit, shortcut, page in [(4, 1, 0), (5, 0, 0), (5, 1, 2)]:
            m.write_i(0x107f0a8, hit)
            m.write_i(ui + 0x19a4, shortcut)
            m.call(0x98c2c0, [], window)
            self.assertEqual([m.read_i(tab + 0x70) for tab in tabs], [page, page])

    def test_skill_swap(self):
        """仅核对单条命令的类型检查和指针交换，不代表面板来源的完整拖动。"""
        m = OriginalSkills()
        manager, wave = m.allocate(0x80), m.allocate(0x400)
        slots = [0] * 222
        slots[72], slots[2] = m.skill, wave
        m.write_i(manager, len(slots))
        m.write_vector(manager + 4, slots, 4, m.write_i)
        for skill, category in [(m.skill, 1), (wave, 0)]:
            m.protect(skill + 0x68, 0)
            m.protect(skill + 0x70, category)
        for addr, pop in [(0xb3ca20, 4), (0xb3cb00, 8), (0xb3db10, 0)]:
            m.cpu.mem_write(addr, b'\xc2' + struct.pack('<H', pop))
        m.protect(0x10873b8, 0)
        self.assertEqual(m.call(0x56af40, [72, 2, 1], manager) & 255, 1)
        self.assertEqual(m.call(0x56ab70, [2, 72], manager) & 255, 1)
        self.assertEqual(m.call(0x56ab50, [2], manager), m.skill)
        self.assertEqual(m.call(0x56ab50, [72], manager), wave)
        m.protect(wave + 0x68, 1)
        for pair in [(72, 2), (2, 72)]:
            self.assertEqual(m.call(0x56af40, [*pair, 1], manager) & 255, 0)

    def test_skill_prerequisite(self):
        """原 561660 比较学习等级，98A3F2 则给图标传下一等级，均不取装备加成。"""
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP
        m = OriginalSkills()
        for level in (4, 5, 6):
            self.assertEqual(m.equipped_level(level, 20, [(0, 68, 1)], index=68), (level, level + 1))
            m.write_i(0x108c6bc, m.actor)
            m.write_i(m.actor + 0x2c, m.actor)
            m.write_i(0x10dc134, m.actor)
            target = m.allocate(0x400)
            m.write_vector(target + 0x48, [68], 8, m.protect)
            m.write_vector(target + 0x58, [5], 8, m.protect)
            self.assertEqual(m.call(0x561660, [], target) & 255, int(level >= 5))
            m.cpu.reg_write(UC_X86_REG_ESI, m.skill)
            m.cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
            m.cpu.emu_start(0x98a3f2, 0x98a4b4, count=300)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x98a4b4)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), level + 1)


class NpcSession(unittest.TestCase):
    """每个用例单独建角，物品只预置于临时数据库。"""
    setUp, tearDown = test_equipment.EquipmentSession.setUp, test_equipment.EquipmentSession.tearDown
    start, stop = test_equipment.EquipmentSession.start, test_equipment.EquipmentSession.stop
    peer, seed, ui = test_equipment.EquipmentSession.peer, test_equipment.EquipmentSession.seed, test_equipment.EquipmentSession.ui

    def prepare(self, gold):
        """穿戴、快捷格和背包各放一把有不同品质种子的短剑。"""
        self.db = self.root / 'characters.json'
        peer = self.seed([(3, 9, 27000, 789, 1, b'', 0), (0, 3, 27001, 911, 10, b'', 0),
                          (0, 9, 27004, 123, 0, b'', 0)])
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE character_progress SET gold=?', (gold,))
        return peer

    def state(self):
        """读取提交结果，检查余额、种子及耐久。"""
        with closing(mysql_database.Session(self.db)) as db:
            return (db.execute('SELECT gold FROM character_progress').fetchone()[0],
                    db.execute('SELECT additional,durability FROM character_items ORDER BY space,slot').fetchall())

    def student(self,level=1):
        """从空技能栏、已给定 SP 的角色开始，排除 CHR 初始技能的影响。"""
        peer=self.prepare(10000)
        with closing(mysql_database.Session(self.db)) as db, db:
            # 这里只操作本用例的临时数据库。清掉建角时随 CHR 发放的鬼斩等技能。
            db.execute("DELETE FROM character_skill_slots")
            db.execute("DELETE FROM character_skills")
            db.execute("UPDATE characters SET level=?",(level,))
            db.execute("UPDATE character_progress SET skill_points=35,sp_awarded_level=?",(level,))
        return peer

    def test_skills(self):
        """同一技能先检查前置，再消费 SP、分配主动与被动槽，拒绝重复和跨级。"""
        p=self.student(2)
        test_town_presence.TownPresence.select(self,p,0)
        def learn(n):
            """原版单树只向频道发送一个技能字节。"""
            p.send(31,bytes([n]))
            return p.receive()
        self.assertEqual(learn(28),(1,31,bytes([0,0x12])))
        self.assertEqual(learn(5),(1,31,bytes([1,10,0,0,5,1])))
        self.assertEqual(learn(5),(1,31,bytes([0,0x12])))
        self.assertEqual(learn(28),(1,31,bytes([1,0,0,132,28,1])))
        self.assertEqual(learn(28),(1,31,bytes([0,0x12])))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT skill_points FROM character_progress").fetchone(),(0,))
            self.assertEqual(db.execute("SELECT skill_id,slot_index FROM character_skill_slots ORDER BY skill_id").fetchall(),[(5,0),(28,132)])

        p.close()
        self.stop()
        self.start()
        p=self.peer()
        p.roster()
        p.send(4,b'\x00')
        self.assertEqual(p.receive()[:2],(1,4))
        msg=p.read_player_sync()[-1][1]
        self.assertEqual(msg[:3],bytes((0,0,2)))
        self.assertEqual(set(struct.iter_unpack('<BBB',msg[3:-1])),{(0,5,1),(132,28,1)})

    def test_swordman_steal(self):
        """在临时频道检查任务门槛、技能名单、卡赞前置和实际扣点，重登核对技能栏。"""
        p = self.student(60)
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE characters SET grow_type=17")
            db.execute("UPDATE character_progress SET skill_points=200")
            db.execute("INSERT INTO character_skills SELECT character_id,25,5 FROM characters")
            db.execute("INSERT INTO character_skill_slots SELECT character_id,25,0 FROM characters")
        test_town_presence.TownPresence.select(self, p, 0)

        def learn(skill):
            """与普通导师共用 BUY_SKILL，频道自行判断资格。"""
            p.send(31, bytes([skill]))
            kind, code, body = p.receive()
            self.assertEqual((kind, code), (1, 31))
            return body

        self.assertEqual(learn(31), bytes([0, 0x15]))
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("INSERT INTO character_completed_quests SELECT character_id,355 FROM characters")
        self.assertEqual(learn(32), bytes([0, 0x15]))
        for slot, skill, sp in [(1, 31, 141), (2, 41, 82), (3, 50, 33)]:
            self.assertEqual(learn(skill), bytes([1, sp, 0, slot, skill, 1]))
        p.close()
        self.stop()
        self.start()
        p = self.peer()
        p.roster()
        p.send(4, bytes(1))
        self.assertEqual(p.receive()[:2], (1, 4))
        msg = p.read_player_sync()[-1][1]
        self.assertEqual(msg[:3], bytes([33, 0, 4]))
        self.assertEqual(set(struct.iter_unpack('<BBB', msg[3:-1])),
                         {(0, 25, 5), (1, 31, 1), (2, 41, 1), (3, 50, 1)})

    def test_panel_slot_rules(self):
        """命令 30 在技能页与技能栏之间互换，拒绝错页、被动技能进入快捷栏和公会保留槽。"""
        peer = self.student(2)
        test_town_presence.TownPresence.select(self, peer, 0)
        for skill in (5, 28):
            peer.send(31, bytes([skill]))
            self.assertEqual(peer.receive()[2][0], 1)
        for source, target, ok in [(0, 6, False), (0, 204, False), (132, 1, False),
                                   (0, 132, False), (0, 133, True), (133, 216, True)]:
            peer.send(30, bytes([source, target]))
            reply = bytes([1, target, source]) if ok else bytes([0, 0x15])
            self.assertEqual(peer.receive(), (1, 30, reply))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT skill_id,slot_index FROM character_skill_slots ORDER BY skill_id").fetchall(),[(5,216),(28,132)])

    def test_swordman_level_five(self):
        """剑魂和通用鬼剑士技能的五级前置，按学习顺序逐项通过实际频道补齐。"""
        peer = self.student(60)
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE characters SET grow_type=17")
            db.execute("UPDATE character_progress SET skill_points=2000")
            for skill, level in [(1, 4), (8, 4), (17, 1), (38, 4), (46, 4),
                                 (58, 4), (67, 1), (68, 4), (9, 4), (72, 4)]:
                db.execute("INSERT INTO character_skills SELECT character_id,?,? FROM characters", (skill, level))
        test_town_presence.TownPresence.select(self, peer, 0)

        def learn(skill):
            """读取单树 BUY_SKILL 的完成结果。"""
            peer.send(31, bytes([skill]))
            kind, code, reply = peer.receive()
            self.assertEqual((kind, code), (1, 31))
            return reply

        for skill in (3, 9, 26, 59, 68, 69, 72, 73, 86):
            self.assertEqual(learn(skill), bytes([0, 0x12]), skill)
        for skill in (1, 8, 38, 46, 58, 68, 9, 72):
            # 幻影剑舞需要破极兵刃和拔刀斩同时达到五级。
            if skill == 9:
                self.assertEqual(learn(73), bytes([0, 0x12]))
            reply = learn(skill)
            self.assertEqual((reply[0], reply[-2:]), (1, bytes([skill, 5])), skill)
        for skill in (3, 26, 59, 69, 73, 86):
            reply = learn(skill)
            self.assertEqual((reply[0], reply[-2:]), (1, bytes([skill, 1])), skill)
        peer.close()

    def test_swordman_skill_drop_and_prerequisite(self):
        """在 G.S.D 窗口核对破军的学习预览、五级前置及猛龙与异页快捷技能的换位。"""
        from test_skill_quickslot import bar, drag
        self.student(60).close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE characters SET grow_type=17")
            db.execute("UPDATE character_progress SET skill_points=1200")
            db.execute("INSERT INTO dungeon_permissions SELECT character_id,2,1 FROM characters")
            db.execute("INSERT INTO character_area SELECT character_id,2,2,846,271,5 FROM characters")
            for module in (45, 46):
                db.execute("INSERT INTO character_tutorial_modules SELECT character_id,? FROM characters", (module,))
            for slot, skill, level in [(72, 72, 5), (2, 20, 2), (218, 73, 1),
                                       (3, 68, 4), (4, 46, 5), (1, 8, 5)]:
                db.execute("INSERT INTO character_skills SELECT character_id,?,? FROM characters", (skill, level))
                db.execute("INSERT INTO character_skill_slots SELECT character_id,?,? FROM characters", (skill, slot))

        def buy(skill):
            """由学习栏和确认窗各点一次，等待频道回包。"""
            return [dict(type='click', control=f'learn:skill:{skill}'),
                    dict(type='click', control='learn:accept'), dict(type='wait_server')]

        walk = test_town_presence.walk
        events = ENTER + enter_street() + walk('Down', 550) + walk('Right', 2700)
        events += [dict(type='tick', milliseconds=300)] + click(440, 286)
        events += [dict(type='click', control=k) for k in ('npc:learn', 'skills:page:1')]
        events += [pointer(190, 272), dict(type='wheel', lines=-100), dict(type='wheel', lines=1),
                   pointer(145, 165), dict(type='checkpoint', name='before')]
        events += buy(68) + [pointer(145, 165), dict(type='checkpoint', name='after')]
        events += buy(69) + [dict(type='checkpoint', name='cancel-skill')]
        events += drag((370, 258), (450, 451), [dict(type='tick', milliseconds=80)])
        events += [dict(type='checkpoint', name='lower')]
        events += [dict(type='click', control='skills:page:0')]
        events += drag((370, 135), (450, 418)) + [dict(type='checkpoint', name='upper')]
        states = self.ui(events, 'swordman-skill')[0]['checkpoints']
        for name, level in [('before', 4), ('after', 5)]:
            state = states[name]
            preview = state['ui']['skill_info']
            self.assertEqual((preview['skill'], preview['learned_level'], preview['level']), (68, level, level + 1))
            self.assertEqual(state['game_ui']['hud']['skill_slots'][3]['icon']['level'], level)
            self.assertEqual('learn:skill:69:prerequisite' in state['control_names'], level < 5)
        learned = states['cancel-skill']['game_ui']['data']['skill_info']
        self.assertEqual(learned['sp'], 1115)
        self.assertIn([3, 68, 5], learned['skills'])
        self.assertIn([48, 69, 1], learned['skills'])
        for name, lower, upper, vacated, returned in [
                ('lower', 72, 73, 24, [6, 20, 2]), ('upper', 72, 20, 0, [49, 73, 1])]:
            state = states[name]
            self.assertEqual((bar(state)[2], bar(state)[218]), (lower, upper))
            self.assertIsNone(state['game_ui']['skill_inventory'][vacated]['icon'])
            self.assertIn(returned, state['game_ui']['data']['skill_info']['skills'])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT level FROM character_skills WHERE skill_id=68").fetchone(), (5,))
            self.assertEqual(db.execute("SELECT skill_id,slot_index FROM character_skill_slots "
                                        "WHERE skill_id IN (20,72,73) ORDER BY skill_id").fetchall(),
                             [(20, 218), (72, 2), (73, 49)])

    def test_cross_slash_and_rapid_move(self):
        """十字斩替换 D 上的猛龙，猛龙回剑术首个空位，再从上排拖进异页。"""
        from test_skill_quickslot import bar, drag
        self.student(60).close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE characters SET grow_type=17")
            for slot, skill in [(90, 64), (2, 72), (48, 68)]:
                db.execute("INSERT INTO character_skills SELECT character_id,?,1 FROM characters", (skill,))
                db.execute("INSERT INTO character_skill_slots SELECT character_id,?,? FROM characters", (skill, slot))

        def snap(name):
            """保留松键前的页签和实际技能图标。"""
            return dict(type='checkpoint', name=name)

        blood = dict(type='click', control='skills:page:2')
        events = ENTER + enter_street() + [dict(type='key', key='K'), blood]
        events += drag((370, 135), (450, 451)) + [snap('blood')]
        events += [dict(type='click', control='skills:page:1'), snap('sword')]
        events += drag((403, 135), (450, 418)) + [blood, snap('upper')]
        events += drag((450, 418), (436, 165), [snap('picked'), pointer(436, 165), snap('hover')])
        events += [snap('placed')]
        events += drag((450, 451), (370, 135), [pointer(370, 135), snap('back')]) + [snap('done')]
        events += [dict(type='click', control='skills:page:1')]
        events += drag((370, 135), (450, 451)) + drag((436, 165), (450, 451)) + [snap('same')]
        events += [blood] + drag((450, 451), (352, 305)) + [snap('blank')]
        states = self.ui(events, 'cross-slash')[0]['checkpoints']

        def panel(name):
            """取检查点当前页实际绘制的槽位。"""
            return states[name]['game_ui']['skill_inventory']

        self.assertEqual(bar(states['blood']), {2: 64})
        self.assertIsNone(panel('blood')[0]['icon'])
        self.assertEqual([s['icon']['id'] for s in panel('sword')[:2]], [68, 72])
        self.assertEqual(bar(states['upper']), {2: 64, 218: 72})
        self.assertEqual(panel('picked')[0]['slot'], 90)
        self.assertEqual(panel('hover')[0]['slot'], 48)
        self.assertEqual(bar(states['hover'])[218], 72)
        self.assertEqual(panel('placed')[8]['icon']['id'], 72)
        self.assertEqual(panel('back')[0]['slot'], 90)
        self.assertEqual(panel('done')[0]['icon']['id'], 64)
        self.assertEqual(bar(states['done']), {})
        self.assertEqual(bar(states['same']), {2: 72})
        self.assertEqual(panel('same')[8]['icon']['id'], 68)
        self.assertIsNone(panel('same')[0]['icon'])
        self.assertEqual(panel('blank')[0]['icon']['id'], 72)
        self.assertEqual(bar(states['blank']), {})
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT skill_id,slot_index FROM character_skill_slots "
                                        "ORDER BY skill_id").fetchall(), [(64, 90), (68, 56), (72, 48)])

    def test_repair_misplaced_skill(self):
        """旧版 D 已换成十字斩，选角时给血气页的猛龙找剑术空位，保留其他位置。"""
        peer = self.student(60)
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE characters SET grow_type=17")
            for slot, skill in [(2, 64), (90, 72), (48, 68), (60, 9)]:
                db.execute("INSERT INTO character_skills SELECT character_id,?,1 FROM characters", (skill,))
                db.execute("INSERT INTO character_skill_slots SELECT character_id,?,? FROM characters", (skill, slot))
        test_town_presence.TownPresence.select(self, peer, 0)
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT skill_id,slot_index FROM character_skill_slots "
                                        "ORDER BY skill_id").fetchall(), [(9, 60), (64, 2), (68, 48), (72, 49)])
        for source, target, reply in [(49, 2, [0, 0x15]), (49, 218, [1, 218, 49])]:
            peer.send(30, bytes([source, target]))
            self.assertEqual(peer.receive(), (1, 30, bytes(reply)))

    def test_learning_buttons(self):
        """底部学习切换光标，关闭只收回左窗，Esc 则一次关闭两个常驻窗。"""
        self.student().close()
        def snap(name):
            """记录指针和窗口状态。"""
            return [dict(type='checkpoint', name=name)]
        open_shop = click(30, 235) + [dict(type='click', control='npc:learn')]
        events = ENTER + enter_street() + open_shop + snap('both')
        events += click(160, 380) + snap('on') + click(160, 380) + snap('off')
        events += click(160, 380) + test_equipment.right_click(160, 175) + snap('cancel-mode')
        events += click(220, 380) + snap('right')
        esc = dict(type='key', key='Escape')
        events += open_shop + click(160, 380) + [esc] + snap('closed')
        events += open_shop + [dict(type='click', control='learn:page:3')] + click(160, 380)
        events += [dict(type='click', control='learn:skill:5')] + snap('confirm')
        events += click(30, 235) + snap('blocked')
        events += [dict(type='click', control='learn:cancel')] + snap('cancel')
        events += [dict(type='click', control='learn:skill:5'), esc] + snap('cancel_all')
        events += open_shop + click(30, 235) + [dict(type='click', control='npc:shop')] + snap('smith')
        states = self.ui(events, 'learning-buttons')[0]['checkpoints']
        self.assertIn('learn:mode', states['both']['control_names'])
        self.assertIn('learn:exit', states['both']['control_names'])
        self.assertIn(states['on']['ui']['cursor']['frame'], range(64, 68))
        self.assertNotIn(states['off']['ui']['cursor']['frame'], range(64, 68))
        self.assertEqual(states['cancel-mode']['ui']['cursor']['frame'], 62)
        self.assertIn('learn:mode', states['cancel-mode']['control_names'])
        self.assertNotIn('learn:accept', states['cancel-mode']['control_names'])
        self.assertNotIn('learn:mode', states['right']['control_names'])
        self.assertIn('skills:page:4', states['right']['control_names'])
        self.assertNotIn('learn:mode', states['closed']['control_names'])
        self.assertNotIn('skills:page:4', states['closed']['control_names'])
        self.assertNotIn(states['closed']['ui']['cursor']['frame'], range(64, 68))
        self.assertFalse(states['closed']['game_ui']['options']['menu'])
        self.assertIn('learn:accept', states['confirm']['control_names'])
        self.assertIn('learn:accept', states['blocked']['control_names'])
        self.assertNotIn('npc:menu', states['blocked']['control_names'])
        self.assertIn('shop:buy', states['smith']['control_names'])
        self.assertNotIn('learn:mode', states['smith']['control_names'])
        self.assertNotIn(states['confirm']['ui']['cursor']['frame'], range(64, 68))
        self.assertNotIn(states['cancel']['ui']['cursor']['frame'], range(64, 68))
        self.assertIn('learn:mode', states['cancel']['control_names'])
        self.assertFalse({'learn:mode', 'learn:accept', 'skills:page:4'} &
                         set(states['cancel_all']['control_names']))
        self.assertEqual(states['cancel_all']['game_ui']['data']['skill_info']['sp'], 35)
        self.assertIsNone(states['cancel_all']['game_ui']['npc_dialog'])

    def test_skill_tab_direction(self):
        """在林纳斯处核对单向切页、重复点击右页和学满地裂·波动剑后的自动选页。"""
        self.student(60).close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("INSERT INTO character_skills SELECT character_id,20,19 FROM characters")
            db.execute("INSERT INTO character_skill_slots SELECT character_id,20,6 FROM characters")
            for module in (45, 46):
                db.execute("INSERT INTO character_tutorial_modules SELECT character_id,? FROM characters", (module,))

        def select(control, label):
            """通过窗口控件点击并保存两边实际生成的技能格。"""
            return [dict(type='click', control=control), dict(type='checkpoint', name=label)]

        events = ENTER + enter_street() + click(30, 235) + [dict(type='click', control='npc:learn')]
        events += select('skills:page:3', 'ghost')
        events += select('learn:page:2', 'empty')
        events += select('skills:page:3', 'repeat')
        events += select('learn:page:0', 'wave')
        events += [dict(type='click', control='learn:skill:20'), dict(type='click', control='learn:accept'),
                   dict(type='wait_server'), dict(type='checkpoint', name='max')]
        events += select('skills:page:0', 'empty-right')
        states = self.ui(events, 'skill-tabs')[0]['checkpoints']
        for label, skills, first_slot in [('ghost', [5, 28, 25], 132), ('empty', [], 132),
                                          ('repeat', [5, 28, 25], 132), ('wave', [20], 132),
                                          ('max', [1, 8, 11, 16, 46], 48), ('empty-right', [], 6)]:
            with self.subTest(label=label):
                state = states[label]
                self.assertEqual([name for name in state['control_names']
                                  if name.startswith('learn:skill:') and name.count(':') == 2],
                                 [f'learn:skill:{skill}' for skill in skills])
                self.assertEqual(state['game_ui']['skill_inventory'][0]['slot'], first_slot)
        self.assertIn([6, 20, 20], states['max']['game_ui']['data']['skill_info']['skills'])

    def test_skill_inventory(self):
        """学习鬼斩后打开技能窗口，在两个真实窗口共存时换页和拖动，核对回包与落库。"""
        from test_skill_quickslot import drag, bar
        import shutil
        from test_pvf import ROOT
        self.student().close()
        events = ENTER + enter_street() + click(30,235)
        events += [dict(type='click',control=k) for k in ('npc:learn','learn:page:3','learn:skill:5','learn:accept')]
        toggle = [dict(type='key', key='K')]
        esc = dict(type='key', key='Escape')
        events += [dict(type='wait_server'), dict(type='tick', milliseconds=2700),
                   dict(type='checkpoint', name='guide')]
        events += click(510, 180) + [dict(type='checkpoint', name='skip')]
        events += click(345, 265) + [dict(type='checkpoint', name='resume'), esc,
                                    dict(type='checkpoint', name='again')]
        events += click(288, 265) + [dict(type='checkpoint', name='next'), esc,
                                     dict(type='key', key='Enter'), dict(type='checkpoint', name='done')]
        events += [dict(type='click',control='skills:page:4'),dict(type='checkpoint', name='common'),
                   dict(type='click',control='skills:page:3')]
        events += drag((390,453),(365,135)) + [dict(type='checkpoint',name='moved')]
        events += toggle + [dict(type='checkpoint',name='closed')] + toggle
        result, output = self.ui(events,'skill-inventory')
        folder = ROOT/'artifacts'/'quest-testing'
        folder.mkdir(parents=True,exist_ok=True)
        shutil.copyfile(output,folder/'skill-inventory.png')
        states = result['checkpoints']
        guide = states['guide']['game_ui']['npc_dialog']
        self.assertEqual((guide['tutorial'], guide['title']), (45, '技能的使用'))
        self.assertIn('快捷栏', guide['message'])
        self.assertIn('tutorial:downarrow', states['guide']['control_names'])
        for name in ('skip', 'again'):
            self.assertIn('tutorial:accept', states[name]['control_names'])
            self.assertIn('tutorial:cancel', states[name]['control_names'])
            self.assertIn('npc-dialog:skip', states[name]['control_names'])
        self.assertEqual(states['resume']['game_ui']['npc_dialog'], guide)
        self.assertNotIn('tutorial:accept', states['resume']['control_names'])
        self.assertNotIn(45, states['resume']['game_ui']['completed_modules'])
        self.assertEqual(states['next']['game_ui']['npc_dialog']['tutorial'], 46)
        self.assertNotIn('tutorial:downarrow', states['next']['control_names'])
        self.assertIsNone(states['done']['game_ui']['npc_dialog'])
        self.assertIn(45, states['done']['game_ui']['completed_modules'])
        self.assertIn(46, states['done']['game_ui']['completed_modules'])
        self.assertNotIn('tutorial:downarrow', states['done']['control_names'])
        self.assertEqual([s['slot'] for s in states['common']['game_ui']['skill_inventory']],list(range(174,216)))
        self.assertIn('learn:skill:169', states['common']['control_names'])
        self.assertNotIn('learn:skill:5', states['common']['control_names'])
        self.assertIn('learn:skill:5', states['moved']['control_names'])
        self.assertNotIn(0,bar(states['moved']))
        self.assertEqual(states['moved']['game_ui']['skill_inventory'][0]['icon']['id'],5)
        self.assertFalse(states['closed']['game_ui']['skill_inventory'])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT module FROM character_tutorial_modules ORDER BY module').fetchall(), [(45,), (46,)])
            self.assertEqual(db.execute('SELECT skill_id,slot_index FROM character_skill_slots').fetchall(),[(5,132)])

    def test_tutorial_flag(self):
        """153 号命令按角色幂等，拒绝越界编号和无效标志，跳过没有额外应答。"""
        peer = self.student()
        peer.create('另一角色')
        test_town_presence.TownPresence.select(self, peer, 0)
        for module, reward in [(45, 2), (301, 0), (66, 1), (45, 0), (45, 1)]:
            peer.send(153, struct.pack('<IB', module, reward))
        self.assertEqual(peer.receive(), (1, 153, bytes([1, 0])))
        peer.close()
        self.stop()
        self.start()
        for slot, modules in [(0, [30, 45]), (1, [30])]:
            peer = self.peer()
            peer.roster()
            peer.send(4, bytes([slot]))
            kind, opcode, selection = peer.receive()
            self.assertEqual((kind, opcode), (1, 4))
            self.assertTrue(selection.endswith(bytes([len(modules), *modules, 0, 0, 0, 0])))
            peer.read_player_sync()
            peer.close()
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT module FROM character_tutorial_modules').fetchall(), [(45,)])

    def test_skill_tutorial_relogin(self):
        """正常读完两段后重启频道，再学另一技能不重复显示，跳过和读完共用同一条记录。"""
        self.student(2).close()
        def buy(skill):
            """从城镇经 NPC 正常购买。"""
            return ENTER + enter_street() + click(30,235) + [
                dict(type='click', control=k)
                for k in ('npc:learn','learn:page:3',f'learn:skill:{skill}','learn:accept')
            ] + [dict(type='wait_server')]
        page = [dict(type='tick', milliseconds=5000), dict(type='key', key='Enter')]
        events = buy(5) + page + [dict(type='checkpoint', name='second')] + page
        events += [dict(type='checkpoint', name='next')] + page
        events += [dict(type='key', key='Escape'), dict(type='checkpoint', name='closed')]
        states = self.ui(events, 'learning-read')[0]['checkpoints']
        self.assertIn('字母', states['second']['game_ui']['npc_dialog']['message'])
        self.assertIn('tutorial:downarrow', states['second']['control_names'])
        self.assertEqual(states['next']['game_ui']['npc_dialog']['title'], '查看技能')
        self.assertNotIn('tutorial:downarrow', states['next']['control_names'])
        self.assertIsNone(states['closed']['game_ui']['npc_dialog'])
        self.assertNotIn('skills:page:4', states['closed']['control_names'])
        self.stop()
        self.start()
        result = self.ui(buy(28), 'learning-repeat')[0]
        self.assertIn(45, result['game_ui']['completed_modules'])
        self.assertIn(46, result['game_ui']['completed_modules'])
        self.assertIsNone(result['game_ui']['npc_dialog'])
        self.assertEqual(result['game_ui']['data']['skill_info']['sp'], 0)

    def test_skill_contract(self):
        """K 窗口打开商城后仅定位契约，退出时保留原页签且不创建订单。"""
        self.student().close()
        events=ENTER+enter_street()+[dict(type='key',key='K'),dict(type='click',control='skills:page:4'),
            pointer(424,354),dict(type='checkpoint',name='reset'),
            pointer(504,354),dict(type='checkpoint',name='confirm'),
            dict(type='click',control='skills:contract'),dict(type='checkpoint',name='shop'),
            dict(type='click',control='cash:exit'),dict(type='checkpoint',name='back')]
        checkpoints=self.ui(events,'skill-contract')[0]['checkpoints']
        for button in ('reset', 'confirm'):
            self.assertIn('skills:' + button, checkpoints[button]['control_names'])
            self.assertIn('遗忘之契约', checkpoints[button]['ui']['help']['text'])
        self.assertIn('cash:slots',checkpoints['shop']['control_names'])
        self.assertNotIn('skills:contract',checkpoints['shop']['control_names'])
        self.assertIn('skills:contract',checkpoints['back']['control_names'])
        self.assertEqual([s['slot'] for s in checkpoints['back']['game_ui']['skill_inventory']],list(range(174,216)))

    def test_learning_colors(self):
        """等级不足覆盖图标和名称；仅 SP 不足时，受身蹲伏仍用彩色图标和白字。"""
        from test_ui_runtime import png
        self.student(2).close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE character_progress SET skill_points=0')
        events = ENTER + click(373, 202) + [
            dict(type='click', control='npc:learn'), dict(type='checkpoint', name='open'),
            pointer(190, 272), dict(type='wheel', lines=-100),
            dict(type='click', control='skills:page:4'), pointer(320, 250),
        ]
        result, path = self.ui(events, 'learning-colors')
        # 开窗时自动切到通用页，再点右侧同页须保留左侧滚动到底部的技能。
        self.assertEqual(result['checkpoints']['open']['game_ui']['skill_inventory'][0]['slot'], 174)
        pixels = png(path)[2]

        def colors(x, y, width, height):
            """按实际 RGB 像素读取，避免跨相邻像素误认颜色。"""
            return {line[i:i+3] for line in pixels[y:y+height]
                    for i in range(3*(INSET+x), 3*(INSET+x+width), 3)}

        red, digits = bytes.fromhex('ff3232'), bytes.fromhex('ff3131')
        self.assertIn('learn:skill:186:mask', result['control_names'])
        self.assertIn('learn:skill:178:mask', result['control_names'])
        self.assertNotIn('learn:skill:183', result['control_names'])
        self.assertIn(red, colors(117, 158, 100, 14))
        self.assertIn(digits, colors(138, 175, 14, 10))
        self.assertIn(digits, colors(192, 175, 14, 10))
        self.assertNotIn('learn:skill:190:mask', result['control_names'])
        self.assertIn(bytes.fromhex('ffffff'), colors(117, 330, 100, 14))
        self.assertNotIn(red, colors(117, 330, 100, 14))
        self.assertIn(digits, colors(138, 347, 14, 10))

    def test_common_skill_mouse(self):
        """右侧技能栏持有焦点时，跨帧点击赛丽亚教授的受身蹲伏，核对确认、扣点和落库。"""
        from test_ui_runtime import png
        peer = self.peer()
        peer.roster()
        peer.create('通用技能')
        test_town_presence.TownPresence.select(self, peer, 0)
        peer.close()
        path = self.root / 'characters.json'
        with closing(mysql_database.Session(path)) as db, db:
            db.execute('UPDATE characters SET level=2')
            db.execute('UPDATE character_progress SET skill_points=30,sp_awarded_level=2')

        events = ENTER + click(373, 202) + [
            dict(type='click', control='npc:learn'), dict(type='click', control='skills:page:4'),
            pointer(190, 272), dict(type='wheel', lines=-100), pointer(198, 340),
            dict(type='checkpoint', name='hover'),
            # 按下和释放之间重建场景，避免同一帧内完成的 click 掩盖焦点丢失。
            dict(type='mouse', down=True), dict(type='tick', milliseconds=80),
            dict(type='mouse', down=False), dict(type='checkpoint', name='confirm'),
        ]
        still = self.root / 'before-hover.png'
        events += click(198, 340) + [dict(type='wait_server'), dict(type='tick', milliseconds=2600),
            pointer(320, 250), dict(type='checkpoint', name='first', screenshot=str(still))]
        events += click(364, 245)
        result, output = self.ui(events, 'common-skill')
        hover = result['checkpoints']['hover']
        confirm = result['checkpoints']['confirm']
        first = result['checkpoints']['first']
        self.assertNotIn('learn:skill:183', hover['control_names'])
        self.assertNotIn('learn:skill:190', first['control_names'])
        self.assertEqual([s for s in first['control_names'] if s.startswith('learn:skill:') and s.count(':') == 2],
                         [f'learn:skill:{v}' for v in (180, 186, 178, 188, 189)])
        self.assertEqual(first['game_ui']['npc_dialog']['tutorial'], 45)
        self.assertIn('tutorial:skill-bar', first['control_names'])
        self.assertNotIn('tutorial:accept', first['control_names'])
        self.assertEqual(result['game_ui']['npc_dialog'], first['game_ui']['npc_dialog'])
        # 只看光标左侧的蓝色边缘，避免将鼠标自身当成技能格的悬停光。
        before, after = png(still)[2], png(output)[2]
        self.assertGreater(sum(after[y][(INSET+359)*3+2] - before[y][(INSET+359)*3+2] for y in range(246,272)), 0)
        self.assertEqual(hover['ui']['skill_info']['skill'], 190)
        self.assertIn('learn:accept', confirm['control_names'])
        self.assertEqual(confirm['game_ui']['data']['skill_info']['sp'], 30)
        self.assertNotIn('learn:accept', result['control_names'])
        learned = result['game_ui']['data']['skill_info']
        self.assertEqual(learned['sp'], 20)
        self.assertIn([3, 190, 1], learned['skills'])
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute('SELECT skill_points FROM character_progress').fetchone(), (20,))
            self.assertEqual(db.execute('SELECT level FROM character_skills WHERE skill_id=190').fetchone(), (1,))

    def test_teacher_info_keys(self):
        """林纳斯学习窗打开时，K 窗、两排快捷键和学习预览共用详情与类别键。"""
        from test_skill_info import checkpoint, press, texts
        from test_skill_quickslot import drag, key
        self.student().close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("INSERT INTO character_skills SELECT character_id,46,1 FROM characters")
            db.execute("INSERT INTO character_skill_slots SELECT character_id,46,48 FROM characters")
        events = ENTER + enter_street() + click(30, 235)
        events += [dict(type='click', control=name) for name in ('npc:learn', 'skills:page:1', 'learn:page:3')]
        for label, point, target in [('panel', (370, 135), (390, 451)),
                                     ('lower', (390, 451), (390, 415)),
                                     ('upper', (390, 415), None),
                                     ('teacher', (137, 162), None)]:
            events += [pointer(*point), checkpoint(label), key('F6', True), key('F6', True),
                       checkpoint(label + '-detail'), key('F6', False)]
            events += press('F7') + [checkpoint(label + '-mode')]
            if label != 'teacher':
                events += press('F6') + press('F7') * 3
            if target:
                events += drag(point, target)
        events += [dict(type='click', control='learn:skill:5'), pointer(390, 415)]
        events += press('F6') + press('F7') + [checkpoint('confirm')]
        events += [dict(type='click', control='learn:cancel'), pointer(137, 162), checkpoint('cancel')]
        states = self.ui(events, 'teacher-info')[0]['checkpoints']
        for label in ('panel', 'lower', 'upper', 'teacher'):
            with self.subTest(source=label):
                brief, detail, mode = [states[label + suffix]['ui']['skill_info']
                                       for suffix in ('', '-detail', '-mode')]
                self.assertEqual(brief['skill'], 5 if label == 'teacher' else 46)
                self.assertFalse(brief['detailed'])
                self.assertTrue(detail['detailed'])
                self.assertNotEqual(texts(brief), texts(detail))
                self.assertEqual((detail['mode'], mode['mode']), (3, 4))
                self.assertIn('决斗场', texts(mode)[0])
        self.assertIsNone(states['confirm']['ui'].get('skill_info'))
        self.assertEqual(states['cancel']['ui']['skill_info'], states['teacher-mode']['ui']['skill_info'])
        self.assertEqual(states['cancel']['game_ui']['data']['skill_info']['skills'], [[216, 46, 1]])

    def test_teacher(self):
        """点击林纳斯学习技能，取消后再学习，核对角色 SP 和槽位。"""
        self.student().close()
        def press(k):
            """通过真实控件发送一次按下和释放。"""
            return [dict(type='click',control=k)]
        events=ENTER+enter_street()+click(30,235)+press('npc:learn')+[dict(type='checkpoint',name='first')]+press('learn:page:3')
        events+=[pointer(137,162),dict(type='checkpoint',name='offers')]+press('learn:skill:5')+press('learn:cancel')+press('learn:skill:5')
        events+=press('learn:accept')+[dict(type='wait_server'),dict(type='checkpoint',name='learned')]
        checkpoints=self.ui(events,'learner')[0]['checkpoints']
        self.assertNotIn('learn:skill:5',checkpoints['first']['control_names'])
        self.assertIn('skills:contract',checkpoints['first']['control_names'])
        self.assertIn('learn:skill:28:prerequisite',checkpoints['offers']['control_names'])
        tip = checkpoints['offers']['ui']['skill_info']
        self.assertEqual((tip['skill'],tip['learned_level'],tip['level']),(5,0,1))
        result=checkpoints['learned']
        self.assertIn('learn:skill:5',result['control_names'])
        self.assertNotIn('learn:accept',result['control_names'])
        self.assertIn('learn:skill:5:sp',result['control_names'])
        self.assertNotIn('learn:skill:5:prerequisite',result['control_names'])
        self.assertNotIn('learn:skill:28:prerequisite',result['control_names'])
        self.assertIn('learn:skill:28:need',result['control_names'])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT skill_points FROM character_progress").fetchone(),(10,))
            self.assertEqual(db.execute("SELECT skill_id,slot_index FROM character_skill_slots").fetchall(),[(5,0)])

    def ship(self,unlocked):
        """把临时角色的登录城镇设置为根特，任务状态由选角响应同步。"""
        p=self.prepare(10000)
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute("INSERT INTO character_area SELECT character_id,6,4,474,234,5 FROM characters")
            if unlocked:
                db.execute("INSERT INTO character_completed_quests SELECT character_id,4414 FROM characters")
        return p

    def test_travel(self):
        """核对任务完成位、出发地图、双向目的地，以及错误坐标的拒绝响应。"""
        from test_town_presence import position,users
        peer=self.ship(True)
        peer.send(4,b'\x00')
        kind,op,body=peer.receive()
        self.assertEqual((kind,op,body[0]),(1,4,1))
        actor=struct.unpack_from('<H',body,9)[0]
        start=18+5*body[17]+4+60
        self.assertEqual(body[start:start+70],struct.pack('<BBI',1,6,64)+bytes(61)+bytes([1,0,0]))
        self.assertEqual(body[start+70],6)
        peer.read_player_sync()
        peer.send(37,position(474,234,speed=0))
        for opcode in (3,12,23,24):
            self.assertEqual(peer.receive()[:2],(0,opcode))

        def travel(town,area,x,y,ok=True):
            """用原命令 38 和两条通知校验同一组坐标。"""
            data=struct.pack('<BBHHB',town,area,x,y,5)
            peer.send(38,data)
            self.assertEqual(peer.receive(),(1,38,bytes([0,int(not ok)])))
            if ok:
                row=struct.pack('<H',actor)+data+bytes([3])
                self.assertEqual(peer.receive(),(0,23,row))
                self.assertEqual(peer.receive(),(0,24,users(row)))
        travel(3,6,272,272,False)
        peer.send(37,position(474,325))
        travel(6,1,1172,159)
        peer.send(37,position(830,345))
        travel(6,0,886,149)
        travel(3,6,273,272,False)
        travel(3,6,272,272)
        travel(6,0,390,270)

    def board(self,unlocked):
        """在根特工坊和市场按实际通路行走，点开马琳·基希卡的区域移动。"""
        from test_town_presence import walk
        self.ship(unlocked).close()
        return (ENTER+enter_street()+walk('Down',550)+walk('Left',1530)+walk('Down',690)
                +walk('Down',640)+walk('Left',2220)+click(265,205)+[dict(type='click',control='npc:travel')])

    def test_travel_locked(self):
        """任务未完成时只能看到原提示。"""
        result=self.ui(self.board(False),'locked')[0]
        self.assertIn('终于开启的天界之门',result['flow']['modal']['message'])
        self.assertNotIn('travel:accept',result['control_names'])
        self.assertEqual(result['town']['entry']['town'],6)

    def test_travel_ui(self):
        """取消后重选，往返根特市场与西海岸，核对实际入场位置。"""
        events=self.board(True)+[dict(type='click',control='travel:cancel'),dict(type='checkpoint',name='cancel')]
        for y,n in [(205,'west'),(230,'gent')]:
            events+=click(265,y)+[dict(type='click',control='npc:travel'),dict(type='click',control='travel:accept'),
                    dict(type='wait_server'),dict(type='tick',milliseconds=6000),dict(type='checkpoint',name=n)]
        points=self.ui(events,'ship')[0]['checkpoints']
        for name,town,area,point in [('cancel',6,0,[886,149]),('west',3,6,[272,272]),('gent',6,0,[390,270])]:
            entry=points[name]['town']['entry']
            self.assertEqual((entry['town'],entry['area'],entry['position']),(town,area,point))
            self.assertNotIn('travel:accept',points[name]['control_names'])

    def test_trade(self):
        """按 SHP 索引购入材料、装备和设计图，出售时核对数量及三字段和。"""
        p=self.prepare(200000)
        test_town_presence.TownPresence.select(self,p,0)

        def trade(cmd,body,ok):
            """交易成功后还应收到最终的物品通知。"""
            p.send(cmd,body)
            k,op,row=p.receive()
            self.assertEqual((k,op,row[0]),(1,cmd,int(ok)),row)
            if ok:
                self.assertEqual(p.receive()[:2],(0,14))
                return struct.unpack_from('<I',row,1)[0]

        for item,count,shop in [(3175,0,2),(3175,1,1000),(3175,1,35),(27001,2,2),(1016,1,1000)]:
            trade(21,struct.pack('<III',item,count,shop),False)
        self.assertEqual(trade(21,struct.pack('<III',3175,8,2),True),199920)
        trade(24,struct.pack('<BHHI',0,73,3,75),False)
        self.assertEqual(trade(24,struct.pack('<BHHI',0,73,3,76),True),199926)
        self.assertEqual(trade(21,struct.pack('<III',27001,1,2),True),197826)
        self.assertEqual(trade(21,struct.pack('<III',5092,1,35),True),47826)
        trade(21,struct.pack('<III',5092,1,35),False)
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items WHERE slot>10 ORDER BY slot').fetchall(),
                             [(41,5092,1),(73,3175,5)])
            self.assertEqual(db.execute('SELECT durability FROM character_items WHERE slot=10').fetchone(),(35,))

    def test_sell_continue(self):
        """出售模式只开一次，先卖堆叠中的一件，再点剩下的一件，确认后右键退出。"""
        from test_item_hover import checkpoint, click as press
        self.seed([(0, 73, 3175, 2, 0, b'', 0)]).close()
        self.db = self.root / 'characters.json'
        before = self.state()[0]
        events = ENTER + enter_street() + click(30, 235) + [
            press('npc:shop'), press('inventory:page:2'), press('shop:sell')]
        events += click(348, 220) + [checkpoint('amount'), press('stack-number:minus'),
                                    press('stack-number:ok'), checkpoint('quote'),
                                    press('trade:accept'), dict(type='wait_server'), checkpoint('first')]
        events += click(348, 220) + [checkpoint('second'), press('trade:accept'),
                                    dict(type='wait_server'), checkpoint('empty')]
        events += test_equipment.right_click(348, 220) + [checkpoint('exit')]
        points = self.ui(events, 'sell-continue')[0]['checkpoints']
        for key in ('amount', 'quote', 'second', 'exit'):
            self.assertEqual(points[key]['ui']['cursor']['frame'], 62, key)
        for key in ('first', 'empty'):
            self.assertIn(points[key]['ui']['cursor']['frame'], range(68, 72), key)
        self.assertIn('trade:accept', points['second']['control_names'])
        self.assertIn('shop:sell', points['exit']['control_names'])
        self.assertEqual(self.state(), (before + 4, []))

    def test_sell_stack(self):
        """两种出售入口均按堆叠数量选择，只有成功回包播放背包金币音效。"""
        from test_inventory_discard import state
        from test_item_hover import checkpoint, click as press
        self.seed([(0, 73, 3175, 8, 0, b'', 0)]).close()
        self.db = self.root / 'characters.json'
        before = self.state()[0]
        choose = [press('shop:sell')] + click(348, 220)
        drop = click(348, 220)[:2] + [pointer(93, 214), dict(type='mouse', down=False)]
        events = ENTER + enter_street() + click(30, 235) + [press('npc:shop'), press('inventory:page:2')]
        events += choose + [checkpoint('whole'), press('stack-number:cancel'), checkpoint('amount_cancel')]
        events += drop + [checkpoint('drag'), press('stack-number:minus-ten'),
                          press('stack-number:ok'), checkpoint('zero')]
        events += choose + [press('stack-number:minus'), press('stack-number:ok'),
                            checkpoint('confirm'), press('trade:cancel'), checkpoint('quote_cancel')]
        events += drop + [dict(type='text', text='7'), press('stack-number:ok'),
                          checkpoint('again'), press('trade:accept'), dict(type='wait_server'),
                          checkpoint('sold')]
        events += choose + [checkpoint('one'), press('trade:cancel')]
        points = self.ui(events, 'sell-stack')[0]['checkpoints']
        for key in ('amount_cancel', 'quote_cancel', 'sold'):
            self.assertEqual(points[key]['ui']['cursor']['frame'], 62, key)
        for key in ('whole', 'drag'):
            self.assertEqual(state(points[key], 'stack-number:input')['editor']['text'], '8')
            self.assertNotIn('trade:accept', points[key]['control_names'])
        self.assertNotIn('stack-number:input', points['zero']['control_names'])
        self.assertNotIn('trade:accept', points['zero']['control_names'])
        for key, count, gold in [('confirm', 7, 14), ('again', 7, 14), ('one', 1, 2)]:
            point = points[key]
            self.assertNotIn('stack-number:input', point['control_names'])
            message = ''.join(state(point, n)['text'] for n in point['control_names']
                              if n.startswith('trade:message:'))
            self.assertIn(f']{count}个', message)
            self.assertIn(f'总出售价为{gold}金币', message)
        for key in ('again', 'sold', 'one'):
            tags = [c['Play']['tag'] for c in points[key]['audio']['commands'] if 'Play' in c]
            self.assertEqual(tags.count('GOLD_DROP1'), int(key != 'again'))
            self.assertNotIn('GOLD_DROP2', tags)
        self.assertEqual(self.state(), (before + 14, [(1, 0)]))

    def test_sell_rejected(self):
        """频道因余额溢出拒绝出售时保持物品、余额且不播放金币声音。"""
        from test_item_hover import click as press
        self.seed([(0, 73, 3175, 2, 0, b'', 0)]).close()
        self.db = self.root / 'characters.json'
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE character_progress SET gold=2147483647')
        before = self.state()
        events = ENTER + enter_street() + click(30, 235) + [
            press('npc:shop'), press('inventory:page:2'), press('shop:sell')]
        events += click(348, 220) + [press('stack-number:ok'), press('trade:accept'),
                                    dict(type='wait_server')]
        report = self.ui(events, 'sell-rejected')[0]
        tags = [c['Play']['tag'] for c in report['audio']['commands'] if 'Play' in c]
        self.assertNotIn('GOLD_DROP1', tags)
        self.assertNotIn('GOLD_DROP2', tags)
        self.assertEqual(self.state(), before)

    def test_popup_menu_while_learning(self):
        """按录像在赛丽亚房间点奥菲利亚，验证命令优先、技能栏卸载、物品栏复用和商店焦点。"""
        self.student(60).close()

        def snap(name):
            """保留宽屏控件、两侧常驻槽、按键及技能状态。"""
            return [dict(type='checkpoint', name=name)]

        def residents(frame):
            """按真实侧槽取活动窗口，排除已回收到池的旧代际。"""
            manager = frame['game_ui']['manager']
            return [manager['instances'][h['slot']]['kind']['Resident'] if h else None
                    for h in manager['resident_sides']]

        menu = click(43, 326)
        # 录像里的物品店左侧图标。居中界面坐标在 854×480 画布上另有 INSET。
        icon = click(59, 358)
        events = ENTER + click(373, 202) + [
            dict(type='click', control='npc:learn'), dict(type='click', control='skills:page:4')]
        events += menu + snap('menu') + click(160, 380) + snap('outside')
        events += menu + icon[:2] + snap('held') + [pointer(160, 380), icon[-1]] + snap('cancel')
        events += icon[:2] + [dict(type='tick', milliseconds=50)] + icon[-1:] + snap('shop')
        events += [dict(type='key', key='Escape'), dict(type='key', key='I')]
        events += [pointer(440, 30), dict(type='mouse', down=True), pointer(460, 54),
                   dict(type='mouse', down=False)] + snap('bag')
        # 同一行的文字部分与学习栏重叠，再用已经移动过的物品栏打开一次。
        events += menu + click(100, 358) + snap('reuse')
        states = self.ui(events, 'npc-menu-over-learning')[0]['checkpoints']
        for name in ('menu', 'held', 'cancel', 'outside'):
            self.assertEqual(residents(states[name]), [4, 5], name)
            self.assertEqual('npc:shop' in states[name]['control_names'], name != 'outside', name)
            self.assertNotIn('learn:accept', states[name]['control_names'])
        self.assertNotIn(states['outside']['ui']['cursor']['frame'], range(64, 68))
        for name in ('shop', 'reuse'):
            frame = states[name]
            self.assertEqual(residents(frame), [7, 0], name)
            manager = frame['game_ui']['manager']
            self.assertEqual(manager['focus'], manager['resident_sides'][0])
            self.assertEqual(manager['layers']['Resident'], manager['resident_sides'][::-1])
            self.assertFalse({'npc:menu', 'learn:mode', 'skills:page:4', 'trade:accept'}
                             & set(frame['control_names']))
            self.assertIn('shop:buy', frame['control_names'])
            self.assertEqual(sum(key.startswith('shop:item:') for key in frame['control_names']), 9)
            self.assertEqual(frame['game_ui']['data']['skill_info']['sp'], 35)
        bag = states['bag']['game_ui']['manager']
        reuse = states['reuse']['game_ui']['manager']
        handle = bag['resident_sides'][1]
        self.assertEqual(handle, reuse['resident_sides'][1])
        for manager in (bag, reuse):
            self.assertEqual(manager['instances'][handle['slot']]['position'], [354, 64])

    def test_shop_ui(self):
        """鼠标切换购买和出售，先取消一笔，再通过两次确认买入并卖出。"""
        self.prepare(10000).close()
        def button(name):
            """点击按钮声明的原命中区。"""
            return [dict(type='click',control=name)]
        actions=ENTER+enter_street()+click(30,235)+button('npc:shop')
        # 普通手形和购买模式都由释放格决定，按下移出不提交。
        actions+=click(93,214)[:2]+[dict(type='checkpoint',name='held'),pointer(320,260),
                                    dict(type='mouse',down=False),dict(type='checkpoint',name='outside')]
        actions+=click(93,214)+button('trade:cancel')
        actions+=button('shop:buy')+[dict(type='checkpoint',name='buy')]+click(93,214)+button('trade:cancel')
        actions+=button('shop:buy')+click(93,214)+button('trade:accept')+[dict(type='wait_server')]
        actions+=button('shop:sell')+test_equipment.right_click(378,220)+[dict(type='checkpoint',name='cancelled')]
        actions+=click(378,220)[:2]+[pointer(93,214),dict(type='mouse',down=False),
                                    dict(type='checkpoint',name='dropped')]+button('trade:cancel')
        actions+=button('shop:sell')+[dict(type='checkpoint',name='sell')]+click(378,220)+button('trade:accept')
        actions+=[dict(type='wait_server'),dict(type='checkpoint',name='after_sale')]
        report = self.ui(actions, 'trade')[0]
        points = report['checkpoints']
        tags = [c['Play']['tag'] for c in report['audio']['commands'] if 'Play' in c]
        self.assertEqual(tags.count('GOLD_DROP1'), 1)
        self.assertNotIn('GOLD_DROP2', tags)
        for name in ('held','outside','cancelled'):
            self.assertNotIn('trade:accept', points[name]['control_names'])
        self.assertEqual(points['cancelled']['ui']['cursor']['frame'],62)
        self.assertIn('inventory:item:10',points['cancelled']['control_names'])
        self.assertIn('trade:accept',points['dropped']['control_names'])
        self.assertIn(points['buy']['ui']['cursor']['frame'],range(64,68))
        self.assertIn(points['sell']['ui']['cursor']['frame'],range(68,72))
        self.assertIn(points['after_sale']['ui']['cursor']['frame'],range(68,72))
        self.assertEqual(len(self.state()[1]),3)
        self.assertGreater(self.state()[0],7900)
        self.assertLess(self.state()[0],10000)

    def test_repair(self):
        """实测单件、全修、重复请求、满耐久、非法空间和快速栏范围。"""
        m = OriginalSkills()
        self.assertEqual(cost(m, 12345, 25, 10, 40, 1.5), 4166)
        p = self.prepare(1000)
        test_town_presence.TownPresence.select(self, p, 0)
        for space, slot in [(1, 9), (0, 0), (3, 23), (0, 11)]:
            p.send(25, struct.pack('<BH', space, slot))
            self.assertEqual(p.receive(), (1, 25, bytes([0, 17])))
        gold = 1000 - cost(m, 560, 1, 1) - cost(m, 1680, 3, 10)
        for _ in range(2):
            p.send(25, struct.pack('<BH', 0, 65535))
            self.assertEqual(p.receive(), (1, 25, struct.pack('<BIBH', 1, gold, 0, 65535)))
            self.assertEqual(self.state(), (gold, [(911, 35), (123, 0), (789, 35)]))
        gold -= cost(m, 4800, 6, 0)
        p.send(25, struct.pack('<BH', 0, 9))
        self.assertEqual(p.receive(), (1, 25, struct.pack('<BIBH', 1, gold, 0, 9)))
        self.assertEqual(self.state(), (gold, [(911, 35), (123, 35), (789, 35)]))

    def test_sharan_giveup_button(self):
        """附魔师点击莎兰，逐态核对放弃副职业的实际像素，确认后只取消。"""
        import json
        from reference_npk import ROOT, parse_img, decode_pixels
        from test_ui_runtime import png
        from test_town_presence import walk

        self.seed([]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_area SELECT character_id,3,2,474,234,5 FROM characters')
            db.execute('INSERT INTO dungeon_permissions SELECT character_id,2,1 FROM characters')
            db.execute('INSERT INTO character_expert_jobs SELECT character_id,1,0 FROM characters')

        def capture(name):
            """在当前指针状态下保存菜单像素和控件位置。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root/f'{name}.png'))

        events = ENTER + enter_street() + walk('Down', 630) + walk('Left', 1460) + walk('Up', 940)
        events += [dict(type='tick', milliseconds=6000)] + walk('Up', 580) + walk('Right', 2480)
        events += click(400, 242) + [capture('normal'), pointer(495, 336), capture('hover'),
                  dict(type='mouse', down=True), capture('pressed'), dict(type='mouse', down=False),
                  dict(type='checkpoint', name='confirm'), dict(type='click', control='disjoint:cancel')]
        cp = self.ui(events, 'sharan')[0]['checkpoints']
        self.assertIn('disjoint:ok', cp['confirm']['control_names'])
        root = ROOT/'dnf-client'
        packages = json.loads((root/'ui-resources.json').read_bytes())['packages']
        pack, entry = next((p, e) for p in packages for e in p['entries']
                           if e['path'] == 'sprite/interface/popup02.img')
        raw = (root/pack['output']).read_bytes()[entry['offset']:][:entry['bytes']]
        img = parse_img(raw)
        for name, frame in [('normal', 145), ('hover', 146), ('pressed', 147)]:
            state = cp[name]
            i = state['control_names'].index('npc:giveup')
            x, y = state['ui']['states'][i]['position']
            _, _, rows = png(self.root/f'{name}.png')
            _, pixels = decode_pixels(raw, img, frame)
            # 只比不透明像素，排除最右侧指针覆盖区域及透过按钮的场景动画。
            samples = [(j % 100, j // 100, bytes((r, g, b)))
                       for j, (b, g, r, a) in enumerate(struct.iter_unpack('4B', pixels))
                       if a == 255 and j % 100 < 90]
            self.assertTrue(samples)
            self.assertEqual(b''.join(rows[y+dy][3*(INSET+x+dx):3*(INSET+x+dx+1)] for dx, dy, _ in samples),
                             b''.join(rgb for _, _, rgb in samples), name)

    def test_town_windows(self):
        """镜像赛丽亚和铁匠共用 NPC 指针，菜单遮挡、对话、单件和全部修理均经过公共窗口。"""
        def snap(name):
            """截取当前页面控件和实际渲染游标。"""
            return dict(type='checkpoint', name=name)

        def button(name):
            """通过控件名字定位实际按钮。"""
            return [dict(type='click', control=name)]

        self.prepare(10000).close()
        esc = dict(type='key', key='Escape')
        actions = ENTER + [pointer(372,199), snap('hover'), dict(type='tick', milliseconds=180),
                           snap('hover2'), pointer(242,150), snap('out')]
        actions += click(373,202) + [snap('menu'), dict(type='tick', milliseconds=180), snap('redraw')]
        actions += button('npc:talk') + [snap('talk'),esc]
        # 聊天区贴视口左沿，技能提示与铁匠仍按城镇地图投影拾取。
        actions += enter_street() + [pointer(30-INSET,130),snap('chat'),pointer(104,130),snap('skills'),pointer(30,235),snap('linus')]
        actions += click(30,235) + [snap('smith')] + button('npc:shop') + button('shop:repair') + [snap('repair')]
        actions += click(348,220) + button('repair:cancel') + [snap('cancel')]
        actions += button('shop:repair') + click(348,220) + button('repair:accept')
        actions += [dict(type='wait_server'),snap('single')] + button('shop:all')
        actions += button('repair:accept') + [dict(type='wait_server'),snap('all'),esc,snap('exit')]
        result = self.ui(actions,'town')[0]['checkpoints']
        cursor = lambda name: result[name]['ui']['cursor']['frame']
        self.assertIn(cursor('hover'),range(120,124))
        self.assertEqual(cursor('hover2'),120 + (cursor('hover')+1)%4)
        self.assertEqual(cursor('out'),62)
        self.assertEqual(cursor('menu'),62)
        # A70FE5..A71359 按实际显示的行数定位，缺少任务时后续命令不留空行。
        for name, origin, commands in [
            ('menu', (373, 202), ['talk', 'shop', 'learn', 'quest', 'cash']),
            ('smith', (30, 235), ['talk', 'shop', 'learn']),
        ]:
            cp = result[name]
            rows = [(label, state['position']) for label, state in zip(cp['control_names'], cp['ui']['states'])
                    if label.startswith('npc:') and label not in ('npc:menu', 'npc:face', 'npc:title')]
            self.assertEqual(rows, [('npc:' + cmd, [origin[0], origin[1] + 21 * i])
                                    for i, cmd in enumerate(commands, 1)])
        sounds = []
        for name, added in [('menu', ['R_NPC_SERIA_TALK', 'COMMAND_SHOW']), ('redraw', []),
                            ('talk', ['COMMAND_SELECT']), ('smith', ['R_NPC_RINUS_TALK', 'COMMAND_SHOW']),
                            ('repair', ['COMMAND_SELECT'])]:
            sounds.extend(added)
            self.assertEqual([tag for c in result[name]['audio']['commands']
                              if (tag := c.get('Play', {}).get('tag')) in
                              ('R_NPC_SERIA_TALK', 'R_NPC_RINUS_TALK', 'COMMAND_SHOW', 'COMMAND_SELECT')],
                             sounds, name)
        self.assertIn('npc-dialog:body',result['talk']['control_names'])
        self.assertEqual(cursor('chat'),62)
        self.assertIn(cursor('skills'),range(220,223))
        self.assertIn(cursor('linus'),range(120,124))
        self.assertEqual(cursor('repair'),9)
        self.assertNotIn('repair:accept',result['cancel']['control_names'])
        self.assertNotIn('shop:all',result['exit']['control_names'])
        self.assertEqual(self.state(),(9344,[(911,35),(123,35),(789,35)]))

    def test_rollback(self):
        """余额不足及批处理中第二件失效时，第一件也不得写入。"""
        p = self.prepare(1)
        test_town_presence.TownPresence.select(self, p, 0)
        before = self.state()
        p.send(25, bytes([0, 255, 255]))
        self.assertEqual(p.receive(), (1, 25, bytes([0, 10])))
        self.assertEqual(self.state(), before)
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE character_progress SET gold=1000')
            db.execute('UPDATE character_items SET expires_at=1 WHERE space=0 AND slot=3')
        before = self.state()
        p.send(25, bytes([0, 255, 255]))
        self.assertEqual(p.receive(), (1, 25, bytes([0, 17])))
        self.assertEqual(self.state(), before)


class NpcMaterials(unittest.TestCase):
    """独立核对重封包的目录、来源及正文。"""

    def test_registry(self):
        """独立遍历 MAP 的 NPC 段，验证每个可加载人物的动画、头像和全部商店声明。"""
        import json
        import re
        from collections import Counter
        from reference_npk import ROOT
        from reference_pvf import Archive
        from town_area_resources import parse
        root=ROOT/'dnf-client'
        a=Archive.open(root/'Script.pvf')
        def registry(folder,ext):
            """保持登记表原始编号，不用文件名推测编号。"""
            data=a.read(folder+'/'+folder+'.lst')
            return {int(k):folder+'/'+path.decode('ascii').lower() for k,path in
                    re.findall(rb'([0-9]+)\s+`([^`]+\.'+ext+rb')`',data,re.I)}
        actors=registry('npc',b'npc')
        shops=registry('itemshop',b'shp')
        available=set()
        for name in ('npc','storage','ui','item-summon'):
            available.update(json.loads((root/(name+'-resources.json')).read_bytes())['image_candidates'])
        self.assertEqual((len(actors),len(shops)),(65,42))
        self.assertEqual([k for k,v in actors.items() if v not in a.by_path],[16])
        for k,script in actors.items():
            if script not in a.by_path:
                continue
            doc=a.read(script)
            path=re.search(rb'\[field animation\]\s*`([^`]+)`',doc,re.I)[1].decode('ascii').lower()
            ani=parse(a.read('npc/'+path))
            for image in ani['image_paths']:
                if image['text']:
                    self.assertIn('sprite/'+image['text'].lower(),available,script)
            for face in re.findall(rb'\[popup face\]\s*`([^`]+)`',doc,re.I):
                self.assertIn('sprite/'+face.decode('ascii').lower(),available,script)
            for key in re.findall(rb'`\[(?:item ?shop|product item)\]`\s+(\d+)',doc,re.I):
                self.assertIn(shops[int(key)],a.by_path)
        occurrences=Counter()
        missing=set()
        for path in a.by_path:
            if not path.endswith('.map') or path.startswith('sample/'):
                continue
            for block in re.findall(rb'\[npc\](.*?)\[/npc\]',a.read(path),re.I|re.S):
                for raw in re.findall(rb'(-?\d+)\s+`\[(?:right|left)\]`',block,re.I):
                    key=int(raw)
                    occurrences[key]+=1
                    if key not in actors:missing.add(path)
        self.assertEqual(missing,{'map/hendonmyre/jap_replace/hendon.map'})
        self.assertEqual(set(occurrences)-actors.keys(),{43,*range(46,55)})
        self.assertEqual(sum(occurrences.values()),355)
        self.assertEqual([occurrences[n] for n in (1000,1001,1005)],[175,72,6])

    def test_entries(self):
        """用两个读取器核对清单，逐条与原包比对。"""
        import json
        import subprocess
        from reference_npk import ROOT, filename_key, read_index, sha256
        from version_manifest import load_sources
        root = ROOT / 'dnf-client'
        source = load_sources()['client']
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        for manifest in ['npc-resources.json', 'npc-skill-resources.json', 'npc-service-resources.json', 'cash-shop-resources.json', 'cash-shop-tags.json', 'cash-shop-digit.json', 'cash-shop-level.json', 'mail-resources.json', 'npc-audio.json', 'upgrade-resources.json', 'upgrade-audio.json', 'town-agit-resources.json']:
            for package in json.loads((root/manifest).read_bytes())['packages']:
                name = package.get('output') or package['path']
                target = root / name
                original = source / (package.get('source') or name.replace('/npc_', '/').replace('/upgrade_', '/'))
                self.assertEqual(sha256(target), package['sha256'])
                self.assertEqual(sha256(original), package['source_sha256'])
                rows = json.loads(subprocess.check_output([ROOT/'target/debug/npk-tool', 'list', target]))
                with original.open('rb') as src, target.open('rb') as dst:
                    table = {r['path'].lower():r for r in read_index(src, original.stat().st_size, key)}
                    entries = read_index(dst, target.stat().st_size, key)
                    self.assertEqual([(r['path'], r['offset'], r['length']) for r in rows],
                                     [(r['path'], r['offset'], r['bytes']) for r in entries])
                    self.assertCountEqual([r['path'].lower() for r in entries],
                                          [(e if isinstance(e,str) else e['path']).lower() for e in package['entries']])
                    for row in entries:
                        old = table[row['path'].lower()]
                        src.seek(old['offset'])
                        dst.seek(row['offset'])
                        self.assertEqual(src.read(old['bytes']), dst.read(row['bytes']))
