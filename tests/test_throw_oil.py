"""在 Citris-60 私有映像核对五档燃烧瓶、普通油迹、火属性判定和 15h 创建者。"""
import hashlib
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESI, UC_X86_REG_ESP

from reference_passive_action import PassiveActionMachine
from reference_ani import parse
from reference_pvf import Archive, CITRIS_SHA256
from audit_death_actions import relative
from item_script_research import registry
from version_manifest import load_sources

LEVELS = ((50, 5), (418, 7), (607, 9), (825, 12), (1072, 14))


def integers(script):
    """按原顺序读取物件或投掷物品的整数槽。"""
    return list(map(int, script.split(b'[int data]')[1].split(b'[/int data]')[0].split()))


def linked(script, tag):
    """取 OBJ、STK 或 ATK 对应标签下第一条反引号字符串。"""
    return script.split(tag)[1].split(b'`')[1].decode('ascii').lower()


class ThrowOil(unittest.TestCase):
    """用原工厂和原虚函数执行投掷链，隔离基类资源加载、场景、随机源和网络接口。"""

    @classmethod
    def setUpClass(cls):
        """限定原版 PVF。PassiveActionMachine 构造时另行检查 raw-exe/DNF.exe 的摘要。"""
        cls.pvf = Archive.open(load_sources()['client'] / 'Script.pvf')
        assert hashlib.sha256(cls.pvf.data).hexdigest() == CITRIS_SHA256
        cls.objects = {r['id']: r['path'] for r in registry(cls.pvf, 'passiveobject/passiveobject.lst')}
        cls.items = {r['id']: r['path'] for r in registry(cls.pvf, 'stackable/stackable.lst')}

    def object_machine(self, index):
        """保留 610710 的分派和派生构造，在 49C040 的边界提供原 OBJ 的整数表。"""
        m = PassiveActionMachine()
        data = integers(self.pvf.read(self.objects[index]))
        m.write(m.obj + 0x208, m.slots, m.slots + len(data) * 4)
        m.write(m.slots, *data)
        m.write(m.obj + 0x1D8, index)
        m.write(m.obj + 0x89C, 0x2030000)
        m.stub(0x401E80, 0, 1, result={0x884: m.obj, 0x8A0: m.obj, 0x170: 0x2020000})
        m.stub(0x49C040, 2, 2, receiver=True)
        self.assertEqual(m.call(0x610710, 0, index, 0), m.obj)
        self.assertIn((0x49C040, m.obj, [index, 0]), m.log)
        return m

    def test_scripts(self):
        """投掷物的攻击定义与攻击框分别核对。油迹的受击框和可见动画使用不同文件。"""
        for i, item in enumerate((6005, 6037, 6038, 6039, 6040)):
            stk = self.pvf.read(self.items[item])
            self.assertEqual(integers(stk), [50700 + i, 0, 0, 450, 0, 100])
            ptl = self.pvf.read(linked(stk, b'[string data]'))
            self.assertRegex(ptl, rb'\[gravity\]\s*700')
            self.assertRegex(ptl, rb'\[landing type\]\s*`\[vanish\]`')
            path = self.objects[50700 + i]
            flask = self.pvf.read(path)
            self.assertEqual(integers(flask), [50750 + i, 0])
            ani = parse(self.pvf.read(relative(path, linked(flask, b'[basic motion]'))))
            self.assertEqual([b['tag'] for f in ani['frames'] for b in f['boxes']], ['[DAMAGE BOX]'] * 2)
            pieces = self.pvf.read(relative(path, linked(flask, b'[destroy particle]')))
            self.assertRegex(pieces, rb'\[maximum create number\]\s*8')
            oil_path = self.objects[50750 + i]
            oil = self.pvf.read(oil_path)
            dummy = parse(self.pvf.read(relative(oil_path, linked(oil, b'[basic motion]'))))
            self.assertEqual(dummy['frames'][0]['boxes'][0]['value']['value'], [-41, -17, -25, 104, 35, 46])
            visible = parse(self.pvf.read(relative(oil_path, linked(oil, b'[string data]'))))
            self.assertEqual(visible['image_paths'][0]['text'], 'Item/ThrowItem/BlackOil.img')
            self.assertEqual(sum(p['value']['value'] for f in visible['frames']
                                 for p in f['parameters'] if p['tag'] == '[DELAY]'), 11480)
            bomb = self.objects[50200 + i]
            atk = self.pvf.read(relative(bomb, linked(self.pvf.read(bomb), b'[attack info]')))
            self.assertRegex(atk, rb'\[elemental property\]\s*`\[fire element\]`')

    def test_field_scripts(self):
        """点火后的三种伤害均有实际攻击框。地火的 [burn] 与爆炸的 [blow] 分开交付。"""
        for index, kind, box in ((40002, '[blow]', [-65, -40, -50, 130, 80, 100]),
                                 (40003, '[burn]', [-16, -10, 0, 32, 20, 28]),
                                 (40006, '[burn]', [-28, -17, 0, 56, 34, 49])):
            path = self.objects[index]
            obj = self.pvf.read(path)
            ani = parse(self.pvf.read(relative(path, linked(obj, b'[basic motion]'))))
            self.assertEqual([b['value']['value'] for f in ani['frames']
                              for b in f['boxes'] if b['tag'] == '[ATTACK BOX]'], [box])
            atk = self.pvf.read(relative(path, linked(obj, b'[attack info]')))
            self.assertEqual(linked(atk, b'[hit info]'), kind)
            self.assertEqual(linked(atk, b'[elemental property]'), '[fire element]')
            self.assertRegex(atk, rb'\[attack enemy\]\s*1')
            if kind == '[burn]':
                self.assertRegex(atk, rb'\[attack friend\]\s*1')

    def test_flask_removal(self):
        """4AAEF2 读运动结果，6B7000 只在自己注销且拥有控制权时以投放者身份铺油。"""
        cases = [(i, 1, 0) for i in range(len(LEVELS))] + [(0, 1, 1), (0, 0, 0)]
        for i, control, flying in cases:
            m = self.object_machine(50700 + i)
            obj, vt, creator, motion = m.obj, m.read(m.obj), 0x2030000, 0x2040000
            self.assertEqual((vt, m.read(vt + 0x168)), (0xD559EC, 0x6B7000))
            self.assertEqual((m.read(obj + 0x87C), m.read(obj + 0x880)), (50750 + i, 0))
            m.write(obj + 0x528, creator)
            m.write(obj + 0xC8, motion)
            m.write(motion + 0x78, motion + 0x100)
            m.write(motion + 0x100, motion + 0x200)
            m.write(motion + 0x234, m.stop + 0x900)
            m.stub(m.stop + 0x900, 0, result=flying)
            m.stub(0x4A8E70, 0, result=control)
            m.stub(0x4ADA00, 1)
            destroy = m.read(vt + 0x170)
            m.stub(destroy, 1, 1)
            m.stub(0x4FA3A0, 0, 12)
            for slot, value in ((0x98, 320), (0x9C, 215), (0xA0, 0xFFFFFFF9), (0xCC, i % 2)):
                m.stub(m.read(vt + slot), 0, result=value)
            m.cpu.reg_write(UC_X86_REG_ESI, obj)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.run(0x4AAED8, 0x4AAF05)
            self.assertEqual((destroy, obj, [0]) in m.log, bool(control and not flying))
            m.call(m.read(vt + 0x168), obj, creator + 4)
            self.assertFalse(any(pc == 0x4FA3A0 for pc, _, _ in m.log))
            if not flying:
                m.call(m.read(vt + 0x168), obj, obj)
            self.assertEqual([args for pc, _, args in m.log if pc == 0x4FA3A0],
                             [[creator, 50750 + i, 0, 320, 215, 0, i % 2, 0, 0, 0, 0, 0]]
                             if control and not flying else [])

    def oil(self, index):
        """执行首次更新，保留 6B83E0 的 201 队伍写入和 4AA360 的 +528 清空。"""
        m = self.object_machine(index)
        obj, vt = m.obj, m.read(m.obj)
        self.assertEqual(vt, 0xDA140C)
        self.assertEqual(m.read(vt + 0x390), 0x6B83E0)
        self.assertEqual(m.read(obj + 0x89C), 0)
        m.write(obj + 0x528, 0x2030000)
        m.write(obj + 0x47C, 72)
        m.stub(0x4AAE90, 0)
        m.stub(0xB30C10, 0)
        m.stub(0xADE330, 4, 4, receiver=True)
        m.stub(m.read(vt + 0x170), 1, 1)
        m.call(m.read(vt + 0x194), obj)
        self.assertEqual([m.read(obj + slot) for slot in (0x47C, 0x528, 0x898, 0x89C)],
                         [201, 0, 0xFFFFFFFF, 0])
        self.assertEqual(m.read(obj + 0x880), 0x2020000)
        return m

    def test_visible_animation(self):
        """原 +190 独立推进、绘制 +880。+194 只在显示动画结束且未注销时请求删除。"""
        m = self.oil(50750)
        obj, vt, clip = m.obj, m.read(m.obj), m.read(m.obj + 0x880)
        m.stub(0xADABE0, 0)
        m.stub(0xAD9230, 4, 4)
        m.call(m.read(vt + 0x190), obj, 1, 2, 3, 4)
        self.assertIn((0xADABE0, clip, []), m.log)
        self.assertIn((0xAD9230, clip, [m.read(0x116A524), 2, 3, 4]), m.log)
        for ended, removed in ((0, 0), (1, 0), (1, 1)):
            m.write(clip + 0x168, ended * 0x20)
            m.write(obj + 0x1BC, removed)
            m.log.clear()
            m.call(m.read(vt + 0x194), obj)
            self.assertFalse(any(pc == 0xADE330 for pc, _, _ in m.log))
            self.assertEqual((m.read(vt + 0x170), obj, [0]) in m.log, bool(ended and not removed))

    def test_ground_draw(self):
        """51C590 先按 Y 遍历 +1C，再遍历 +18。三类油迹的两次 +190 均先于角色主体。"""
        for index in (*range(50750, 50757), 30322):
            self.assertEqual(linked(self.pvf.read(self.objects[index]), b'[layer]'), '[normal]')
        for index, table in ((50750, 0xDA140C), (50755, 0xDA17A4), (30322, 0xDA1B3C)):
            for y in (250, 260, 275):
                with self.subTest(index=index, actor_y=y):
                    m = self.object_machine(index)
                    self.assertEqual(m.read(m.obj), table)
                    self.check_ground_draw(m, table, y)

    def check_ground_draw(self, m, vt, y):
        """保留 51C210 排序、4A7300 和 6B82A0。隔离角色回调、投影、性能计数及 ANI 提交。"""
        obj, scene, queue, actor, actor_vt = m.obj, 0x2030000, 0x2031000, 0x2040000, 0x2041000
        clip, head, hooks = 0x2020000, 0x2032000, m.stop + 0x500
        layer = linked(self.pvf.read(self.objects[m.read(obj + 0x1D8)]), b'[layer]')
        m.cpu.mem_write(m.slots, (layer + '\0').encode('utf-16le'))
        self.assertEqual(m.call(0x899760, 0, m.slots), 1)
        m.write(obj + 0xC4, 1)
        m.write(obj + 0xD4, scene, 0)
        m.write(obj + 0xE0, head)
        m.write(head, head)
        m.write(obj + 0x11C, 0)
        m.write(obj + 0x1C0, 4, 8)  # 以非零偏移区分地面遍内的前后两次提交。
        m.write(obj + 0x880, clip)
        m.write(scene + 0x30, queue, queue + 8, queue + 8)
        m.write(queue, obj, actor)
        m.write(actor, actor_vt)
        for slot in (0x14, 0x18, 0x1C, 0xA4):
            m.write(actor_vt + slot, hooks + slot)
            m.stub(hooks + slot, 0, result=y)
        for slot, value in ((0x98, 330), (0x9C, 260), (0xA0, 42), (0xCC, 0)):
            m.stub(m.read(vt + slot), 0, result=value)
        for address in (0xBC78A0, 0xBC78E0, 0xBC7A70, 0x4ABD50, 0x4A6E70, 0xADABE0):
            m.stub(address, 0)
        m.stub(0x51BE10, 2, result=330)
        m.stub(0x51BE50, 4, 4, result=260)
        m.stub(0xAD9230, 4, 4)
        m.call(0x51C590, scene, 1)
        self.assertIn((0x51BE50, scene, [260, 42, 1, 0]), m.log)
        self.assertEqual([(owner, args[1:3]) for pc, owner, args in m.log if pc == 0xAD9230],
                         [(clip, [334, 268]), (clip, [330, 260])])
        ground, body, oil, dummy = hooks + 0x1C, hooks + 0x18, 0xAD9230, 0x4A6E70
        order = [pc for pc, _, _ in m.log if pc in (ground, body, oil, dummy)]
        self.assertEqual(order, [ground, oil, oil, body, dummy] if y < 260
                         else [oil, oil, ground, dummy, body])

    def test_fire_contact(self):
        """使用 CNKagelBombSub 的真实 +1A8 和 472480 读 ATK 集合，验证普通油迹的 +32C。"""
        m = self.oil(50750)
        source, head, node, percent = 0x2040000, 0x2050000, 0x2050100, 0x2050200
        m.write(source, 0xD88BA4)
        m.write(source + 0x234 + 0x40, head, 1)
        m.write(head, node, node, node, 0, 0x101)
        for element in range(5):
            m.write(node, head, head, head, element, 1)
            m.write(percent, 100)
            result = m.call(m.read(m.read(m.obj) + 0x32C), m.obj, percent, source)
            self.assertEqual((result, m.read(percent)), (0, 0) if element == 0 else (3, 100))

    def test_ignition(self):
        """执行 6B7FC0 → 4FA8F0 → 4FA3A0，核对 15h 实际父身份、方向、偏移、等级及防重。"""
        cases = [(i, True) for i in range(len(LEVELS))] + [(0, False)]
        for i, control in cases:
            blast, fire = LEVELS[i]
            m = self.oil(50750 + i)
            obj, vt, right = m.obj, m.read(m.obj), i % 2
            self.assertEqual([m.read(obj + 0x884 + j * 4) for j in range(5)], [2, 4, blast, fire, fire])
            m.stub(0x4AC520, 3)
            m.stub(0x4A8E70, 0, result=int(control))
            m.stub(m.read(vt + 0x2F4), 1, 1)
            for slot, value in ((0x174, 0), (0x68, 1), (0x98, 320), (0x9C, 215), (0xA0, 0), (0xCC, right)):
                m.stub(m.read(vt + slot), 0, result=value)
            # 网络接口只记录字段，映像内的发送函数仍自行选择父对象并展开方向。
            network = m.read(0x108C6E8)
            m.write(0x10DC134, network)
            for slot, count, result in ((0x2C, 1, 0), (0x38, 2, 0), (0x8C, 0, network), (0x708, 0, 0xF001)):
                address = m.stop + 0x100 + slot
                m.write(m.read(network) + slot, address)
                m.stub(address, count, count, result=result)
            m.stub(0x51E7F0, 0, result=45)
            # 依次给出数量、每次种类、Y、X 的样本，保留原指令取余和朝向换算。
            samples = iter([i, 0, 0, 0, 1, 59, 79, 2, 30, 40, 0, 31, 41])

            def draw(cpu, pc, size, user):
                """替代系统时钟抽样，越过预期抽样次数即失败。"""
                cpu.reg_write(UC_X86_REG_EAX, next(samples))

            m.cpu.mem_write(0x92B830, b'\xc3')
            m.cpu.hook_add(UC_HOOK_CODE, draw, begin=0x92B830, end=0x92B830)
            for _ in range(2):
                m.call(m.read(vt + 0x274), obj, 0, 0, 0)
            records = [(40002, blast, -40, -30), (40003, fire, 39, 29),
                       (40006, fire, 0, 0), (40002, blast, 1, 1)]
            expected = records[:2 + i % 3] if control else []
            self.assertEqual([args[0] for pc, _, args in m.log if pc == m.stop + 0x12C],
                             [level for _, level, _, _ in expected])
            self.assertEqual([m.packet[j:j + 18] for j in range(0, len(m.packet), 18)],
                             [[0x15, 2, 0, 0xF001, 7, 0xFFFF, 0, 1, index, 0xF001, 45, 0, right,
                               320 + (dx if right else -dx), 215 + dy, 0, 0, 0]
                              for index, _, dx, dy in expected])
            self.assertEqual(m.log.count((m.read(vt + 0x170), obj, [0])), int(control))
