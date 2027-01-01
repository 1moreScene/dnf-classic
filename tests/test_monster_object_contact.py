"""在同版私有 x86 映像执行普通物件命中、手动指令及奥德萨门区检查。"""
import re
import struct
import unittest
from functools import cache

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_passive_action import PassiveActionMachine
from reference_object_compiler import ActionCompiler
from reference_ani import parse
from test_bead_room import Machine, case, tile
from test_ridge_snowball import install_groups
from audit_death_actions import registry, relative
from town_area_resources import Archive, ROOT, load_sources


class MonsterObjectContact(unittest.TestCase):
    """比较脚本编译结果、控制权、原参数与独立碰撞查询，不启动图形客户端。"""

    @classmethod
    def setUpClass(cls):
        """仅从 Citris-60 归档取脚本，使用原始大小写规则解析相对路径。"""
        cls.pvf = Archive.open(load_sources()['client'] / 'Script.pvf')
        cls.paths = registry(cls.pvf, 'passiveobject')

    def lines(self, path):
        """返回同版 PVF 实际词条，保留原动作顺序。"""
        return self.pvf.read(path).decode('cp949').splitlines()

    def test_factory_inventory(self):
        """从 MOB 和 OBJ 直接引用的脚本筛查候选，再由原工厂逐号确认普通类。"""
        @cache
        def script(path):
            """仅取本版存在的正文，缺失的 ACT 路径不补推。"""
            if path not in self.pvf.by_path:
                return ''
            return self.pvf.read(path).decode('cp949', errors='replace').replace('\r', '')

        def actions(path):
            """按文件相对路径展开基本、额外和末动作。"""
            for name in re.findall(r'`([^`\n]+\.act)`', script(path), re.I):
                yield script(relative(path, name))

        direct = {int(n) for path in registry(self.pvf, 'monster').values() for act in actions(path)
                  for n in re.findall(r'\[CREATE PASSIVEOBJECT\]\n\[INDEX\]\n(\d+)', act, re.I)}
        hit, append, piercing = set(), set(), set()
        for number, path in self.paths.items():
            for act in actions(path):
                if '[ON ATTACKSUCCESS]' in act:
                    hit.add(number)
                if '[APPEND HIT]' in act:
                    append.add(number)
            obj = script(path)
            if (number in direct and '[attack info]' in obj
                    and re.search(r'\[piercing power\]\n\d{1,2}\n', obj)):
                piercing.add(number)
        allocations = {n: PassiveActionMachine().factory(n) for n in hit | append | piercing}
        generic = {n for n, pc in allocations.items() if pc == 0x610BEA}
        self.assertEqual((len(hit), len(append), len(piercing)), (58, 8, 52))
        self.assertFalse((hit | append) - generic)
        self.assertEqual(piercing - generic, {1028, 8172, 30262, 30265, 30401})
        self.assertEqual((len(generic), len(generic & direct)), (102, 80))

    def test_brick(self):
        """8001 在 Z=89 时只由控制席交付命中事件及销毁请求。"""
        for index in [8001, 8002, 8171, 8409, 8493]:
            self.assertEqual(PassiveActionMachine().factory(index), 0x610BEA)
        path = self.paths[8001]
        obj = self.lines(path)
        act = self.lines(relative(path, obj[obj.index('[basic action]') + 1].strip('`')))
        words = act[act.index('[TRIGGER]'):]
        groups = ActionCompiler().compile(*(int(w) if w.lstrip('-').isdigit() else w for w in words))
        for controller in [False, True]:
            m = PassiveActionMachine()
            install_groups(m, groups)
            m.write(0x10DC134, int(controller))
            m.write(m.obj + 0x158, 1)
            m.stub(0xC5BA03, 0, result=m.obj)
            m.stub(m.read(0xD4CB04 + 0x94), 1, 1, result=89)
            m.stub(0x4ABA40, 1, 1)
            m.call(0xAE5820, m.action, m.obj, 0, 0)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
            self.assertEqual(m.read(m.action + 0x84), m.obj if controller else 0)
            self.assertEqual(m.packet, [0x33, 1, 0xF001, 7, 0, 0, 1, 0, 1, 0xF001, 7] if controller else [])
            self.assertEqual([a for pc, _, a in m.log if pc == 0x4ABA40], [[0]] if controller else [])

    def test_action_entry(self):
        """只有正电起手有普通攻击框。下一 ACT 的 +80、+84 不能沿用这次接触。"""
        for index, expected in [(8223, True), (8224, False)]:
            path = self.paths[index]
            obj = self.lines(path)
            for slot in ('[basic action]', '[etc action]'):
                offset = obj.index(slot) + (1 if slot == '[basic action]' else 2)
                action = relative(path, obj[offset].strip('`'))
                act = self.lines(action)
                ani = relative(action, act[act.index('[BASE ANI]') + 1].strip('`'))
                frames = parse(self.pvf.read(ani))['frames']
                boxes = [b['value']['value'] for frame in frames for b in frame['boxes']
                         if b['tag'] == '[ATTACK BOX]']
                self.assertEqual(boxes, [[-2, -1, -2, 4, 2, 4]] * 3
                                 if expected and slot == '[basic action]' else [])
        m = PassiveActionMachine()
        m.write(m.action + 0x80, m.obj, m.obj)
        m.cpu.reg_write(UC_X86_REG_ESI, m.action)
        m.cpu.reg_write(UC_X86_REG_ECX, m.action)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.run(0xAE6C33, 0xAE6C53)
        self.assertEqual((m.read(m.action + 0x80), m.read(m.action + 0x84)), (0, 0))

    def test_append_hit(self):
        """AF771A 编译原参数，AEF7E1 消费受体向量。隔离 RTTI、坐标和 4FAF50 之后的效果。"""
        for index in [8214, 8223, 8224, 8238, 8239, 8242, 8243, 8498]:
            path = self.paths[index]
            self.assertEqual(PassiveActionMachine().factory(index), 0x610BEA)
            actions = [self.lines(relative(path, n.strip('`'))) for n in self.lines(path)
                       if n.lower().endswith('.act`')]
            act = next(s for s in actions if '[APPEND HIT]' in s)
            start = act.index('[APPEND HIT]')
            x, y, z = map(int, act[start + 1:start + 4])
            [(tag, [(opcode, *args)])] = ActionCompiler().compile(
                '[BEHAVIOR]', act[start], x, y, z, '[/BEHAVIOR]')
            self.assertEqual((tag, opcode), (0x60, 0x1B))
            for right in [False, True]:
                for control in [False, True]:
                    with self.subTest(index=index, right=right, control=control):
                        m = PassiveActionMachine()
                        source, target = m.obj, m.obj + 0x18000
                        proc = m.obj + 0x16000
                        params, items, array = proc + 0x100, proc + 0x200, proc + 0x300
                        m.write(proc, opcode)
                        m.write(proc + 0x28, params, params + 4 * len(args))
                        m.write(params, *args)
                        m.write(items + 4, array, array + 4)
                        m.write(array, target)
                        m.write(0x10DC134, int(control))
                        m.write(source + 0x158, 1)
                        bp = m.stack
                        m.write(bp - 0x24, m.action)
                        m.write(bp + 0xC, items)
                        for reg, value in [(UC_X86_REG_EAX, opcode), (UC_X86_REG_EBP, bp),
                                           (UC_X86_REG_ESP, bp - 0x700), (UC_X86_REG_EBX, 0),
                                           (UC_X86_REG_EDI, m.action), (UC_X86_REG_ESI, proc)]:
                            m.cpu.reg_write(reg, value)
                        m.stub(0xC5BA03, 0, 5, result={source: source, target: target})
                        for slot, value in [(0xCC, int(right)), (0x98, 400), (0x9C, 300), (0xA0, 60)]:
                            m.stub(m.read(0xD4CB04 + slot), 0, result=value)
                        m.stub(0x46FF80, 3, 3)
                        m.stub(0x4FAF50, 0, 5)
                        m.run(0xAEF7E1, 0xAEF918 if control else 0xAF2DC9)
                        calls = [(pc, data) for pc, _, data in m.log if pc in (0x46FF80, 0x4FAF50)]
                        self.assertEqual(calls, [
                            (0x46FF80, [400 + (x if right else -x), 300 + y, 60 + z]),
                            (0x4FAF50, [source, target, bp - 0x530, 1, 1]),
                        ] if control else [])

    def test_red_rock_contact(self):
        """原工厂和 +268 消费碰撞粒子，进入 4AA6D0 后仅控制席按真实贯穿值请求销毁。"""
        for index in [30065, 30321, 40007]:
            obj = self.lines(self.paths[index])
            power = int(obj[obj.index('[piercing power]') + 1])
            self.assertEqual(power, 0)
            for controller in [False, True]:
                m = PassiveActionMachine()
                # 隔离模板查询、分配、基类和贴图粒子载入，保留 5F07B0 对虚表的实际写入。
                for pc, pop, value in [(0x439EA0, 1, 1), (0x401E80, 0, m.obj),
                                       (0x49C040, 2, m.obj), (0x6BBB20, 1, 0)]:
                    m.stub(pc, pop, result=value)
                self.assertEqual(m.call(0x610710, 0, index, 0), m.obj)
                table = m.read(m.obj)
                self.assertEqual(table, 0xD564B4)
                self.assertEqual([m.read(table + off) for off in (0x248, 0x24C, 0x268, 0x170)],
                                 [0x4FED50, 0x4FB7F0, 0x6BBA40, 0x4ABA40])
                m.write(0x10DC134, int(controller))
                m.write(m.obj + 0x158, 1)
                m.write(m.obj + 0x530, power)
                m.stub(0x4F9350, 3, 3)
                m.stub(0x4A9E90, 0)
                m.stub(0x4ABA40, 1, 1)
                # 只记录粒子提交和普通命中入口，保留 +880 的原始消费顺序与控制检查。
                particle = m.obj + 0x50000
                m.write(m.obj + 0x880, particle)
                m.write(particle, particle + 0x200)
                for off, count in [(0xC, 1), (0x28, 3), (0x5C, 1)]:
                    address = m.stop + 0x200 + off
                    m.write(particle + 0x200 + off, address)
                    m.stub(address, count, count)
                m.stub(m.read(table + 0x94), 1, result=100)
                m.stub(0x520160, 5, 5)
                for stuck in [0, 1]:
                    m.log.clear()
                    m.write(m.stack, m.stop, m.obj + 0x20000, m.obj + 0x30000, stuck)
                    m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                    m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
                    m.run(m.read(table + 0x268), 0x4AA764)
                    calls = [pc for pc, _, _ in m.log if pc in (0x520160, 0x4F9350, 0x4ABA40)]
                    self.assertEqual(calls, ([0x520160] if not stuck else []) + [0x4F9350]
                                     + ([0x4ABA40] if controller else []))
                    self.assertEqual(m.read(m.obj + 0x880), 0)
                    self.assertEqual([a for pc, _, a in m.log if pc == 0x4ABA40],
                                     [[0]] if controller else [])

    def test_chandelier_passage(self):
        """原 610710 构造六种吊灯，比较 OBJ 装入后和派生类初始化后的投射物通行结果。"""
        path = registry(self.pvf, 'map')[4605]
        lines = self.lines(path)
        tiles = [tile(self.pvf, relative(path, n.strip('`')))
                 for n in lines[lines.index('[tile]') + 1:lines.index('[/tile]')]]
        row = lines.index('[passive object]') + 1
        lamp, x, y, z = map(int, lines[row:row + 4])
        self.assertEqual((lamp, x, y, z), (268, 640, 270, 160))
        m = Machine()
        m.prepare()
        # 原 OBJ 模板复制由 install 中的 4AC84F 执行。隔离存在性查询、分配、基类其余构造和挂动画。
        m.cpu.mem_write(0x439EA0, bytes.fromhex('b801000000 c3'))
        m.cpu.mem_write(0x401E80, b'\xb8' + struct.pack('<I', m.member) + b'\xc3')
        m.cpu.mem_write(0x49C040, bytes.fromhex('c20800'))
        m.cpu.mem_write(0x4A8C30, bytes.fromhex('c22800'))
        for index, vtable in [(268, 0xD9FAA4), (891, 0xD9FAA4), (890, 0xD9FE3C),
                               (8566, 0xDA056C), (8567, 0xDA056C), (8573, 0xDA056C)]:
            obj = self.lines(self.paths[index])
            width, depth = map(int, obj[obj.index('[width]') + 1:obj.index('[width]') + 3])
            declared = obj[obj.index('[pass type]') + 1].strip('`')
            self.assertEqual((width, depth, declared), (58, 20, '[do not pass]'))
            for shot, table, height in [(30065, 0xD564B4, 50), (30079, 0xD4CB04, 60)]:
                attack = self.lines(self.paths[shot])
                pos = [x - 20, y, height]
                sample = case(pos, 1, 1, 0, tiles=tiles)
                sample['floating_height'] = int(attack[attack.index('[floating height]') + 1])
                sample['obstacles'] = [dict(width=width, depth=depth, position=[x, y, z],
                                            team=200, pass_type=declared)]
                m.install(sample)
                m.write_i(m.owner, table)
                pc = m.read_i(table + 0xB8)
                self.assertEqual(pc, 0x4F81E0)
                args = (pc, m.owner, *pos[:2], m.stack + 0x100)
                self.assertEqual(m.read_i(m.member + 0x524), 2)
                self.assertFalse(m.invoke(*args))
                for field, offset in [(0xC8, 0x1000), (0xEC, 0x1200), (0xF4, 0x1400)]:
                    m.write_i(m.member + field, m.member + offset)
                m.invoke(0x610710, 0, index, 0)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), m.member)
                self.assertEqual(m.read_i(m.member), vtable)
                self.assertEqual(m.read_i(m.member + 0x524), 0)
                # 保留固定物件的同一份位置存储。只有 268 实际放在本行，其余编号只替换派生类。
                m.write_i(vtable + 0x94, m.actor_code)
                self.assertTrue(m.invoke(*args), (index, shot))

    def test_ladder_tiles(self):
        """11107 在第二个迷宫左侧为无 TIL 的墙，区分原版 +539 缺省与项目补充的出界回收。"""
        path = registry(self.pvf, 'map')[11107]
        lines = self.lines(path)
        tiles = [tile(self.pvf, relative(path, n.strip('`')))
                 for n in lines[lines.index('[tile]') + 1:lines.index('[/tile]')]]
        g = lines.index('[pathgate pos]') + 1
        sample = case([573, 216, 89], 3, 1, 0, tiles=tiles)
        sample['floating_height'] = 10
        m = Machine()
        m.prepare()
        m.write_i(m.owner, 0xD4CB04)
        self.assertEqual(m.read_i(0xD4CB04 + 0xB8), 0x4F81E0)
        m.install(sample)
        self.install_gates(m, lines, g, [5512, 5513, 5516])
        for bounded in [False, True]:
            m.write_i(m.owner + 0x539, int(bounded))
            for x in [-45001, -20, -1, 0, 16, 573, 850, 885]:
                self.assertEqual(m.invoke(0x4F81E0, m.owner, x & 0xFFFFFFFF, 216, m.stack + 0x100),
                                 x < 850 and (x >= 0 or not bounded), (x, bounded))

    def install_gates(self, m, lines, g, numbers, archive=None):
        """按 MAP 门坐标、原 OBJ 内的偏移及 TIL 运行 6223F0。"""
        for i, index in enumerate(numbers):
            gate = self.paths[index]
            obj = self.lines(gate)
            names = obj[obj.index('[string data]') + 1:obj.index('[/string data]')]
            values = list(map(int, obj[obj.index('[int data]') + 1:obj.index('[/int data]')]))
            for j, name in enumerate(names):
                if not name.lower().endswith('.til`'):
                    continue
                x, y = map(int, lines[g + i * 2:g + i * 2 + 2])
                ox, oy = values[2 * j:2 * j + 2]
                m.tiles(m.declaration + 0x80, [tile(archive or self.pvf, relative(gate, name.strip('`')))])
                m.write_i(m.member + 0x890, m.read_i(m.declaration + 0x84))
                m.write_i(m.member + 0x894, ox)
                m.write_i(m.member + 0x898, oy)
                m.write_i(m.member, m.actor_table)
                m.cpu.mem_write(m.member + 0x300, struct.pack('<iii', x, y, 0))
                m.invoke(0x6223F0, m.member, m.map, i, count=500000)

    def test_goblin_target(self):
        """三类上行箭只查询 61407 的目标，触发器分开保存和读取槽 10。"""
        for number in [8478, 8481, 8480]:
            path = self.paths[number]
            obj = self.lines(path)
            act = relative(path, obj[obj.index('[basic action]') + 1].strip('`'))
            rows = self.lines(act)
            ani = relative(act, rows[rows.index('[BASE ANI]') + 1].strip('`'))
            frames = parse(self.pvf.read(ani))['frames']
            self.assertEqual(len(frames), 3)
            self.assertFalse(any(frame['boxes'] for frame in frames))
            end = rows.index('[/TRIGGER]', rows.index('[/TRIGGER]') + 1)
            terms = rows[rows.index('[TRIGGER]'):end + 1]
            groups = ActionCompiler().compile(*(int(v) if v.isdigit() else v for v in terms))
            self.assertEqual(groups, [
                (80, [(1, 0, 0), (25, 10), (26,), (21, 61407), (26,), (48, 1, 10)]),
                (80, [(25, 0), (0, 7, 0, 10, 0, 0)]),
            ])

    def test_goblin_arrow_path(self):
        """地图 16104 的 281 已覆盖第一条测试箭的路径。另一路避开它验证下行攻击。"""
        path = registry(self.pvf, 'map')[16104]
        rows = self.lines(path)
        tiles = [tile(self.pvf, relative(path, n.strip('`')))
                 for n in rows[rows.index('[tile]') + 1:rows.index('[/tile]')]]
        objects = rows[rows.index('[passive object]') + 1:rows.index('[/passive object]')]
        placements = [list(map(int, objects[i:i+4])) for i in range(0, len(objects), 4)]
        self.assertIn([281, 1075, 241, 0], placements)
        obj = self.lines(self.paths[281])
        width, depth = map(int, obj[obj.index('[width]') + 1:obj.index('[width]') + 3])
        sample = case([950, 246, 400], 1, 1, 100, tiles=tiles)
        sample['floating_height'] = 1
        sample['obstacles'] = [dict(width=width, depth=depth, position=[1075, 241, 0],
                                    team=200, pass_type=obj[obj.index('[pass type]') + 1].strip('`'))]
        m = Machine()
        m.prepare()
        m.install(sample)
        m.write_i(m.owner, 0xD4CB04)
        for x in [600, 650, 700, 950, 1003, 1004, 1011, 1050]:
            self.assertEqual(m.invoke(0x4F81E0, m.owner, x, 246, m.stack + 0x100), x < 1004)

    def test_summon_rx78(self):
        """8581 的错拼吞掉后续行为，却不取消同一行为已提交的 8561 和 61136。"""
        path = self.paths[8581]
        obj = self.lines(path)
        act = relative(path, obj[obj.index('[basic action]') + 1].strip('`'))
        rows = self.lines(act)
        terms = rows[rows.index('[TRIGGER]'):]
        self.assertIn('[/SUMMON MONSETER]', terms)
        self.assertEqual(terms[terms.index('[PARTICLE FILENAME]') + 1], '``')
        original = ActionCompiler()
        # 89A4B0 在这里读空文件名，省略文件查询，后续 LEVEL 起仍交原版扫描。
        original.stub(0x89A4B0, 1, 0, result=0)
        groups = original.compile(*(int(v) if v.isdigit() else v for v in terms if v != '``'))
        self.assertEqual(groups, [
            (80, [(25, 0), (26,), (5, 4, 0), (26,), (0, 6, 0, 0), (0, 6, 0, 1)]),
            (96, [(0, 0, 8561, 0, 0, 0, 0, 0, 0, 0, 1),
                  (1, 0, 61136, 0, 60, 0, 0, 0, 0, 0, 0, 0, 0)]),
        ])

    def test_mortar(self):
        """8399 把销毁写成 DISTROY。原编译器保留前面的 8400 创建，未生成销毁指令。"""
        path = self.paths[8399]
        obj = self.lines(path)
        rows = self.lines(relative(path, obj[obj.index('[basic action]') + 1].strip('`')))
        terms = rows[rows.index('[TRIGGER]'):]
        self.assertEqual(terms[-2:], ['[DISTROY]', '[BEHAVIOR]'])
        self.assertEqual(terms[terms.index('[PARTICLE FILENAME]') + 1], '``')
        compiler = ActionCompiler()
        compiler.stub(0x89A4B0, 1, 0, result=0)
        self.assertEqual(compiler.compile(*(int(v) if v.isdigit() else v for v in terms if v != '``')), [
            (80, [(25, 0), (26,), (5, 4, 1), (26,), (0, 6, 0, 0)]),
            (96, [(0, 0, 8400, 0, 0, 0, 0, 0, 0, 0, 0)]),
            (96, []),
        ])

    def test_incoming(self):
        """杰夫的支援兵在 16303 图外向左发射。4F81E0 仍按原门区、实际足迹与 +539 判定。"""
        path = registry(self.pvf, 'map')[16303]
        lines = self.lines(path)

        def layer(tag):
            """分别读取原基本和扩展图块。"""
            return [tile(self.pvf, relative(path, n.strip('`')))
                    for n in lines[lines.index('[' + tag + ']') + 1:lines.index('[/' + tag + ']')]]

        sample = case([2050, 235, 72], 1, 1, 100, tiles=layer('tile'), extended=layer('extended tile'))
        sample['floating_height'] = 0
        m = Machine()
        m.prepare()
        m.write_i(m.owner, 0xD4CB04)
        m.install(sample)
        self.install_gates(m, lines, lines.index('[pathgate pos]') + 1, [5510, 5513])
        for bounded in [False, True]:
            m.write_i(m.owner + 0x539, int(bounded))
            # 右门左上格实际阻挡，子弹所在各行通行。不能因为原点出图就跳过门区。
            self.assertFalse(m.invoke(0x4F81E0, m.owner, 1520, 215, m.stack + 0x100))
            for y in [235, 275, 315, 355, 415, 455]:
                for x in [2150, 2050, 1950, 1800, 1650, 1570, 1568, 1567, 1562, 1555, 1530, 1470, 1410, 1300, 1000]:
                    self.assertEqual(m.invoke(0x4F81E0, m.owner, x, y, m.stack + 0x100),
                                     x < 1568 or not bounded, (x, y, bounded))

        # 只更换项目宽屏 TIL，沿用同一个原版消费者。右侧新增一列阻挡覆盖六条入射线。
        m.install(sample)
        self.install_gates(m, lines, lines.index('[pathgate pos]') + 1, [5510, 5513],
                           Archive.open(ROOT / 'dnf-client/Script.pvf'))
        m.write_i(m.owner + 0x539, 0)
        for y in [235, 275, 315, 355, 415, 455]:
            self.assertFalse(m.invoke(0x4F81E0, m.owner, 1562, y, m.stack + 0x100))
            self.assertTrue(m.invoke(0x4F81E0, m.owner, 1530, y, m.stack + 0x100))


if __name__ == '__main__':
    unittest.main()
