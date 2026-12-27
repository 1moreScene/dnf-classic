"""以原客户端 CNIceMissile 的工厂、构造器和逐帧更新核对飞行中的冰刺。"""
import unittest
from pathlib import Path
from struct import pack, unpack

from reference_ani import parse
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive
from test_charnak import cargo_test

ROOT = Path(__file__).resolve().parents[1]
VTABLE = 0xd50a74
PATHS = {
    30057: 'monster/goblin/seagabicicle',
    30058: 'monster/goblin/flagseagabicicle',
    30262: 'monster/goblin/event_icicle',
    30265: 'monster/goblin/impossible_icicle',
    42001: 'common/icemissile',
    42002: 'common/icemissilefreeze',
}


def constructor(body, level):
    """执行 6BAD30 的读取、插值和赋值，仅拦截分配、图形资源和声音名复制。"""
    m = PassiveActionMachine()
    m.write(m.obj, VTABLE)
    table = m.obj + 0x14000
    m.write(m.obj + 0xf4, m.action)
    m.write(m.action, m.last)
    m.write(table, *body)
    m.write(m.obj + 0x208, table, table + 4 * len(body))
    for i, q in enumerate((0x5dc, 0x630, 0x648), 1):
        m.write(m.obj + q, i)
    m.stub(m.read(VTABLE + 0x104), 10, 10)
    m.stub(0x401e80, 0, 1, result=m.slots)
    m.stub(0x456850, 2, 2, receiver=True)
    m.stub(0xc5abcd, 0, 1, result=len('ICICLE_CREATE'))
    m.stub(0x403410, 2, 2)
    m.call(0x6bad30, m.obj, level)
    values = [m.call(0x402180, m.obj + i) for i in (0x5d8, 0x62c, 0x644)]
    return m, (*unpack('<ff', pack('<II', *values[:2])), values[2])


def advance(right):
    """保留 6BAC30、450D40 的真实坐标运算和循环，拦截各轮的抽样和场景提交。"""
    m = PassiveActionMachine()
    m.write(m.obj, VTABLE)
    emitters = (m.slots, m.slots + 0x400)
    m.write(m.obj + 0x87c, *emitters)
    for ptr in emitters:
        m.write(ptr, 0xd1cc0c)
    for slot, value in [(0x98, 500), (0x9c, 320), (0xa0, 60), (0xcc, int(right))]:
        m.stub(m.read(VTABLE + slot), 0, result=value)
    m.stub(0x4aae90, 0)
    m.stub(0x93bda0, 1, 1)
    m.stub(0x520160, 5, 5)
    m.call(0x6bac30, m.obj)
    points = [unpack('<3i', bytes(m.cpu.mem_read(ptr + 0x20, 12))) for ptr in emitters]
    return m, emitters, points


def wide(m, address):
    """读取原映像中的宽字符串。"""
    return bytes(m.cpu.mem_read(address, 210)).decode('utf-16le', 'replace').split(chr(0))[0]


class IceMissile(unittest.TestCase):
    """将同一批 OBJ 分别送入原程序和 Rust 的被动对象入口。"""

    def test_factory(self):
        """六种 OBJ 共享构造器，两处分配入口都通向 5EEF60。"""
        for index in PATHS:
            with self.subTest(index=index):
                self.assertEqual(PassiveActionMachine().factory(index),
                                 0x616fd9 if index < 42001 else 0x618767)

    def test_constructor(self):
        """检查真实数表、等级边界、附层、声音和粒子引用。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        for index, level, expected in [
                (30057, 0, (0, 0, 0)), (30058, 1, (0, 1, 1)),
                (30058, 21, (0, 21, 10)), (30058, 50, (0, 40, 20)),
                (30262, 50, (0, 50, 20)), (30265, 50, (0, 50, 20)),
                (42001, 50, (261.5, 0, 0)), (42002, 40, (0, 40, 20))]:
            with self.subTest(index=index, level=level):
                doc = archive.read('passiveobject/' + PATHS[index] + '.obj').decode('cp949')
                data = doc.split('[int data]')[1].split('[/int data]')[0]
                m, attack = constructor(list(map(int, data.split())), level)
                self.assertEqual(attack, expected)
                self.assertEqual([args for pc, _, args in m.log if pc == 0x4a8c30],
                                 [[1, m.last, 0, 0, 0, 0, 0, 0, 0, 1]])
                streams = [(wide(m, args[0]), args[1]) for pc, _, args in m.log if pc == 0x456850]
                self.assertEqual(streams, [
                    ('PassiveObject/Common/Particle/IceMissileParticleLight.ptl', m.obj),
                    ('PassiveObject/Common/Particle/IceMissileParticleTail.ptl', m.obj)])
                sounds = [(obj, wide(m, args[0])) for pc, obj, args in m.log if pc == 0x403410]
                self.assertEqual(sounds, [(m.obj + 0x7c8, 'ICICLE_CREATE')])

    def test_advance(self):
        """左右方向都在本帧弹体后方送出两份粒子，所有者和抽样结果原样交给 520160。"""
        for right in (False, True):
            m, emitters, points = advance(right)
            self.assertEqual(points, [(485 if right else 515, 320, 60)] * 2)
            samples = [(obj, args[0]) for pc, obj, args in m.log if pc == 0x93bda0]
            self.assertEqual([obj for obj, _ in samples], list(emitters))
            self.assertEqual([args for pc, _, args in m.log if pc == 0x520160],
                             [[m.obj, 2, 0, ptr, 0] for _, ptr in samples])

    def test_graphics(self):
        """逐帧核验只有主动画含攻击框，并核对附层和五份粒子使用的图集。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        for suffix, length, image in [('1', 8, 'IceMissile1'), ('2', 15, 'IceMissile2'),
                                      ('particlelight1', 1, 'Water'), ('particlelight2', 1, 'Water'),
                                      ('particlelight3', 1, 'Water'), ('particletail1', 1, 'Water'),
                                      ('particletail2', 1, 'Water')]:
            with self.subTest(suffix=suffix):
                ani = parse(archive.read(f'passiveobject/common/animation/icemissile{suffix}.ani'))
                self.assertEqual(len(ani['frames']), length)
                self.assertEqual({bytes(p['bytes']).decode('cp949') for p in ani['image_paths']},
                                 {f'Common/CommonEffect/{image}.img'})
                for frame in ani['frames']:
                    boxes = [(b['tag'], b['value']['value']) for b in frame['boxes']]
                    expected = [('[ATTACK BOX]', [-22, -8, -10, 49, 16, 20])]
                    self.assertEqual(boxes, expected if suffix == '1' else [])

    def test_game(self):
        """执行真实 OBJ、PTL、ATK、附层和双方粒子回收测试。"""
        cargo_test('dnf-game', 'charnak_ice_missile')


if __name__ == '__main__':
    unittest.main()
