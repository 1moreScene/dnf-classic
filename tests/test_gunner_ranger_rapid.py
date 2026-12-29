"""男、女漫游的移动射击和多重爆头。固定版本函数在独立 CPU 中执行，无需客户端进程。"""
import hashlib
import json
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows
from item_script_research import registry
from gunner_ranger_rapid_resources import collect, missing, OUTPUT, PREFIX, Archive


class RangerRapid(unittest.TestCase):
    """CPU 执行、原始注册表和资源依赖独立验证。"""

    def test_direction(self):
        """6FDE90 只提供玩家方向与输入接口，保留原顺序、镜像和无按键结果。"""
        m = OriginalGameWindows()
        subject = m.manager
        table = subject + 0x5000
        m.write(subject, table)
        for slot, code in [
                (0x75C, '8bc1c3'),  # 取输入
                (0x2C, '8b5424048b449110c20800'),  # 按下沿布尔
                (0xCC, '8b4104c3')]:  # 面向
            addr = m.stop + 0x200 + slot
            m.cpu.mem_write(addr, bytes.fromhex(code))
            m.write(table + slot, addr)
        for facing in (0, 1):
            m.write(subject + 4, facing)
            for mask in range(16):
                m.write(subject + 16, *((mask >> k) & 1 for k in range(4)))
                expected = next((out for key, out in [(2, 1-facing), (3, facing), (0, 2), (1, 3)]
                                 if mask & (1 << key)), 4)
                self.assertEqual(m.call(0x6FDE90, subject), expected, (mask, facing))

    def test_skill_on(self):
        """703D10 的两个技能读取同一 +3414，替换受保护整数读取边界。"""
        m = OriginalGameWindows()
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        for active in (0, 15, 64, 72):
            m.write(m.manager + 0x3414, active)
            for skill in (15, 64, 72):
                self.assertEqual(m.call(0x703D10, m.manager, skill) & 255,
                                 int(skill in (15, 64) and skill == active))

    def test_walk_timer(self):
        """在 708873 进入 1A 技能分支，保留实际存储、除法、符号钳制及两次计时读取。"""
        m = OriginalGameWindows()
        me = m.manager
        m.write(me, me + 0x6000)
        m.write(me + 0x6000 + 0x368, m.stop + 0x300)
        for addr, code in [
                (m.stop + 0x300, '8d8100020000c20400'),  # 攻速容器
                (0x4C4570, '8b01c3'), (0xBC3B90, '8b01c3'), (0x402180, '8b01c3'),
                (0x404540, '8b4424048b008901c20400'),
                (0x702E90, '8b5424048b849100030000c20400')]:
            m.cpu.mem_write(addr, bytes.fromhex(code))
        for elapsed, speed, draw, delay, extra in [(60, 1137, 102, 91, -173),
                                                    (122, 1220, 91, 81, 37), (8, 1040, 0, 1, -1)]:
            m.write(me + 0x1E28, elapsed)
            m.write(me + 0x200, speed)
            m.write(me + 0x300, draw, delay)
            m.write(me + 0x3374, extra)
            for reg, value in [(UC_X86_REG_ESP, m.stack - 0x80), (UC_X86_REG_EBP, m.stack),
                               (UC_X86_REG_ESI, me), (UC_X86_REG_EAX, 15)]:
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x708873, 0x708935, count=256)
            fire = elapsed + draw
            self.assertEqual(m.read(me + 0x342C), fire)
            self.assertEqual(m.read(me + 0x3434), fire + max(0, int(extra * 1000 / speed) + delay))

    def test_multi_headshot_hit_delay(self):
        """72 的等级列 2 出现在说明中。保留两套原版倍率、穿透、受击路径，确认实际输入。"""
        from reference_gunner_ranger_rapid_exe import multi_headshot_probe
        rows = multi_headshot_probe()
        self.assertEqual(len(rows), 72)
        self.assertGreater(len({r['level_scale'] for r in rows}), 3)
        for row in rows:
            rank = row['rank']
            expected = [(0, rank)] + ([(0, 20), (0, 20), (0, 1)] if row['pvp'] else [])
            self.assertEqual(row['before'], expected)
            self.assertEqual(row['after'], expected)
            self.assertNotIn(0x562570, row['events'])
            self.assertEqual(0x67A150 in row['events'], not row['stuck'])
            self.assertEqual(0x679440 in row['events'], not row['stuck'])
            self.assertEqual(0x4F97C0 in row['events'], row['local'])
            self.assertEqual(row['scale'], row['base_scale'])
            self.assertEqual(row['pause'], 37)
            self.assertEqual(row['reaction'], {0.8125: (81, 269), 1.375: (137, 456)}[row['base_scale']])

    def test_multi_headshot_angle(self):
        """707A00 读取完整扇角，707B2A 对距离、角度、面向和方向做实际原指令判定。"""
        m = OriginalGameWindows()
        me, skill, table = m.manager, m.manager + 0x5000, m.manager + 0x6000
        m.write(me, table)
        # 保留原指令的列下标、符号除法、近距门和方向比较。替换 SKL 和对象虚表读取。
        m.cpu.mem_write(0x562570, bytes.fromhex('8b4424048b0481c20800'))
        for slot, code in [(8, '8b4104c20800'), (12, 'db4108c20800'), (0xcc, '8b410cc3')]:
            addr = m.stop + 0x200 + slot * 8
            m.write(table + slot, addr)
            m.cpu.mem_write(addr, bytes.fromhex(code))
        # +0C 角度返回的是整数度的 x87 值，转换边界不参与本次扇角计算。
        m.cpu.mem_write(0xC5C294, bytes.fromhex('83ec04db1c2458c3'))
        m.cpu.hook_add(UC_HOOK_CODE, lambda cpu, *_: cpu.emu_stop(), begin=0x707C06, end=0x707C06)
        for width in (0, 89, 90, 119, 120, 121, 179, 180, 360):
            m.write(skill, 0, 0, 300, width)
            for reg, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x80),
                               (UC_X86_REG_ESI, me), (UC_X86_REG_EBX, skill),
                               (UC_X86_REG_ECX, 0), (UC_X86_REG_EDI, me + 0x7000)]:
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x707A00, 0x707A44, count=64)
            self.assertEqual(m.read(m.stack - 0x14), width // 2)
            for right in (0, 1):
                for direction, axis in enumerate((180, 0, 270, 90)):
                    m.write(me + 0x3a18, direction)
                    for distance in (70, 71):
                        for angle in (0, 45, 60, 61, 90, 120, 135, 180, 181, 225, 270, 315, 350):
                            m.write(me + 4, distance, angle, right)
                            m.cpu.emu_start(0x707B2A, 0x707B87, count=64)
                            delta = abs(axis - (angle if right else 180 - angle))
                            expected = distance <= 70 or min(delta, 360 - delta) <= width // 2
                            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),
                                             0x707B87 if expected else 0x707C06,
                                             (width, right, direction, distance, angle))

    def test_walk_attachment(self):
        """700E18 与 700E58 都跳过 4A8CDE 的自动卸层登记。25 只绑定身体，74 另绑定一层枪。"""
        from reference_gunner_ranger_walk_exe import attach_flags
        rows = list(attach_flags())
        self.assertEqual(rows.count((2, 0, 1, 0x4A8D3E)), 18)
        self.assertEqual(rows.count((1, 0, 1, 0x4A8D3E)), 9)

    def test_walk_coordinates(self):
        """真实枪口与 PTL 三轴坐标和 Rust 测试输入保持一致。先核实九姿势的实际主体帧数。"""
        from reference_gunner_ranger_walk_exe import WalkShot
        from reference_ani import parse
        from item_script_research import decode
        from passive_lifecycle_evidence import original_pvf
        from pathlib import Path
        source = original_pvf()
        for name, count in [('gunner', 8), ('atgunner', 6)]:
            text = decode(source.read(f'character/gunner/{name}.chr'))[1]
            paths = ['character/gunner/' + k.strip('`').lower() for k in text.splitlines()
                     if 'walkshoot' in k.lower()]
            self.assertEqual([len(parse(source.read(p))['frames']) for p in paths], [1, count, count] * 3)
        path = Path(__file__).resolve().parents[1] / 'docs/pvf-script/evidence/gunner-ranger-walk.json'
        expected = json.loads(path.read_text())
        self.assertEqual(len(expected), 1800)
        self.assertEqual(list(WalkShot().samples()), expected)

    def test_walk_ptl_origins(self):
        """五枪的平射、下射与跳射 PTL 没有额外生成区域，15h 反算中心时无需再扩张边界。"""
        import re
        from item_script_research import decode
        from passive_lifecycle_evidence import original_pvf
        source = original_pvf()
        client = Archive.open(OUTPUT / 'Script.pvf')
        info = decode(source.read('etc/gunnerdefaultguninfo.etc'))[1]
        paths = {s.lower() for s in re.findall(r'`([^`]+\.ptl)`', info, re.I)}
        self.assertEqual(len(paths), 15)
        for path in paths:
            self.assertEqual(source.read(path), client.read(path))
            self.assertNotRegex(decode(source.read(path))[1].lower(), r'\[[^\]]*(?:pos|area)[^\]]*\]')

    def test_original_resources(self):
        """两份客户端脚本逐字节比对，检查重新打包的图像、音频和动作清单。"""
        scripts, images, _ = collect()
        self.assertFalse(missing(images))
        archive = Archive.open(OUTPUT / 'Script.pvf')
        for job in ('gunner', 'atgunner'):
            rows = {r['id']: r['path'] for r in registry(archive, f'skill/{job}skill.lst')}
            self.assertEqual(rows[15], f'skill/{job}/walkshoot.skl')
            self.assertEqual(rows[72], f'skill/{job}/multiheadshot.skl')
        for kind in ('resources', 'audio'):
            manifest = json.loads((OUTPUT / f'{PREFIX}-{kind}.json').read_text())
            if kind == 'resources':
                self.assertEqual(manifest['scripts'], scripts)
            for pack in manifest['packages']:
                path = OUTPUT / (pack.get('output') or pack['path'])
                self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), pack['sha256'], path)


if __name__ == '__main__':
    unittest.main()
