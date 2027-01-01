"""同版公会技能、基地阶段和势力战通知的原函数与隔离频道回归。"""
from contextlib import closing
import struct
import unittest

import mysql_database
from reference_skill_exe import OriginalSkills
import test_npc
import test_power
import test_town_presence


class GuildNative(unittest.TestCase):
    """在原客户端映像中核对分派和数据对象，不调用操作系统或连接外部频道。"""

    def test_guild_catalog(self):
        """逐份核对职业、SKL、NPC 的学习声明，不能把十二个预留槽都当成可学技能。"""
        from reference_pvf import Archive
        from test_characters import ROOT
        import re
        pvf = Archive((ROOT / 'dnf-client/Script.pvf').read_bytes())

        def entries(directory, path):
            """按 LST 的相对路径取整份编号表。"""
            data = pvf.read(directory + '/' + path).decode('cp949', 'replace')
            return {int(i): p.lower() for i, p in re.findall(r'(\d+)\s+\x60([^\x60]+)\x60', data)}

        jobs = entries('skill', 'skilllist.lst')
        self.assertEqual(len(jobs), 6)
        guild = set()
        for job in jobs.values():
            rows = entries('skill', job)
            self.assertEqual(set(rows).intersection(range(200, 212)), {200, 201})
            for i, name in [(200, 'statusup.skl'), (201, 'experienceup.skl')]:
                self.assertEqual(rows[i].split('/')[-1], name)
                guild.add('skill/' + rows[i])
        self.assertEqual(len(guild), 12)
        skills = [p for p in pvf.by_path if p.startswith('skill/') and p.endswith('.skl')]
        self.assertEqual({p for p in skills if b'[purchase gsp]' in pvf.read(p).lower()}, guild)
        missing, offers = [], []
        for npc, path in entries('npc', 'npc.lst').items():
            if 'npc/' + path not in pvf.by_path:
                missing.append((npc, path))
                continue
            for block in re.findall(rb'\[skill\](.*?)\[/skill\]', pvf.read('npc/' + path).lower(), re.S):
                if re.search(rb'\b(20[0-9]|21[01])\b', block):
                    offers.append((npc, path, block.split()))
        self.assertEqual(missing, [(16, 'board_pub.npc')])
        self.assertEqual(offers, [(18, 'birken.npc', [b'\x60[common]\x60', b'200', b'201'])])

    def test_guild_price(self):
        """执行原详情着色和购买比较，余额等于价格时显示红字但能购买。"""
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_ECX
        from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EIP
        m = OriginalSkills()
        self.assertEqual(struct.unpack('<24I', m.cpu.mem_read(0xFB59C4, 96)),
                         (*range(204, 216), *range(200, 212)))
        # 仅代替字符串查找和格式化，价格、金币作为对应虚表调用的返回值。
        for ip in (0xB2EB90, 0xC5DA93):
            m.cpu.mem_write(ip, b'\xc3')
        for gold, color, target in [(99999, 0xff3232ff, 0x98A880), (100000, 0xff3232ff, 0x98A8BB),
                                    (100001, 0xffffffff, 0x98A8BB)]:
            m.cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
            m.cpu.reg_write(UC_X86_REG_EAX, gold)
            m.cpu.reg_write(UC_X86_REG_EBX, 100000)
            m.cpu.emu_start(0x9D9F60, 0x9D9FAD)
            self.assertEqual(m.read_i(m.cpu.reg_read(UC_X86_REG_ESP)) & 0xffffffff, color)
            m.cpu.reg_write(UC_X86_REG_EAX, gold)
            m.cpu.reg_write(UC_X86_REG_ECX, 100000)
            m.cpu.emu_start(0x98A87C, 0, count=2)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), target)

    def test_guild_status_levels(self):
        """执行原 200 的生效、刷新及解除。仅替换角色查表和属性对象的写入接口。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        m = OriginalSkills()
        m.equipped_level(1, 20, [], index=200)
        m.protect(m.skill + 8, 200)
        m.configure_owner(dict(chain=dict(job=0, mode=1, slots=[], ai=None),
                               skill_mp_multiplier=1, weapon_multipliers=[1]*4, cool_time_multiplier=1))
        table, status = m.allocate(0xB0), m.allocate(0xD8)
        m.write_i(m.actor + 0x2E6C, status)
        m.write_i(status, table)
        callbacks = m.code + 0x4000
        records = []

        def column(address, values):
            """在原列向量中另加一行互异的输入，区分原脚本四列相同时难以察觉的错位。"""
            m.write_vector(address, values, 8, m.protect)

        def record(cpu, address, size, data):
            """记录清空、增加四维、挂接与解除时实参的顺序。"""
            args = cpu.reg_read(UC_X86_REG_ESP) + 4
            if address == callbacks + 0x98:
                records.append(struct.unpack('<IIf', cpu.mem_read(args, 12)))
            elif address == 0x579D00:
                records.append(m.read_i(args))
            else:
                records.append(address - callbacks)

        for offset, raw in [(0x50, 'c21c00'), (0x68, 'b001c3'), (0x98, 'c20c00'), (0x9C, 'c3')]:
            # 虚表与回调区分开存放，所有实参仍由原 4E6EA0 决定。
            m.write_i(table + offset, callbacks + offset)
            m.cpu.mem_write(callbacks + offset, bytes.fromhex(raw))
            m.cpu.hook_add(UC_HOOK_CODE, record, begin=callbacks + offset, end=callbacks + offset)
        m.cpu.mem_write(0x579D00, bytes.fromhex('c20400'))
        m.cpu.hook_add(UC_HOOK_CODE, record, begin=0x579D00, end=0x579D00)
        levels = [4, 9, 15, 22, 30, 39, 49, 60]
        m.write_vector(m.skill + 0x23C, [levels + [i] for i in (1, 2, 3, 4)], 16, column)
        for level, value in enumerate(levels + [None], 1):
            records.clear()
            m.call(0x4E6EA0, [200, level], m.actor)
            self.assertEqual(records, [0x9C, (0, 0, value or 1), (3, 0, value or 2),
                                       (1, 0, value or 3), (2, 0, value or 4), 0x50])
        records.clear()
        m.call(0x4E6EA0, [200, 0], m.actor)
        self.assertEqual(records, [0x68, status])

    def test_guild_book(self):
        """核对 1200 到 1202 的构造目标，在真实模式分支运行到取所用槽号处。"""
        from reference_dungeon_exe import DungeonMachine
        m = DungeonMachine()
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.write_i(0x108BDD8, m.owner)
        for item in [1200, 1201, 1202]:
            index = m.cpu.mem_read(0x596D84 + item - 0x43A, 1)[0]
            self.assertEqual(m.read_i(0x596D5C + 4 * index), 0x595BF5)
            m.write_i(m.vector + 0x10, item)
            for mode, end in [(1, 0x5AAD98), (3, 0x5AAD32)]:
                m.write_i(m.owner + 0x18, mode)
                m.run(0x5AAD1F, end, esi=m.vector)
        self.assertEqual(m.read_i(0xD360F4 + 0xC0), 0x5AACD0)
        for ip, target in [(0x595C0C, 0x596BDE), (0x596BE9, 0x592240),
                           (0x5AAD9B, 0x5AAC90), (0x5AACBC, 0x489890)]:
            self.assertEqual(ip + 5 + m.read_i(ip + 1), target)
        self.assertEqual(m.cpu.mem_read(0x41628D, 2), bytes.fromhex('3c0b'))
        self.assertEqual(m.read_i(0x416296), 3034)
        m.parts = []
        m.write_i(m.bp + 8, 41)
        m.run(0x4898D0, 0x4898F4)
        self.assertEqual(struct.unpack_from('<H', m.parts[0], 1)[0], 32)
        self.assertEqual(b''.join(m.parts[1:]), struct.pack('<H', 41))

    def test_native_power_dungeon(self):
        """执行原表的行列寻址和结果窗口的黄金牌分派，保留实际地下城和窗口字段偏移。"""
        from reference_dungeon_exe import DungeonMachine
        from unicorn.x86_const import UC_X86_REG_ECX
        m = DungeonMachine()
        m.write_i(m.bp - 0x18, m.vector)
        for level in range(1, 100):
            for column in range(13):
                m.write_i(m.bp + 0xC, column)
                m.run(0x587A08, 0x587A1F, esi=level)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX),
                                 m.vector + 8 * ((level - 1) * 13 + column))
        m.write_i(0x108BDD8, m.obj)
        m.write_i(m.obj + 0x2C, m.vector)
        m.write_i(m.vector + 0x14, m.vector + 0x100)
        m.write_i(m.vector + 0x100 + 0x94, m.owner)
        for enabled in (1, 0):
            m.write_i(m.owner + 0x378, enabled)
            m.run(0x42BB56, 0x42BB82, edi=m.table)
            self.assertEqual(m.cpu.mem_read(m.table + 0x3B9, 1), bytes([enabled]))
            m.run(0xAA39BA, 0xAA39C4 if enabled else 0xAA3A1E, esi=m.table)
            m.run(0xAA6ACA, 0xAA6AD8 if enabled else 0xAA6E2B, esi=m.table)

    def test_dispatch(self):
        """同号的命令和通知分表，未分派的预留项不得推导成业务逻辑。"""
        m = OriginalSkills()
        for opcode, target in [
            (167, 0x43609A), (171, 0x4361E6), (172, 0x4361F0), (173, 0x4362C1),
            (174, 0x436369), (196, 0x4373D7), (202, 0x437801), (203, 0x437998),
            (204, 0x4379A3), (205, 0x437A4B), (206, 0x43783D), (214, 0x4360F2), (215, 0x43612E),
            (233, 0x4363EA), (234, 0x436422), (236, 0x43647A), (237, 0x436575),
            (244, 0x436692),
        ]:
            self.assertEqual(m.read_i(0x438438 + opcode * 4), target)
        for opcode in (175, 229, 239, 240):
            self.assertEqual(m.read_i(0x438438 + opcode * 4), 0x43841E)
        index = m.cpu.mem_read(0x4202B8 + 242, 1)[0]
        self.assertEqual(m.read_i(0x41FFF0 + index * 4), 0x41F90A)
        for table, opcode, word in [
            (0xFB1880, 205, 'ENUM_NOTIPACKET_GUILD_AGIT_INFO'),
            (0xFB1880, 206, 'ENUM_NOTIPACKET_SERVER_MESSAGE_INFO'),
            (0xFB1C60, 232, 'ENUM_CMDPACKET_SERVER_MESSAGE_SEND'),
            (0xFB1C60, 233, 'ENUM_CMDPACKET_SERVER_MESSAGE_CHECK'),
            (0xFB1C60, 205, 'ENUM_CMDPACKET_JOIN_POWER_WAR'),
            (0xFB1C60, 31, 'ENUM_CMDPACKET_BUY_SKILL'),
            (0xFB1C60, 243, 'ENUM_CMDPACKET_POWER_WAR_INFO'),
        ]:
            at = m.read_i(table + opcode * 4)
            data = (word + '\0').encode('utf-16le')
            self.assertEqual(m.cpu.mem_read(at, len(data)), data)

    def test_native_statue(self):
        """执行原客户端 4DABF0 六职业空槽选择及两条留言发送链，保留原字段宽度与次序。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        m = OriginalSkills()
        for job, items in enumerate([
            [-1,39400,-1,40600,41000,41800,-1,-1,42200,27900],
            [-1,43400,-1,44600,45000,45800,-1,-1,46200,29000],
            [-1,47400,-1,48600,49000,49800,-1,-1,50200,31300],
            [-1,51400,-1,52600,53000,53800,-1,-1,54200,33300],
            [-1,55400,55820,56600,57000,57800,-1,-1,58200,35000],
            [1600000,1610000,-1,1640000,1650000,1670000,-1,-1,1680000,31300],
        ]):
            self.assertEqual([m.call(0x4DABF0,[job,slot]) for slot in range(10)], items)
        for op, target in [(232,0x41F7D4),(233,0x41F83C)]:
            index = m.cpu.mem_read(0x4202B8 + op - 1, 1)[0]
            self.assertEqual(m.read_i(0x41FFF0 + index * 4), target)
        fields=[]

        def record(cpu, ip, size, data):
            """记录 B3CA20 命令号、B3CB00 字节串与 43F640 的原字段顺序。"""
            at=cpu.reg_read(UC_X86_REG_ESP)+4
            v=m.read_i(at)
            fields.append(bytes(cpu.mem_read(v,m.read_i(at+4))) if ip==0xB3CB00 else v)

        for ip,n in [(0xB3CA20,4),(0xB3CB00,8),(0x43F640,4)]:
            m.cpu.mem_write(ip,b'\xc2'+struct.pack('<H',n))
            m.cpu.hook_add(UC_HOOK_CODE,record,begin=ip,end=ip)
        m.cpu.mem_write(0xB3DB10,b'\xc3')
        m.cpu.mem_write(0xB71110,bytes.fromhex('8b442404 c3'))
        m.cpu.mem_write(0xB30C10,b'\xb8'+struct.pack('<I',m.actor+0x1dc)+b'\xc3')
        m.write_i(0x10DC134,m.actor)
        m.call(0x5386A0,[3])
        m.call(0x5386E0,[3,m.skill])
        self.assertEqual(fields,[233,b'\x03',232,b'\x03',m.skill,m.actor+0x1dc])

    def test_power_war_result(self):
        """运行 236 的原取数、参战判定、成绩入列及分阶段绘制，核对六个字段和音效时序。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ESP
        m = OriginalSkills()
        manager, user, war = m.allocate(0x1920), m.allocate(0x48), m.allocate(0x58)
        view, window, table = m.allocate(0x100), m.allocate(0x70), m.allocate(0x20)
        show = m.code + 0x5800
        for address, value in [(0x108C6F0, manager), (manager + 0x1914, view), (0x108C6BC, user),
                               (user + 0x2c, m.actor), (0x10DCE54, war), (view + 0x48, window),
                               (window, table), (table + 0x10, show)]:
            m.write_i(address, value)
        m.protect(0x10DC180, 1)
        m.call(0x580930, [2345, 3456])
        # 只替换网络取数、按编号查找角色、外部窗口、音效和实际像素输出。
        m.cpu.mem_write(0x56E250, b'\xb8' + struct.pack('<I', m.actor) + bytes.fromhex('c20400'))
        for target, pop in [(0xBC8210, 0), (0xBC82A0, 0), (0xBC3C70, 0), (0xBC3BF0, 8),
                            (0x4498C0, 0), (0x449910, 0), (show, 4), (0xBAC6E0, 28), (0xBCBBE0, 12),
                            (0x5821A0, 4), (0x582730, 4), (0x582830, 4), (0xBB6D10, 16),
                            (0xBB6AC0, 4)]:
            m.cpu.mem_write(target, b'\xc2' + struct.pack('<H', pop))
        sounds, titles = [], []

        def io(cpu, address, size, data):
            """给原接收器输出已解出的整数并记录原渲染调用。"""
            arg = m.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4)
            if address in (0xBC8210, 0xBC82A0):
                length = 1 if address == 0xBC8210 else 4
                cpu.mem_write(arg, next(packet).to_bytes(length, 'little'))
            elif address == 0x4498C0:
                sounds.append(arg)
            elif address == 0xBAC6E0 and arg in (5, 6, 7):
                titles.append(arg)

        for ip in (0xBC8210, 0xBC82A0, 0x4498C0, 0xBAC6E0):
            m.cpu.hook_add(UC_HOOK_CODE, io, begin=ip, end=ip)
        for joined in (0, 1):
            packet = iter([0, 765, 14, 8067, 57, 6, 48])
            m.write_i(m.actor + 0x210, joined)
            m.cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
            m.cpu.reg_write(UC_X86_REG_EBX, 0)
            m.cpu.reg_write(UC_X86_REG_ESP, 0x200c000)
            m.cpu.emu_start(0x43647A, 0x43841E, count=9000)
            self.assertEqual(m.read_i(view + 4), 2 * joined)
        self.assertEqual(struct.unpack('<8I', m.cpu.mem_read(view + 0xD8, 32)),
                         (2345, 3456, 6, 8067, 57, 48, 14, 765))
        for side in (1, 2, 0):
            m.write_i(m.actor + 0x20C, side)
            m.call(0x582660, [255], view)
        self.assertEqual(titles, [6, 5, 7])
        m.write_i(m.actor + 0x20C, 2)
        for stage, duration in enumerate([800, 150, 150, 150, 150, 1000, 1000, 150, 150, 3000, 1499], 2):
            for age in [duration - 1, duration]:
                m.write_i(0x20c7020, age)
                m.call(0x582940, [window], view)
                self.assertEqual(m.read_i(view + 4), stage if age < duration else (stage + 1) % 13)
        self.assertEqual(sounds, [0xD34C3C, 0xD34C3C, 0xD34C18, 0xD34C18])

    def test_process_and_stage(self):
        """执行原战况覆盖和阶段写入函数，仅预置已构造的本地对象。"""
        m = OriginalSkills()
        war, agit = m.allocate(0x58), m.allocate(8)
        m.write_i(0x10DCE54, war)
        m.call(0x580950, [300, 500, 12, 3, 5])
        self.assertEqual(struct.unpack('<5I', m.cpu.mem_read(war + 12, 20)), (300, 500, 12, 3, 5))
        m.call(0x580930, [400, 800])
        self.assertEqual(struct.unpack('<5I', m.cpu.mem_read(war + 12, 20)), (400, 800, 12, 3, 5))
        for stage in (1, 2, 3, 4, 5):
            m.call(0x423170, [stage], agit)
            self.assertEqual(m.read_i(agit + 4), stage)


class GuildSkillSession(unittest.TestCase):
    """复用真实角色、命令 71 和选角通知，在临时库预置公会等级或基地阶段。"""
    setUp, tearDown = test_power.GuildServices.setUp, test_power.GuildServices.tearDown
    start, stop = test_power.GuildServices.start, test_power.GuildServices.stop
    peer, seed, ui = test_power.GuildServices.peer, test_power.GuildServices.seed, test_power.GuildServices.ui
    prepare, setup_master = test_power.GuildServices.prepare, test_power.GuildServices.setup_master

    def test_guild_book(self):
        """命令 243、21、32 贯通真实商店报价、跨状态校验、库存及公会经验。"""
        p = self.prepare()

        def buy(ok, count=1):
            """原商店命令没有客户端提供的价格或公会编号。"""
            p.send(21, struct.pack('<III', 1200, count, 37))
            kind, op, body = p.receive()
            self.assertEqual((kind, op, body[0]), (1, 21, int(ok)))
            if ok:
                self.assertEqual(p.receive()[:2], (0, 70))
                self.assertEqual(p.receive()[:2], (0, 14))
                return struct.unpack_from('<H', body, 17)[0]

        def points(value):
            """验证 41F90A 的精确字节布局和真实余额。"""
            p.send(243, b'')
            self.assertEqual(p.receive(), (1, 243, struct.pack('<BHI', 1, 0, value) + bytes(11)))

        with closing(mysql_database.Session(self.db)) as db:
            with db:
                db.execute("INSERT INTO guild_power(guild_id,points) VALUES(1,1000)")
                db.execute("UPDATE guild_state SET level=9")
            points(1000)
            buy(False)
            with db:
                db.execute("UPDATE guild_state SET level=10")
                db.execute("UPDATE guild_members SET grade=2")
            buy(False)
            with db:
                db.execute("UPDATE guild_members SET grade=1")
            buy(False, 2)
            points(1000)
            slot = buy(True)
            points(500)
            self.assertEqual(buy(True), slot)
            points(0)
            buy(False)
            self.assertEqual(db.execute("SELECT gold FROM character_progress").fetchone(), (2700000,))
            for amount in [20000, 7]:
                if amount == 7:
                    with db:
                        db.execute("UPDATE guild_state SET experience=673677")
                p.send(32, struct.pack('<H', slot))
                self.assertEqual(p.receive(), (1, 32, struct.pack('<BHBIH', 1, slot, 11, amount, 0)))
                self.assertEqual(p.receive()[:2], (0, 14))
                self.assertEqual(p.receive()[:2], (0, 70))
                self.assertEqual(db.execute("SELECT experience FROM guild_state").fetchone(),
                                 (20000 if amount == 20000 else 673684,))
            p.send(32, struct.pack('<H', slot))
            self.assertEqual(p.receive(), (1, 32, bytes([0, 19])))
            self.assertFalse(db.execute("SELECT 1 FROM character_items WHERE item_id=1200").fetchall())

    def test_guild_book_ui(self):
        """真实快捷键送命令 32，反馈走 3034，背包不重复扣减，不改角色经验。"""
        from test_skill_info import press
        from test_chatting import lines
        self.setup_master(True)
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE character_items SET slot=3,item_id=1200,additional=2 WHERE item_id=3261")
            db.execute("UPDATE guild_state SET level=10")
        events = test_npc.ENTER + press('Digit1') + [dict(type='wait_server')]
        report = self.ui(events, 'guild-book')[0]
        self.assertEqual(report['flow']['page'], 'town')
        data = report['game_ui']['data']
        self.assertEqual(data['inventory']['spaces']['0']['3']['additional'], 1)
        self.assertEqual(data['guild']['experience'], 20000)
        self.assertEqual(data['progress']['experience'], 0)
        self.assertEqual(data['fatigue']['used'], 0)
        sounds = [v['Play']['tag'] for v in report['audio']['commands'] if 'Play' in v]
        self.assertEqual(sounds.count('GET_ITEM'), 1)
        self.assertIn('公会分数上升20000点', [v.strip() for v in lines(report)])

    def test_guild_skills(self):
        """两项技能逐级学习，验证缺钱回滚、满级、个人 SP 保持和每次通知 70 的最终余额。"""
        p = self.prepare()
        with closing(mysql_database.Session(self.db)) as db:
            with db:
                db.execute("UPDATE guild_state SET level=16,skill_points=16")
                db.execute("UPDATE character_progress SET gold=99999")
            p.send(31, bytes([200]))
            self.assertEqual(p.receive(), (1, 31, bytes([0, 0x5B])))
            self.assertEqual(db.execute("SELECT skill_points FROM guild_state").fetchone(), (16,))
            self.assertFalse(db.execute("SELECT 1 FROM guild_skills").fetchall())
            with db:
                db.execute("UPDATE character_progress SET gold=1600000")
            remaining, sp = 16, None
            for skill in (200, 201):
                for level in range(1, 9):
                    p.send(31, bytes([skill]))
                    kind, op, body = p.receive()
                    ok, personal, slot, key, learned = struct.unpack('<BHBBB', body)
                    if sp is None:
                        sp = personal
                    self.assertEqual((kind, op, ok, personal, slot, key, learned), (1, 31, 1, sp, 255, skill, level))
                    self.assertEqual(p.receive()[:2], (0, 14))
                    self.assertEqual(p.receive(), (0, 139, bytes([1])))
                    kind, op, info = p.receive()
                    self.assertEqual((kind, op), (0, 70))
                    remaining -= 1
                    offset = 4 + struct.unpack_from('<I', info)[0] + 15
                    gsp, count = struct.unpack_from('<HB', info, offset)
                    self.assertEqual((gsp, count), (remaining, skill - 199))
                    self.assertEqual(struct.unpack_from('<IB', info, offset + 3 + 5 * (count - 1)), (skill, level))
                    self.assertEqual(p.receive()[:2], (1, 70))
                p.send(31, bytes([skill]))
                self.assertEqual(p.receive(), (1, 31, bytes([0, 0x12])))
            self.assertEqual(db.execute("SELECT gold FROM character_progress").fetchone(), (0,))
            self.assertEqual(db.execute("SELECT skill_id,skill_level FROM guild_skills ORDER BY skill_id").fetchall(),
                             [(200, 8), (201, 8)])

    def test_membership_attributes_ui(self):
        """同一角色见习、转正重登和在线退出，公会技能展示与实际四维分别核对。"""
        p = self.seed([])
        p.create("会长乙")
        p.close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            with db:
                db.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'Citris')")
                db.execute("INSERT INTO guild_state(guild_id,master,level) VALUES(1,2,5)")
                db.execute("INSERT INTO guild_members VALUES(1,1,0),(2,1,1)")
                db.execute("INSERT INTO guild_skills VALUES(1,200,2),(1,201,1)")
            trainee = self.ui(test_npc.ENTER, 'trainee')[0]
            self.assertEqual(trainee['flow']['page'], 'town')
            with db:
                db.execute("UPDATE guild_members SET grade=4 WHERE character_id=1")

        def click(control):
            """通过当前实际场景登记的控件执行一次点击。"""
            return dict(type='click', control=control)

        sync = dict(type='wait_server')
        events = test_npc.ENTER + [dict(type='checkpoint', name='member'),
                 click('hud:navigation:1'), click('community:guild'), sync,
                 click('guild:select:0'), click('guild:leave'), click('guild:yes'), sync]
        left = self.ui(events, 'member')[0]
        member = left['checkpoints']['member']
        for point in (trainee, member):
            self.assertEqual(point['game_ui']['data']['guild']['skills'], [[200, 2], [201, 1]])
        self.assertIsNone(left['game_ui']['data'].get('guild'))
        for point in (trainee, member, left):
            skills = point['game_ui']['data']['skill_info']['skills']
            self.assertEqual([v[1:] for v in skills if v[1] in (200, 201)],
                             [[200, 2], [201, 1]] if point is member else [])
        for tag in ('[physical attack]', '[physical defense]', '[magical attack]', '[magical defense]'):
            before, boosted, after = (s['active_character']['status']['attributes']['values'][tag]['base']
                                      for s in (trainee, member, left))
            self.assertEqual((boosted - before, boosted - after), (9, 9), tag)

    def test_stage_transitions(self):
        """模拟基地阶段已经变更，只有原图、阶段、首个通路中心同时匹配才可强制换层。"""
        p = self.prepare()

        def travel(area, x, success):
            """验证换区响应与区域广播，拒绝时不换图。"""
            row = struct.pack('<HBBHHBB', p.actor, 8, area, x, 249, 5, 3)
            p.send(38, row[2:-1])
            self.assertEqual(p.receive(), (1, 38, bytes([0, int(not success)])))
            if success:
                self.assertEqual(p.receive(), (0, 23, row))
                self.assertEqual(p.receive(), (0, 24, test_town_presence.users(row)))

        with closing(mysql_database.Session(self.db)) as db:
            with db:
                db.execute("INSERT INTO guild_agit VALUES(1,1)")
            p.send(37, test_town_presence.position(872, 226))
            travel(0, 45, True)
            travel(1, 37, False)
            with db:
                db.execute("UPDATE guild_agit SET stage=2")
            travel(1, 38, False)
            travel(1, 37, True)
            with db:
                db.execute("UPDATE guild_agit SET stage=3")
            travel(2, 32, False)
            with db:
                db.execute("UPDATE guild_agit SET stage=4")
            travel(2, 32, True)

    def test_agit_stage_ui(self):
        """选角时由 70 和 205 建立四阶段基地，真实宽屏客户端走门进入 H0。"""
        self.setup_master(True)
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE guild_agit SET stage=4")
        events = test_npc.ENTER + test_town_presence.walk('Right', 2300) + [dict(type='tick', milliseconds=6000)]
        report = self.ui(events, 'agit-stage')[0]
        self.assertEqual(report['flow']['page'], 'town')
        entry = report['town']['entry']
        self.assertEqual((entry['town'], entry['area']), (8, 2))

    def test_birken_skill_ui(self):
        """在博肯处取消一次，再将 200 和 201 各学两级，验证价格、属性、刷新和 SP。"""
        from test_town_presence import enter_street, walk
        from test_skill_info import pointer, checkpoint
        self.setup_master()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("INSERT INTO character_tutorial_modules SELECT character_id,45 FROM characters")
            db.execute("UPDATE guild_state SET skill_points=5")
            db.execute("UPDATE character_progress SET gold=400000")

        def hit(name):
            """通过已绘制控件的命中区走原学习和确认窗口。"""
            return dict(type='click', control=name)

        tick, wait = dict(type='tick', milliseconds=6000), dict(type='wait_server')
        route = test_npc.ENTER + enter_street() + walk('Down', 550) + walk('Left', 1300) + walk('Down', 640)
        route += [tick] + walk('Down', 650) + walk('Right', 3100) + walk('Down', 1400)
        route += [tick] + walk('Down', 600) + walk('Right', 5200) + test_npc.click(404, 217)
        route += [hit('npc:learn'), pointer(137, 162), checkpoint('offer'),
                  hit('learn:skill:200'), checkpoint('ask'), hit('learn:cancel'), checkpoint('cancel')]
        for skill, name in [(200, 'first'), (200, 'second'), (201, 'both'), (201, 'empty')]:
            route += [hit(f'learn:skill:{skill}'), hit('learn:accept'), wait,
                      pointer(137, 162), checkpoint(name)]
        steps = self.ui(route, 'guild-learn')[0]['checkpoints']
        self.assertIn('learn:accept', steps['ask']['control_names'])
        self.assertNotIn('learn:accept', steps['cancel']['control_names'])
        self.assertEqual([k for k in steps['offer']['control_names']
                          if k.startswith('learn:skill:') and k.count(':') == 2],
                         ['learn:skill:200', 'learn:skill:201'])
        for point, color in [('offer', 0xffffffff), ('both', 0xff3232ff), ('empty', 0xff3232ff)]:
            lines = steps[point]['ui']['skill_info']['entries']
            self.assertEqual([row['color'] for row in lines if row['text'].strip() == '金币 : 100000'], [color])
        personal = steps['offer']['game_ui']['data']['skill_info']['sp']
        before = steps['offer']['active_character']['status']['attributes']['values']
        for count, name in enumerate(['cancel', 'first', 'second', 'both', 'empty']):
            step = steps[name]
            data = step['game_ui']['data']
            self.assertEqual(data['guild']['skill_points'], 5 - count)
            self.assertEqual(data['inventory']['spaces']['0']['0']['additional'], 400000 - count * 100000)
            self.assertEqual(data['skill_info']['sp'], personal)
            expected = [[200, min(2, count)]] if count else []
            if count >= 3:
                expected.append([201, count - 2])
            self.assertEqual(data['guild']['skills'], expected)
            self.assertEqual([row[1:] for row in data['skill_info']['skills'] if row[1] >= 200], expected)
            values = step['active_character']['status']['attributes']['values']
            for tag in ('[physical attack]', '[physical defense]', '[magical attack]', '[magical defense]'):
                self.assertEqual(values[tag]['base'] - before[tag]['base'], [0, 4, 9, 9, 9][count])

    def test_power_dungeon_ui(self):
        """从赫顿玛尔经过南部溪谷入口和原选图界面，确认首房和个人战点。"""
        from test_power_gate import to_south_gate
        from test_town_presence import walk
        from test_skill_info import checkpoint
        from reference_pvf import Archive
        from test_characters import ROOT
        self.setup_master()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("DELETE FROM power_war_ranking WHERE channel=1")
            db.execute("INSERT INTO power_war_ranking VALUES(1,1,0,0,0,X'00')")
            db.execute("INSERT INTO character_power(character_id,points) VALUES(1,10)")
            db.execute("UPDATE guild_power SET power=1")
        tick, wait = dict(type='tick', milliseconds=6000), dict(type='wait_server')
        route = to_south_gate()
        route += [tick, checkpoint('south')] + walk('Left', 6000) + [tick, checkpoint('gate')]
        route += [dict(type='click', control='worldmap-start'), wait, dict(type='tick', milliseconds=1000),
                  wait, dict(type='tick', milliseconds=2400)]
        fight = self.ui(route, 'power-start')[0]
        gate = fight['checkpoints']['gate']
        self.assertEqual((gate['town']['entry']['area'], gate['worldmap']['id']), (7, 14))
        self.assertEqual(gate['worldmap']['map']['dungeons'], [[100,-1]])
        self.assertEqual((fight['flow']['page'], fight['dungeon']['phase']), ('dungeon', 'Ready'))
        room = fight['dungeon']
        self.assertEqual((room['start']['position'], room['map_index'], room['boss']), ([4,1],12000,[0,2]))
        self.assertEqual([m['monster_index'] for m in room['start']['info']['Create']['monsters']], [61400]*15)
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        rows = pvf.read('dungeon/southerndale/table/southerndale.tbl').splitlines()[2:-1]
        self.assertEqual(len(rows), 99*13)
        raw = bytes(gate['game_ui']['data']['details'][0]['stats']['raw'])
        hp = struct.unpack_from('<i', raw)[0]
        scale = float(rows[(room['level']-1)*13+2])
        expected = gate['active_character']['status']['attributes']['values']['[hp max]']['base']
        expected += int(hp * (scale / 10)) - int(hp / 10)
        self.assertEqual(room['max_hp'], expected)
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT points FROM character_power').fetchone(), (10,))

    def test_status_battle_ui(self):
        """同一新角色从无公会进到已学八级 200 的公会，普通地下城首房检查四维。"""
        from test_dungeon_session import gate_events
        self.seed([]).close()
        initial = self.ui(test_npc.ENTER, 'guild-no-skill')[0]
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'Citris')")
            db.execute("INSERT INTO guild_state(guild_id,master,level) VALUES(1,1,16)")
            db.execute("INSERT INTO guild_members VALUES(1,1,1)")
            db.execute("INSERT INTO guild_skills VALUES(1,200,8),(1,201,8)")
        events = gate_events() + [dict(type='click', control='worldmap-start'), dict(type='wait_server'),
                                  dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                                  dict(type='tick', milliseconds=2400)]
        fight = self.ui(events, 'guild-skill-battle')[0]
        self.assertEqual((fight['flow']['page'], fight['dungeon']['phase']), ('dungeon', 'Ready'))
        for scene in (fight['checkpoints']['gate'], fight):
            values = scene['active_character']['status']['attributes']['values']
            base = initial['active_character']['status']['attributes']['values']
            for tag in ('[physical attack]', '[physical defense]', '[magical attack]', '[magical defense]'):
                self.assertEqual(values[tag]['base'] - base[tag]['base'], 60, tag)
            skills = scene['game_ui']['data']['skill_info']['skills']
            self.assertEqual([x for x in skills if 204 <= x[0] <= 215], [[204, 200, 8], [205, 201, 8]])

    def test_cross_channel_experience(self):
        """会长在另一频道学满 201，同队的正式和见习会员逐怪、通关分别结算。"""
        from test_party_combat import PartyCombat
        from test_pvp import request, until
        from test_characters import FIXTURE_PASSWORD, wire_string
        group = PartyCombat()
        group.root = self.root

        def member(index, name):
            """单独注册临时账号，组队入场核验账号唯一性。"""
            import secrets
            account = 'g' + secrets.token_hex(5)
            body = bytes(2) + wire_string(account) + wire_string(FIXTURE_PASSWORD)
            with closing(self.peer(False)) as init:
                init.send(0)
                self.assertEqual(request(init, 0xffff, body), b'\1')
            p = self.peer(False)
            p.send(0)
            self.assertEqual(request(p, 1, body)[0], 1)
            if index == 2:
                p.change_channel(10)
            p.roster()
            self.assertEqual(p.create(name)[0], b'\1')
            return p

        a, b, master = [member(i, name) for i, name in enumerate(('同图甲', '同图乙', '会长丙'))]
        database = self.root / 'characters.json'
        with closing(mysql_database.Session(database)) as db, db:
            db.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'Citris')")
            db.execute("INSERT INTO guild_state(guild_id,master,level,skill_points) VALUES(1,3,15,1)")
            db.execute("INSERT INTO guild_members VALUES(1,1,4),(2,1,0),(3,1,1)")
            db.execute("INSERT INTO guild_skills VALUES(1,200,7),(1,201,7)")
            db.execute("UPDATE character_progress SET gold=100000 WHERE character_id=3")
        for i, p in enumerate((a, b, master)):
            selected = request(p, 4, bytes([0]))
            self.assertEqual(selected[0], 1)
            p.actor = struct.unpack_from('<H', selected, 9)[0]
            p.read_player_sync()
            self.assertEqual(until(p, 0, 139), bytes([(4, 0, 1)[i]]))
            self.assertIn(struct.pack('<IB', 201, 7), until(p, 0, 70))
            p.send(37, test_town_presence.position(474, 234, speed=0))
            until(p, 0, 24)
            until(p, 1, 70)
        for p in (a, b):
            self.assertEqual(request(p, 31, bytes([201])), bytes([0, 0x15]))
        entered = iter((a, b))
        group.player = lambda *args, **kwargs: next(entered)
        group.read = lambda peer, opcode, kind=0: until(peer, kind, opcode)
        users, masks = group.loading(2)
        group.ready(users, masks)
        self.assertEqual(request(master, 31, bytes([201]))[-3:], bytes([255, 201, 8]))
        self.assertIn(bytes([205, 201, 8]), until(a, 0, 19))
        self.assertIn(struct.pack('<IB', 201, 8), until(a, 0, 70))
        notice = details = False
        while not (notice and details):
            kind, op, body = b.receive()
            self.assertNotEqual((kind, op), (0, 19))
            if (kind, op) == (0, 70):
                self.assertIn(struct.pack('<IB', 201, 8), body)
                notice = True
            elif (kind, op) == (0, 2) and body[:5] == struct.pack('<BHH', 1, 1, a.actor):
                self.assertEqual(body[-8:-4], bytes([200, 7, 201, 8]))
                details = True
        info, room = group.first_map
        boss = tuple(info[4:6])
        steps = ([(0, 0)] if room[0] else []) + [(0, 1), (0, 2)] + ([boss] if boss[0] else [])
        previous = [0, 0]
        while True:
            rows = list(struct.iter_unpack('<HBHHBBBB', room[11:11 + 11 * room[10]]))
            for _, _, uid, *_ in rows:
                a.send(42, struct.pack('<HH25x', uid, a.actor))
                for p in users:
                    self.assertEqual(until(p, 0, 38)[:2], struct.pack('<H', uid))
                exp = [struct.unpack_from('<BII', until(p, 0, 37)) for p in users]
                self.assertEqual(exp[0][2], exp[1][2])
                base = exp[1][1] - previous[1]
                self.assertEqual(exp[0][1] - previous[0], base + base * 8 // 100)
                previous = [v[1] for v in exp]
            if tuple(room[:2]) == boss:
                break
            a.send(48, struct.pack('<BBII28x', *steps.pop(0), 400, 200))
            room = until(a, 0, 29)
            self.assertEqual(until(b, 0, 29), room)
            group.ready(users, masks)
        self.assertGreater(previous[0], previous[1])
        boss_uid = next(row[2] for row in rows if row[5] == 3)
        a.send(127, struct.pack('<HH', a.actor, boss_uid) + masks[0][4:])
        for p in users:
            until(p, 0, 31)
            until(p, 0, 221)
        a.send(49, struct.pack('<16xHH8x', 70, 70))
        total = []
        for i, p in enumerate(users):
            until(p, 0, 34)
            progress = struct.unpack_from('<I', until(p, 0, 37), 1)[0]
            reward = until(p, 0, 35)
            base, rank, party = struct.unpack_from('<III', reward, 1)
            channel = struct.unpack_from('<I', reward, 34)[0]
            self.assertGreater(party, 0)
            self.assertEqual(rank, base * 30 // 100)
            self.assertEqual(progress, previous[i] + base + rank + channel + (base * 8 // 100 if i == 0 else 0))
            total.append(progress)
        self.assertEqual(group.progress(), [(total[0], 0), (total[1], 0), (0, 0)])
        with closing(mysql_database.Session(database)) as db:
            self.assertGreater(db.execute("SELECT experience FROM guild_state").fetchone()[0], 0)
            self.assertFalse(db.execute("SELECT 1 FROM character_guild_run").fetchall())

    def test_power_profile_ui(self):
        """本人 M 第四页显示 243 的两个战点余额，204、205 图标和说明只读且可重复打开。"""
        from test_skill_info import checkpoint, pointer
        self.setup_master(True)
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("INSERT INTO character_power(character_id,points) VALUES(1,412)")
            db.execute("UPDATE guild_power SET power=2")
            db.execute("UPDATE guild_agit SET stage=3")
            db.execute("INSERT INTO guild_skills VALUES(1,200,2),(1,201,1)")
        key, wait = dict(type='key', key='M'), dict(type='wait_server')
        events = test_npc.ENTER + [key, dict(type='click', control='personal:page:3'), wait,
                                   pointer(128, 372), checkpoint('status'), dict(type='mouse', down=True),
                                   dict(type='mouse', down=False), pointer(158, 372), checkpoint('growth'),
                                   key, key, wait, checkpoint('again')]
        report = self.ui(events, 'power-profile')[0]
        for name in ('status', 'growth', 'again'):
            page = report['checkpoints'][name]
            states = dict(zip(page['control_names'], page['ui']['states']))
            self.assertTrue(states['personal:page:3']['tab_selected'])
            self.assertEqual([states[f'personal:power-value:{i}']['text']
                              for i in (21603,21604,21565,21566,21567,21568)],
                             ['412 pt', '6001 pt', 'Citris', '德洛斯势力', 'Lv 3', 'Lv 6'])
            self.assertEqual([k for k in states if k.startswith('personal:power:slot:')],
                             [f'personal:power:slot:{i}' for i in range(204,216)])
            if name != 'again':
                info = page['ui']['skill_info']
                self.assertEqual((info['skill'], info['level']), (200,2) if name == 'status' else (201,1))
        self.assertNotIn('ICON_PICK',[e['Play']['tag'] for e in report['audio']['commands'] if 'Play' in e])

    def statue_ranking(self):
        """原通知 196 的三个头像、外观和位置。地址是赫顿玛尔本图的有效落点。"""
        self.db=self.root/'characters.json'
        rows=bytearray([3])
        for i,name in enumerate(('装扮甲','装扮乙','装扮丙')):
            raw=name.encode('gbk')
            rows.extend(struct.pack('<I',len(raw))+raw+bytes([55+i,(0,4,5)[i],0]))
            rows.extend(struct.pack('<I6sI10I',6,b'Citris',1,*([0,0xffffffff]*5)))
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute("INSERT INTO character_area SELECT character_id,2,5,474,234,5 FROM characters")
            db.execute("INSERT INTO dungeon_permissions SELECT character_id,2,1 FROM characters")
            db.execute("UPDATE characters SET level=20")
            db.execute("DELETE FROM power_war_ranking WHERE channel=1")
            db.execute("INSERT INTO power_war_ranking(channel,winner,first_id,second_id,third_id,appearance)"
                       " VALUES(1,1,1,2,3,?)",(bytes(rows),))
        return bytes(rows)

    def test_statue_message(self):
        """申请、发言各检查名次和本人身份，再核对同频道接收、重登及下期旧申请失效。"""
        from test_pvp import request, until
        from test_characters import FIXTURE_PASSWORD, wire_string
        import secrets
        p=self.seed([])
        account='g'+secrets.token_hex(5)
        body=bytes(2)+wire_string(account)+wire_string(FIXTURE_PASSWORD)
        with closing(self.peer(False)) as init:
            init.send(0)
            self.assertEqual(request(init,0xffff,body),b'\1')
        q=self.peer(False)
        q.send(0)
        self.assertEqual(request(q,1,body)[0],1)
        q.roster()
        self.assertEqual(q.create('装扮乙')[0],b'\1')
        ranking=self.statue_ranking()

        def enter(peer):
            """入场先接收上期胜方和雕像资料，追加留言紧跟 196。"""
            self.assertEqual(request(peer,4,bytes([0]))[0],1)
            peer.read_player_sync()
            peer.send(37,test_town_presence.position(474,234,speed=0))
            self.assertEqual(until(peer,0,202),b'\1')
            self.assertEqual(until(peer,0,196),ranking)

        def write(text,name='装扮甲'):
            """5386E0 按名次、留言、姓名的次序发送。"""
            return b'\1'+wire_string(text)+wire_string(name)

        enter(p)
        enter(q)
        self.assertEqual(request(p,233,b'\1'),bytes([0,3,1]))
        for peer in (p,q):
            for gate,area,x,y in (((474,325),2,867,186),((575,356),0,338,171)):
                peer.send(37,test_town_presence.position(*gate))
                self.assertEqual(request(peer,38,struct.pack('<BBHHB',2,area,x,y,5)),bytes(2))
                until(peer,0,24)
        self.assertEqual(request(q,233,b'\1'),bytes([0,3,1]))
        self.assertEqual(request(p,233,b'\1'),bytes([1,1]))
        self.assertEqual(request(q,232,write('冒用')),bytes([0,3]))
        self.assertEqual(request(p,232,write('错名','装扮乙')),bytes([0,3]))
        for text in ('','x'*41):
            self.assertEqual(request(p,232,write(text)),bytes([0,1]))
        for text in ('x'*40,'下次再战'):
            message=write(text)
            self.assertEqual(request(p,232,message),bytes([1,1]))
            self.assertEqual(until(q,0,206),bytes([1,1])+message)
        pending=request(p,233,b'\1')
        self.assertEqual(pending,bytes([1,1]))
        with closing(mysql_database.Session(self.db)) as db,db:
            self.assertEqual(db.execute('SELECT message FROM power_war_messages').fetchall(),[('下次再战',)])
            db.execute('UPDATE power_war_ranking SET first_id=2 WHERE channel=1')
        self.assertEqual(request(p,232,write('失效')),bytes([0,3]))
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute('UPDATE power_war_ranking SET first_id=1 WHERE channel=1')
        p.close()
        p=self.peer()
        p.roster()
        enter(p)
        self.assertEqual(until(p,0,206),bytes([0,1])+message)


    def test_statue_ui(self):
        """宽屏实际进入赫顿玛尔，验证前三名、名次留言和 181 模态窗。"""
        from test_town_presence import enter_street, walk
        from test_skill_info import checkpoint
        from pathlib import Path
        import os
        self.seed([]).close()
        self.statue_ranking()

        def capture(name):
            """可选保存原生宽屏像素，默认只记与画面同步的控件状态。"""
            event = checkpoint(name)
            if folder := os.environ.get("DNF_GUILD_FRAMES"):
                event['screenshot'] = str(Path(folder) / (name+'.png'))
            return event

        def hit(control):
            """通过实际 UI 控件发送点击事件。"""
            return dict(type='click', control=control)

        tick, wait = dict(type='tick', milliseconds=6000), dict(type='wait_server')
        enter = dict(type='key', key='Enter')
        events = test_npc.ENTER + enter_street() + walk('Down',550) + walk('Left',1300) + walk('Down',640)
        events += [tick] + walk('Down',650) + walk('Right',7850) + [capture('statues')]
        events += test_npc.click(260,185) + [checkpoint('other'), enter]
        events += test_npc.click(380,185) + [wait,capture('editor'),hit('event-message:cancel'),checkpoint('cancelled')]
        events += test_npc.click(380,185) + [wait,hit('event-message:save'),checkpoint('empty'),enter]
        events += [dict(type='text', text='失效'),checkpoint('typed'),hit('event-message:save'),wait,
                   dict(type='tick', milliseconds=200),wait,capture('posted')]
        report = self.ui(events, 'statue-post')[0]
        pages = report['checkpoints']

        def texts(page):
            """取同一帧上的所有词条，不依赖控件在列表中的位置。"""
            return {k:z['text'] for k,z in zip(page['control_names'], page['ui']['states']) if z.get('text')}

        base = texts(pages['statues'])
        for i,name in enumerate(('装扮甲','装扮乙','装扮丙'),1):
            self.assertEqual(base[f'power-statue:{i}-name'],name)
            self.assertEqual(base[f'power-statue:{i}:guild'],'[Citris]')
            self.assertIn(name,base[f'power-statue:{i}:message'])
            self.assertIn(f'power-statue:{i}:banner',pages['statues']['control_names'])
        self.assertIn('[装扮乙]',pages['other']['flow']['modal']['message'])
        self.assertIn('event-message',pages['editor']['control_names'])
        self.assertNotIn('event-message',pages['cancelled']['control_names'])
        self.assertEqual(pages['empty']['flow']['modal']['message'],'请输入留言')
        self.assertIn('4/40',texts(pages['typed'])['event-message:count'])
        self.assertNotIn('event-message',pages['posted']['control_names'])
        self.assertEqual(texts(pages['posted'])['power-statue:1:message'],'失效')
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT channel,place,message FROM power_war_messages").fetchall(),
                             [(1,1,'失效')])
