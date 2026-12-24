"""执行原映像对照攻击霸体、独立霸体耐久和工厂分派，核实装包的受击图集。"""
import json
from hashlib import sha256
from pathlib import Path
import subprocess
import sys
import unittest

from reference_game_windows_exe import OriginalGameWindows
from reference_pvf import Archive
from test_monster_health import OriginalHealth

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))


class MonsterBehavior(unittest.TestCase):
    """代码、脚本与资源三条链分别验收。"""

    def test_factory(self):
        """实际执行每个登记项的构造器选择并比较 MOB 与回调清单。"""
        from audit_monster_behavior import audit, OUT
        tables = audit()
        for name in ('monster-behavior.tsv', 'monster-fields.tsv'):
            self.assertEqual(tables[name], (OUT / name).read_text())
        self.assertEqual(len(tables['monster-behavior.tsv'].splitlines()), 657)
        self.assertIn('battle.rs', tables['monster-branches.tsv'])

    def test_attack_armor(self):
        """替换对象开关读写和属性刷新边界，保留原防重入与双份属性更新。"""
        m = OriginalHealth()
        m.field(m.attr + 0x150, 12)
        m.write(m.obj + 0x2590, 50)
        for i, (slot, code) in enumerate(((0x300, '8b4118c3'), (0x304, '8b411cc3'),
                                          (0x2fc, '8b4424048941188b44240889411cc20800'),
                                          (0x36c, 'c20400'))):
            stub = m.tmp + 0x100 + i * 32
            m.cpu.mem_write(stub, bytes.fromhex(code))
            m.write(m.table + slot, stub)
        for entry, expected in [(0x501fa0, 62), (0x502010, 12)]:
            for _ in range(2):
                m.call(entry, m.obj)
                self.assertEqual(m.call(0x402180, m.attr + 0x150), expected)

    def test_durability(self):
        """用原 7B1B40 和 7B1D00 区分两次百分比整除、可破种类与奇数伤害。"""
        m = OriginalGameWindows()
        s = m.manager
        owner, table, getter = s + 0x1000, s + 0x2000, s + 0x3000
        m.write(s + 4, owner)
        m.write(owner, table)
        m.write(table + 0x244, getter)
        m.cpu.mem_write(getter, bytes.fromhex('b8e9030000c3'))
        for kind, percent, total, regen, cost in [
                (0, 15, 150, 7, 22), (13, 15, 150, 7, 22),
                (0, 100, 1001, 50, 6), (14, 15, 150, 7, 0), (2, 15, 150, 7, 0)]:
            m.write(s + 0xc, kind)
            m.write(s + 0x28, percent, 5, 100, 100)
            m.call(0x7b1b40, s)
            self.assertEqual([m.read(s + i) for i in [0xec, 0xf0, 0xfc]], [total, regen, total])
            m.call(0x7b1d00, s, 11)
            self.assertEqual(m.read(s + 0xec), total - cost)

    def test_dash_shake(self):
        """直接执行 7AF894 的开关和 7AF700 的视口选择，检查传给 548E20 的顺序。"""
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESI, UC_X86_REG_ESP
        m = OriginalGameWindows()
        dash = m.manager
        owner, table, getter = dash + 0x1000, dash + 0x2000, dash + 0x3000
        scene, viewport = dash + 0x4000, dash + 0x5000
        m.write(dash + 4, owner)
        m.write(dash + 0x18, 1000, 10)
        m.write(owner, table)
        m.write(table + 0x60, getter)
        m.cpu.mem_write(getter, bytes([0xb8]) + scene.to_bytes(4, 'little') + bytes([0xc3]))
        m.write(scene + 0x114, viewport)
        for enabled in (0, 1):
            m.write(dash + 0x30, enabled)
            m.cpu.reg_write(UC_X86_REG_ESI, dash)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.emu_start(0x7af894, 0x548e20 if enabled else 0x7af8ae, count=70)
            stack = m.cpu.reg_read(UC_X86_REG_ESP)
            if enabled:
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX), viewport)
                self.assertEqual([m.read(stack + k) for k in (4, 8)], [10, 1000])
            else:
                self.assertEqual(stack, m.stack)
                self.assertEqual(m.cpu.mem_read(dash + 0x14, 1), bytes([1]))

    def test_reflection(self):
        """直接执行运动虚表 D22D94 的 +14，验证镜像坐标、翻转位和其余 103 字节。"""
        m = OriginalGameWindows()
        origin, out = m.manager, m.manager + 0x1000
        for x, current, flip in [(180, 213, 0), (400, 295, 1), (350, 350, 0)]:
            raw = bytearray(range(103))
            raw[:4] = x.to_bytes(4, "little")
            raw[0x58] = flip
            m.cpu.mem_write(origin + 4, bytes(raw))
            m.write(origin + 0xa0, current)
            m.call(m.read(0xd22d94 + 0x14), origin, out)
            raw[:4] = (2 * current - x).to_bytes(4, "little")
            raw[0x58] = 1 - flip
            self.assertEqual(m.cpu.mem_read(out, 103), raw)

    def test_assets(self):
        """比较原版 ANI 和重打包 IMG 全文，避免仅有报告而客户端未挂载。"""
        from reference_npk import filename_key, read_index
        from version_manifest import load_sources
        data = ROOT / 'dnf-client'
        report = json.loads((data / 'dungeon-monster-objects-resources.json').read_bytes())
        pvf = Archive.open(data / 'Script.pvf')
        for suffix in ('large', 'small', 'smalleff', 'smallback', 'smalleffback'):
            path = f'common/commoneffect/animation/newsuperarmor{suffix}.ani'
            self.assertEqual(sha256(pvf.read(path)).hexdigest(), report['scripts'][path])
        path = 'monster/thief/commonani/changeeffect.ani'
        self.assertEqual(sha256(pvf.read(path)).hexdigest(), report['scripts'][path])
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        def hashes(path, wanted):
            """跳过其他图集，按偏移核对所选 IMG 全文。"""
            result = {}
            with path.open('rb') as file:
                for row in read_index(file, path.stat().st_size, key):
                    name = row['path'].lower().replace(chr(92), '/')
                    if name in wanted:
                        file.seek(row['offset'])
                        result[name] = sha256(file.read(row['bytes'])).hexdigest()
            return result

        images = {k: v[0] for k, v in report['image_candidates'].items() if '/new_superarmor/' in k or k in ('sprite/monster/thief/changeeffect.img', 'sprite/monster/peterthepiper/cursedrat.img')}
        self.assertEqual(len(images), 5)
        # 额外核对机关、乘员的装备层与 ACT 递归带入的每份图集。
        images = {k: v[0] for k,v in report['image_candidates'].items()}
        self.assertIn('sprite/monster/impossible_goblin/impossible_body_01.img', images)
        self.assertIn('sprite/map/goblinkingdom/monstertrap.img', images)
        self.assertIn('sprite/monster/flydragon/selion.img', images)
        mounted = {}
        for pack in report['packages']:
            mounted.update(hashes(data / pack['output'], images))
        self.assertEqual(set(mounted), set(images))
        client = load_sources()['client']
        for path in {v['source'] for v in images.values()}:
            selected = {k: mounted[k] for k, v in images.items() if v['source'] == path}
            self.assertEqual(hashes(client / path, selected), selected)

    def test_runtime(self):
        """在正式模板、状态同步、攻击和受击入口复核。"""
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-game', '--lib',
                        '--', 'native_behavior_', 'monster_armor_outline', 'mob_hit_event',
                        'mob_cube_and_damage_events', 'mob_sight_and_attack_index'],
                       cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
