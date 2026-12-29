"""复核非旧版装备的工厂分派、原说明与客户端多人战斗。"""
import csv
import json
from pathlib import Path
import re
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from equipment_factory_audit import Factory, OUT


class NativeEquipment(unittest.TestCase):
    """在原包、原映像和实际战斗之间分别断言，不把命中数量等同于完整还原。"""

    def test_inventory(self):
        """锁定最初 42 个缺失项、4 个部分项，并逐个排除同构造的旧编号。"""
        with (OUT / 'equipment-factory.tsv').open(encoding='utf8') as f:
            rows = {int(row['编号']): row for row in csv.DictReader(f, delimiter='\t')}
        expected = {
            10087, 10143, 10476, 10875, 10915, 12140, 12911, 14127, 14905, 16116, 16901,
            18123, 18908, 24064, 24070, 24081, 27080, 27115, 27518, 27566, 27651, 27674,
            27965, 28251, 29070, 29076, 29668, 29952, 29974, 31052, 31060, 31365, 31374,
            31957, 31965, 33075, 33335, 33627, 33976, 35073, 39364, 39381,
        }
        self.assertEqual(len(expected), 42)
        expected.update({20117, 22053, 27961, 29057})
        self.assertEqual(expected, {n for n, x in rows.items() if x['核查结果'] == '本次接入'})
        self.assertEqual(len(rows), 219)
        self.assertEqual(sum('(旧)' in row['名称'] for row in rows.values()), 75)
        for number, row in rows.items():
            self.assertEqual('(旧)' in row['名称'], row['核查结果'] == '旧版排除', number)
            if row['核查结果'] != '旧版排除':
                self.assertTrue(row['表现来源'] and row['对战规则'], number)
        from equipment_factory_audit import OVERLAP, FOLLOW_UP_BY_ID
        second = {n for n, r in rows.items() if r['核查结果'] in ('第二批接入', '脚本复核')}
        self.assertEqual(second, FOLLOW_UP_BY_ID.keys() | OVERLAP.keys())
        self.assertEqual(len(second), 73)
        self.assertFalse(expected & second)
        self.assertEqual({n for n in second if rows[n]['核查结果'] == '脚本复核'}, {24060, 30253})
        for n in OVERLAP:
            self.assertIn('[then]', rows[n]['脚本条件与效果'])
        for n in FOLLOW_UP_BY_ID:
            self.assertTrue(rows[n]['回调首段'], n)
        self.assertIn('5A7C10', rows[27651]['表现来源'])
        self.assertIn('CryPlantAttack', rows[10065]['表现来源'])
        native = (ROOT / 'crates/game/src/character/equipment_effects/attack/native.rs').read_text()
        for number in sorted(expected):
            match = re.search(r'每级增加(\d+)点物理防御力', rows[number]['装备说明'])
            if match:
                self.assertIn(f'{number} => Growth([0, {match[1]}, 0, 0])', native)
        self.assertIn('增加3点物攻', rows[33976]['装备说明'])
        self.assertIn('33976 => Growth([3, 0, 0, 0])', native)
        self.assertIn('2%的几率', rows[27965]['装备说明'])
        self.assertIn('两种属性伤害', rows[29668]['装备说明'])
        self.assertIn('异常状态', rows[20117]['套装说明'])

    def test_duel_rules(self):
        """逐项核实模式、概率和时间规则的覆盖范围，区分普通攻击的 weakness 与裂创直接请求。"""
        with (OUT / 'equipment-mode.tsv').open(encoding='utf8') as f:
            modes = {int(r['编号']): r for r in csv.DictReader(f, delimiter='\t')}
        self.assertEqual(len(modes), 161)
        report = json.loads((OUT / 'equipment-factory.json').read_text(encoding='utf8'))
        summary = report['mode_rules']
        self.assertEqual((summary['checked'], summary['excluded']), (22873, 1459))
        self.assertEqual(summary['unresolved'], [[29701, '<3::detail_explain_29701>']])
        self.assertEqual(len(summary['script_materials']), 11)
        with (OUT / 'equipment-duel-descriptions.tsv').open(encoding='utf8') as f:
            texts = {int(r['编号']): r for r in csv.DictReader(f, delimiter='\t')}
        self.assertEqual(len(texts), 36)
        self.assertEqual(texts.keys() - modes.keys(), {14059, 26020})
        self.assertIn('减少10%', texts[14059]['原说明'])
        self.assertIn('59FB20', texts[14059]['核查依据'])
        self.assertIn('human armor at pvp module] 60', modes[33342]['原模式与修正声明'])
        self.assertIn('[module] [pvp]', modes[26208]['原模式与修正声明'])
        self.assertIn('[disable pvp] 1', modes[26132]['原模式与修正声明'])
        self.assertTrue(all('(旧)' not in r['名称'] for r in modes.values()))
        self.assertNotIn(27651, modes)
        self.assertIn('human armor at pvp module] 75', modes[27055]['原模式与修正声明'])
        self.assertIn('human armor at pvp module] 78', modes[39361]['原模式与修正声明'])
        self.assertIn('reduce duration at pvp module] 75', modes[10143]['原模式与修正声明'])
        exe = Factory()
        self.assertEqual(list(exe.range(0x441ab0,0x441ab6)), [0,1,0,0,1,0])
        for table in (0xdf1844,0xdf2044,0xdf48a4):
            self.assertEqual(exe.word(table+0x40c),0x4be060)
        self.assertEqual(exe.word(0xd156d4),0x3f4ccccd)
        self.assertEqual(exe.word(0xd2b214),0x3f666666)
        self.assertEqual(exe.word(0xd20510),0x3f333333)
        calls = {pc:op for pc,_,op,args in exe.code(0x5a7c10,0x5a7cdd) if '108bdd8' in args}
        self.assertFalse(calls)

    def test_binary(self):
        """从虚表取原回调，交叉核对原版倍率和分配调用点。"""
        exe = Factory()
        for number, offset, callback in [(22053, 0x17c, 0x5a7b40), (24081, 0x1ec, 0x59f8d0),
                                         (27651, 0xd0, 0x5a7c10), (27115, 0x1e4, 0x5a5290),
                                         (24064, 0xd0, 0x5a0850), (24064, 0x1e4, 0x5a08e0)]:
            _, vtable, _ = exe.constructor(exe.dispatch(number))
            self.assertEqual(exe.word(vtable + offset), callback, number)
        self.assertEqual(exe.word(0xd2ca40), 0x3f59999a)
        self.assertEqual(exe.word(0xd1cadc), 0x3d4ccccd)
        self.assertEqual(exe.word(0xd286d0), 0x3ba3d70a)
        # 苍蟒的半时长函数不在装备入槽时调用的虚表位置，避免把函数存在视作原版可触发。
        _, armlet, _ = exe.constructor(exe.dispatch(22076))
        self.assertEqual(exe.word(armlet + 0x17c), 0x45a6f0)
        self.assertEqual(exe.word(armlet + 0x1f8), 0x59fe60)
        self.assertEqual(exe.word(0xd2a1f8), 0x3f000000)
        self.assertEqual(next(exe.code(0x52abde, 0x52abe4))[2:], ('call', 'dword ptr [edx + 0x17c]'))
        # 58F0F0 先查已有异常和抗性，再取参数并直调 +42C。+428 会把高等级目标的时长减至零。
        calls = {pc: args for pc, _, op, args in exe.code(0x58eb48, 0x58ebf0) if op == 'call'}
        self.assertEqual(calls[0x58eb4e], 'dword ptr [eax + 0x434]')
        self.assertEqual(calls[0x58eb6b], 'dword ptr [edx + 0x544]')
        self.assertEqual(calls[0x58ebac], '0x9388c0')
        self.assertEqual(calls[0x58ebea], 'dword ptr [edi + 0x42c]')
        for number, expected in ((33335, '59C840→58F0F0(0,5,100,12,0,3,1)'),
                                 (29070, '59B3FD→58F0F0(1,5,100,10,0,15,0)')):
            site = exe.dispatch(number)
            self.assertIn(expected, exe.event_calls(site, exe.constructor(site)[0]))

    def test_registrations(self):
        """原调用点独立复核对象参数、事件方向和元素次序，包括依说明调整前的两处差异。"""
        exe = Factory()
        with (OUT / 'equipment-factory.tsv').open(encoding='utf8') as f:
            rows = {int(row['编号']): row for row in csv.DictReader(f, delimiter='\t')}
        for number, event, chance, level, index in (
            (10087, 1, 5, 6, 20011), (24070, 1, 5, 3, 20011), (20117, 0, 20, 5, 20013),
            (27080, 0, 3, 100, 40002), (39381, 0, 3, 100, 40002), (27965, 0, 3, 50, 40002),
            (29974, 0, 2, 150, 40002), (31365, 0, 2, 20, 40002), (31374, 0, 2, 80, 40002),
            (31965, 0, 2, 30, 40002), (27961, 1, 10, 8, 48058), (29057, 1, 10, 6, 48058),
        ):
            site = exe.dispatch(number)
            ctor, _, _ = exe.constructor(site)
            calls = exe.event_calls(site, ctor)
            self.assertEqual(len(calls), 1)
            self.assertEqual(calls[0].split('→')[1], f'58ED90({event},{chance},100,{level},0,{index})')
        for number, expected in {
            27518: [(0, 100, 2)], 27674: [(0, 100, 4)], 29668: [(0, 30, 5), (1, 30, 5)],
            31052: [(0, 20, 2)], 31957: [(0, 20, 2)], 31060: [(2, 50, 5)],
            39364: [(0, 20, 3), (1, 30, 2)]
        }.items():
            site = exe.dispatch(number)
            ctor, _, _ = exe.constructor(site)
            calls = exe.event_calls(site, ctor)
            self.assertEqual([c.split('→')[1] for c in calls],
                             [f'58DF90({element},{power},{chance},100)' for element, power, chance in expected])
        for number in (10054, 10086, 14457, 14468, 10068, 10872, 26070, 26080, 29955, 29976, 31657, 33331):
            site = exe.dispatch(number)
            ctor, _, _ = exe.constructor(site)
            self.assertEqual(rows[number]['派生属性写入'], exe.specific_value(site, ctor))
        self.assertIn('动作 7，', rows[29976]['派生属性写入'])
        self.assertIn('动作 7，', rows[33331]['派生属性写入'])

    def test_original_callbacks(self):
        """执行原异常时长、拉罗和裂创的分支。只替换外部对象、随机源、控制权与计时器。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP
        from reference_skill_exe import OriginalSkills

        vm = OriginalSkills()
        worn, target, table, status = [vm.allocate(n) for n in (0x980, 0x80, 0x420, 0x90)]
        vm.write_i(worn, table)
        vm.write_i(target, table)
        for offset in (0x2c, 0x128, 0x240, 0x40c):
            vm.write_i(table + offset, vm.code + 0xb00 + offset)
        events = []
        controlled, cooling, roll, hp = 1, 0, 1, 1007

        def hook(cpu, pc, size, data):
            """原函数保留槽号、概率、指针读取、倍率、浮点截断和请求次序。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)

            def ret(value=0, pop=0):
                """按原虚方法和外部函数各自的栈清理方式返回。"""
                cpu.reg_write(UC_X86_REG_EAX, value)
                cpu.reg_write(UC_X86_REG_EIP, vm.read_i(sp))
                cpu.reg_write(UC_X86_REG_ESP, sp + 4 + pop)

            if pc in (0xbc3e40, 0xbc3c70, 0x45a2c0):
                ret()
            elif pc == 0xbc3bf0:
                events.append(('duration', vm.read_i(sp + 4)))
                ret(0, 8)
            elif pc == 0xc5ba03:
                ret(vm.read_i(sp + 4))
            elif pc == 0x4a8e70:
                ret(controlled)
            elif pc == 0x45a270:
                ret(cooling)
            elif pc == 0x92b830:
                ret(roll)
            elif pc == vm.code + 0xb2c:
                ret(int(vm.read_i(sp + 4) == 0x11), 4)
            elif pc == vm.code + 0xc28:
                ret(vm.actor)
            elif pc == vm.code + 0xd40:
                ret(hp)
            elif pc == vm.code + 0xf0c:
                events.append(('hp', vm.read_i(sp + 4)))
                ret(1, 12)

        vm.cpu.hook_add(UC_HOOK_CODE, hook)
        for kind in range(18):
            events.clear()
            vm.write_i(status + 0x54, 10013)
            vm.call(0x5a7b40, [target, kind, status, 0], worn)
            self.assertEqual(vm.read_i(status + 0x54), 8511 if kind in (3, 8, 15) else 10013)
            vm.write_i(status + 0x54, 10013)
            vm.call(0x59fe60, [target, status, kind, 0], worn)
            self.assertEqual(vm.read_i(status + 0x54), 5006 if kind == 2 else 10013)
        for controlled, cooling, roll in ((0, 0, 0), (1, 1, 0), (1, 0, 1), (1, 0, 2), (1, 0, 3)):
            events.clear()
            vm.write_i(status + 0x18, 0)
            for address in (0x5a7c10, 0x5a0850):
                vm.call(address, [target, 0, 0, 0, status], worn)
            expected = []
            if controlled and not cooling:
                if roll < 2:
                    expected.append(('hp', 805))
                if roll < 3:
                    expected.append(('duration', 30000))
            self.assertEqual(events, expected)
        events.clear()
        roll = 0
        vm.write_i(status + 0x18, 1)
        vm.call(0x5a0850, [target, 0, 0, 0, status], worn)
        self.assertEqual(events, [])

    def test_animation_frames(self):
        """按 19 个 OBJ 的相对路径与六件称号的动画取帧，直接解码项目 NPK 中的像素。"""
        from equipment_effect_resources import dependencies
        from reference_npk import read_index, parse_img, decode_pixels, filename_key
        from reference_ani import parse
        from reference_pvf import Archive
        dest = ROOT / 'dnf-client'
        objects = (48063, 48032, 48058, 44002, 40008, 30054, 40002, 20011, 20013,
                   42003, 42004, 42005, 42006, 48065, 48066, 48067, 48068, 48069, 48081)
        _, files, missing = dependencies(dest, object_ids=objects)
        self.assertFalse(missing)
        paths = {p for p in files if p.endswith('.ani')}
        with (OUT / 'equipment-factory.tsv').open(encoding='utf8') as f:
            for row in csv.DictReader(f, delimiter='\t'):
                if row['表现来源'].startswith('称号 '):
                    ani = row['表现来源'].split('、')[0].split(' ', 1)[1]
                    paths.add((Path(row['EQU']).parent / ani).as_posix().lower())
        archive = Archive.open(dest / 'Script.pvf')
        frames = {}
        for path in sorted(paths):
            animation = parse(archive.read(path))
            for frame in animation.get('frames', []):
                if frame['image_frame'] is None:
                    continue
                image = animation['image_paths'][frame['image_path_index']]['text']
                name = 'sprite/' + image.lower().replace(chr(92), '/')
                frames.setdefault(name, set()).add(frame['image_frame'])
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        count = 0
        self.assertEqual((len(files), len(paths), len(frames)), (63, 43, 20))
        for pack in (dest / 'ImagePacks2').glob('*.npk'):
            with pack.open('rb') as stream:
                for entry in read_index(stream, pack.stat().st_size, key):
                    path = entry['path'].lower().replace(chr(92), '/')
                    if path not in frames:
                        continue
                    stream.seek(entry['offset'])
                    data = stream.read(entry['bytes'])
                    img = parse_img(data)
                    for index in frames.pop(path):
                        decode_pixels(data, img, index)
                        count += 1
            if not frames:
                break
        self.assertFalse(frames)
        self.assertEqual(count, 236)

    def test_client(self):
        """真实目录、投影、事件边界与双端 NUDP。显式核验每个用例，避免空跑。"""
        result = subprocess.run(
            ['cargo', 'test', '--locked', '--offline', '-p', 'dnf-client', '--lib',
             '--', 'dungeon::equipment::tests::', 'equipment_duel_replay', '--include-ignored', '--test-threads=1'],
            cwd=ROOT, stdout=subprocess.PIPE, encoding='utf8', timeout=1800)
        self.assertEqual(result.returncode, 0, result.stdout)
        print(result.stdout, flush=True)
        self.assertIn('team_render::equipment_duel_replay ... ok', result.stdout)
        for test in ('levels', 'registrations', 'sets', 'party', 'king', 'target_callbacks',
                     'recovery_and_wear', 'specialized_equipment'):
            self.assertIn(f'equipment::tests::native::{test} ... ok', result.stdout)


if __name__ == '__main__':
    unittest.main()
