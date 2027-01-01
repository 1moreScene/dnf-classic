"""核对 Citris-60 五档爆弹的物品入口、落地派生、攻击属性与原始声画。"""
import hashlib
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP

from reference_ani import parse
from reference_pvf import Archive, CITRIS_SHA256
from test_monster_slot_evidence import Constructors
from test_sky_dragon import scene
from audit_death_actions import registry, relative
from item_script_research import registry as item_registry
from version_manifest import load_sources


# 物品编号、飞行物、爆炸物、爆炸 ATK 的基础伤害与推力。
BOMBS = (
    (6012, 50100, 50200, 333, 300),
    (6013, 50101, 50201, 482, 400),
    (6041, 50102, 50202, 640, 400),
    (6042, 50103, 50203, 808, 400),
    (6043, 50104, 50204, 985, 400),
)


def field(lines, tag):
    """读取这组原脚本中标签的首个值，保留带空格的反引号正文。"""
    return lines[lines.index(f'[{tag}]') + 1].strip('`')


def section(lines, tag):
    """读取原脚本中成对标签包围的全部参数。"""
    return [s.strip('`') for s in lines[lines.index(f'[{tag}]') + 1:lines.index(f'[/{tag}]')]]


def duration(ani):
    """累计原二进制 ANI 的各帧延时。"""
    return sum(p['value']['value'] for frame in ani['frames']
               for p in frame['parameters'] if p['tag'] == '[DELAY]')


class ThrowBomb(unittest.TestCase):
    """物品入口与怪物投弹共用派生类，物品编号、子号与攻击资料分别核定。"""

    @classmethod
    def setUpClass(cls):
        """从原始注册表取路径，保留同一路径登记的五个不同弹体编号。"""
        cls.pvf = Archive.open(load_sources()['client'] / 'Script.pvf')
        assert hashlib.sha256(cls.pvf.data).hexdigest() == CITRIS_SHA256
        cls.objects = registry(cls.pvf, 'passiveobject')
        cls.items = {r['id']: r['path'] for r in item_registry(cls.pvf, 'stackable/stackable.lst')}

    def script(self, path):
        """读取这组 STK、OBJ、ATK、PTL 的原始参数行。"""
        return self.pvf.read(path).decode('ascii').splitlines()

    def test_throw_factory(self):
        """从物品指定的弹体执行 610710，检查原调用点和第二个实参的不同用途。"""
        m = Constructors()
        m.cpu.hook_add(UC_HOOK_CODE, m.dispatch, begin=0x610710, end=0x61A03C)
        for item, parent, child, *_ in BOMBS:
            with self.subTest(item=item):
                stk = self.script(self.items[item])
                self.assertEqual(field(stk, 'stackable type'), '[throw]')
                params = list(map(int, section(stk, 'int data')))
                self.assertEqual(params, [parent, 0, 0, 450, 0, 100])
                ptl = self.script(field(stk, 'string data'))
                self.assertEqual((field(ptl, 'gravity'), field(ptl, 'life time'),
                                  field(ptl, 'landing type')), ('600', '10000', '[stop]'))
                for index, site, ctor, arg in ((params[0], 0x61953C, 0x6047F0, child),
                                               (child, 0x619576, 0x604860, 14)):
                    m.selected = None
                    m.call(0x610710, 0, index, 14)
                    self.assertEqual(m.selected, (site, ctor))
                    sp = m.cpu.reg_read(UC_X86_REG_ESP)
                    self.assertEqual((m.read(sp), m.read(sp + 4)), (index, arg))

    def test_attack_and_motion(self):
        """仅子爆炸带火属性。独立主动作给出两个攻击框，三条显示附层另取 ETC。"""
        for item, parent, child, damage, force in BOMBS:
            with self.subTest(item=item):
                body, blast = self.objects[parent], self.objects[child]
                for path, expected in (
                    (body, (30, '[no element]', '[damage]', 50, 50)),
                    (blast, (damage, '[fire element]', '[down]', force, force)),
                ):
                    atk = self.script(relative(path, field(self.script(path), 'attack info')))
                    self.assertEqual((int(field(atk, 'damage')), field(atk, 'elemental property'),
                                      field(atk, 'damage reaction'), int(field(atk, 'push aside')),
                                      int(field(atk, 'lift up'))), expected)
                    self.assertEqual((field(atk, 'attack type'), field(atk, 'hit wav')),
                                     ('[physic]', 'R_BOMB_HIT'))
                fly, sub = self.script(body), self.script(blast)
                land = parse(self.pvf.read(relative(body, field(fly, 'etc motion'))))
                self.assertEqual(duration(land), 1000)
                main = parse(self.pvf.read(relative(blast, field(sub, 'basic motion'))))
                self.assertEqual((duration(main), main['image_paths']), (430, []))
                self.assertEqual([b['value']['value'] for f in main['frames']
                                  for b in f['boxes'] if b['tag'] == '[ATTACK BOX]'],
                                 [[-127, -19, -28, 252, 38, 56], [-111, -27, -40, 219, 54, 83]])
                layers = [parse(self.pvf.read(relative(blast, p))) for p in section(sub, 'etc motion')]
                self.assertEqual([(a['image_paths'][0]['text'], duration(a)) for a in layers],
                                 [('Common/CommonEffect/EarthQuake.img', 537),
                                  ('Common/CommonEffect/EarthQuakeRing.img', 258),
                                  ('Monster/Common/MonsterDieFlash.img', 200)])
                particles = [self.script(p) for p in section(sub, 'string data')]
                self.assertEqual([(field(p, 'life time'), field(p, 'maximum create number'))
                                  for p in particles], [('500', '2'), ('320', '16')])

    def test_constructors_and_followup(self):
        """隔离基类初始化、场景查询和网络，执行两端原构造器、终帧派生、挂层和音效写入。"""
        m, obj, _, calls, stub = scene()
        vt, sub_vt = 0xD8880C, 0xD88BA4
        master, slots, land, sub, layers = 0x2020000, 0x2030000, 0x2040000, 0x2050000, 0x2060000
        m.write(obj + 0x528, master)
        m.write(obj + 0xF4, slots)
        m.write(slots, land)
        m.write(sub + 0xF4, layers)
        m.write(layers, 101, 102, 103)
        attach, destroy = m.read(sub_vt + 0x104), m.read(vt + 0x170)
        stub(0x49C040, 2)
        stub(0x4AC130)
        stub(0x403410, 2)
        stub(0x4AAE90)
        stub(0x4A8E70, 0, 1)
        stub(attach, 10)
        stub(destroy, 1)
        stub(0x4FA3A0, 12)
        m.cpu.mem_write(0x4FA3A5, b'\xc3')  # 4FA3A0 的调用方自行清理实参。
        for offset, value in ((0x98, 300), (0x9C, 230), (0xA0, 0), (0xCC, 1), (0x100, land)):
            stub(m.read(vt + offset), 0, value)
        for _, parent, child, *_ in BOMBS:
            with self.subTest(parent=parent):
                calls.clear()
                m.call(0x6047F0, obj, parent, child)
                self.assertEqual((m.read(obj), m.read(obj + 0x87C)), (vt, child))
                m.write(land + 0x168, 0)
                m.call(m.read(vt + 0x194), obj)
                self.assertFalse(any(c[0] in (0x4FA3A0, destroy) for c in calls))
                m.write(land + 0x168, 0x20)
                m.call(m.read(vt + 0x194), obj)
                create, remove = [c for c in calls if c[0] in (0x4FA3A0, destroy)]
                self.assertEqual(create, (0x4FA3A0, master, child, 0, 300, 230, 0, 1, 0, 0, 0, 0, 0))
                self.assertEqual(remove, (destroy, 0))
                m.call(0x604860, sub, create[2], create[3])
                self.assertEqual(m.read(sub), sub_vt)
                self.assertEqual([(c[1], c[2], c[6]) for c in calls if c[0] == attach],
                                 [(2, 101, 1), (1, 102, 1), (1, 103, 0)])
                self.assertEqual([m.cpu.mem_read(c[1], c[2] * 2).decode('utf-16-le')
                                  for c in calls if c[0] == 0x403410],
                                 ['THROW_BOMB', 'BOMB_EXPLOSION'])
