"""核对陌路者要塞原版物件、运行时资源、任务房和跨席位事件。"""
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import unittest

from reference_passive_action import PassiveActionMachine

ROOT = Path(__file__).resolve().parents[1]
CLIENT = ROOT / 'dnf-client'
CARGO = ['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
         'test', '--offline', '--locked']


def mantis(parameter, right, host, walkable):
    """6D55A0 写入实例表，资源、坐标接口和销毁请求只在外部调用处留桩。"""
    m = PassiveActionMachine()
    obj, slots, body, vt = m.obj, m.slots, m.obj + 0x8000, 0xd9b9ec
    m.write(obj, vt)
    m.write(obj + 0x208, slots, slots + 16)
    m.write(slots, 6, 10, 10, 500)
    m.write(obj + 0xf4, slots + 32, slots + 44)
    m.write(slots + 32, body + 0x400, body + 0x800, body + 0xc00)
    m.write(obj + 0xd8, body)
    m.write(obj + 0xec, body)
    m.call(0x6d55a0, obj, parameter)
    for off, count, result in ((0xcc, 0, right), (0x98, 0, 300), (0x9c, 0, 200),
                               (0xa0, 0, 0), (0x8c, 3, 0), (0xfc, 1, 0),
                               (0x104, 10, 0), (0xb8, 3, walkable), (0x170, 1, 0)):
        m.stub(m.read(vt + off), count, count, result=result)
    for addr, count in ((0x4aae90, 0), (0xad9bc0, 1), (0xadabe0, 0), (0x522130, 2)):
        m.stub(addr, count, count)
    m.stub(0x4a8e70, 0, result=host)
    # 原版扬尘分支仍执行参数低位、一次性门和登记。隔离独立动画的资源构造。
    m.stub(0x401e80, 0, result=obj + 0x9000)
    m.stub(0xadadc0, 0, receiver=True)
    m.stub(0xadb2f0, 1, 1)
    m.stub(0x4a1690, 3, 3)
    for off, count in ((0x64, 1), (0xc8, 1), (0x4c, 0)):
        m.stub(m.read(0xd248f4 + off), count, count)
    m.stub(0x521b70, 1)
    m.stub(0x51f090, 7, 7)
    return m, body, vt


class Fortress(unittest.TestCase):
    """仅用当前项目对应的原版 EXE 和已经挂载的 PVF。"""

    def test_mantis(self):
        """左右、奇偶、帧门、一次扬尘、地形和控制权均经过原生入口。"""
        for parameter in (40, 41):
            for right in (0, 1):
                m, body, vt = mantis(parameter, right, 1, 1)
                sign, side = right * 2 - 1, parameter % 2 * 2 - 1
                self.assertEqual(m.read(m.obj + 0x88c), 20)
                m.write(body + 0xf8, 5)
                m.call(0x6d5870, m.obj)
                self.assertFalse(any(pc == 0x522130 for pc, _, _ in m.log))
                for frame in (6, 7):
                    m.write(body + 0xf8, frame)
                    m.write(body + 0x168, 32 if frame == 7 else 0)
                    m.call(0x6d5870, m.obj)
                pos = [args for pc, this, args in m.log if pc == m.read(vt + 0x8c) and this == m.obj]
                self.assertEqual(pos, [[300 + side * sign * 10, 200 + side * 10, 0]])
                layers = [args[:2] for pc, _, args in m.log if pc == m.read(vt + 0x104)]
                self.assertEqual(layers, [[0xffffffff, body + 0x400], [1, body + 0x800]])
                speed = struct.unpack('<I', struct.pack('<f', sign * 500))[0]
                self.assertEqual([a for pc, _, a in m.log if pc == 0x522130],
                                 [[0, speed], [1, 0], [2, 0]] * 2)
                self.assertEqual(sum(pc == 0x51f090 for pc, _, _ in m.log), parameter % 2)
                self.assertEqual([a for pc, _, a in m.log if pc == m.read(vt + 0x170)], [[0]])
        for host, walkable in ((0, 1), (0, 0), (1, 0)):
            m, body, vt = mantis(40, 1, host, walkable)
            m.write(body + 0x168, 32 if walkable else 0)
            m.call(0x6d5870, m.obj)
            self.assertEqual(sum(pc == m.read(vt + 0x170) for pc, _, _ in m.log), host)

    def test_resources(self):
        """按正式清单的文件摘要验证追加的原图、声音与使用中的脚本。"""
        from audit_fortress import gate_images, registry
        from town_area_resources import Archive
        pvf = Archive.open(CLIENT / 'Script.pvf')
        report = json.loads((ROOT / 'docs/pvf-script/evidence/fortress.json').read_bytes())
        gates = {n for row in report['dungeons'].values() for n in row['gates']}
        variants = gate_images(pvf, registry(pvf, 'passiveobject'), gates)
        images = {path for values in variants.values() for path in values}
        self.assertEqual((len(gates), len(variants), len(images)), (10, 8, 16))
        entry = json.loads((CLIENT / 'dungeon-entry-resources.json').read_bytes())
        mounted = {i['path'] for p in entry['packages'] for i in p['entries']}
        self.assertFalse(images - mounted)
        for name in ('dungeon-fortress-resources', 'fortress-audio'):
            manifest = json.loads((CLIENT / (name + '.json')).read_bytes())
            for package in manifest['packages']:
                path = package.get('output') or package['path']
                self.assertEqual(hashlib.sha256((CLIENT / path).read_bytes()).hexdigest(),
                                 package['sha256'], path)
            for script, digest in manifest.get('scripts', {}).items():
                self.assertEqual(hashlib.sha256(pvf.read(script)).hexdigest(), digest, script)

    def test_battle(self):
        """脚本行、实际建房、APC 按键创建、战斗物件和控制席位。"""
        subprocess.run([*CARGO, '-p', 'dnf-game', '--lib', 'fortress_', '--', '--test-threads=1'],
                       cwd=ROOT, check=True, env=dict(os.environ, RUST_MIN_STACK=str(16 << 20)))

    def test_escort(self):
        """使用频道实际装配逻辑校验撤离目标和随行友军。"""
        subprocess.run([*CARGO, '-p', 'dnf-server',
                        '--bin', 'dnf-server', '--', 'escort_mazes', 'fortress_trash_cans'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
