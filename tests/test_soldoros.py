"""对照本机原始指令、可靠组队命中和正式频道的快捷栏提交。"""
from contextlib import closing
import mysql_database
import struct
import subprocess
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EIP

from reference_equipment_skill_data_exe import OriginalEquipmentSkillData
from reference_item_move_exe import OriginalItemMove
from reference_skill_exe import OriginalSkills, SOURCES
from equipment_fields_evidence import Archive, ROOT, fields
from test_dungeon_session import gate_events
import test_item_move as moves


class Soldoros(unittest.TestCase):
    """原版计算与客户端结果分别断言，不通过项目公式生成参考值。"""

    def test_original(self):
        """执行实际穿入、到期、去重、状态撤销与卸下回调。库存、容器、时钟和状态消费由夹具提供。"""
        vm = OriginalSkills()
        worn, bag = vm.allocate(0x930), vm.allocate(128)
        vm.write_i(worn, 0xd3d384)
        vm.write_i(0x20c5000 + 4 * 9, worn)
        vm.protect(worn + 0x170 + 0x90, 612)
        vm.write_i(0x108c6f4, bag)
        vm.protect(bag + 0x10, 10)
        vm.write_i(bag + 0x20, bag + 0x30)
        status, table = vm.allocate(0xd8), vm.allocate(0xb0)
        vm.write_i(status, table)
        for n in (0, 0x9c, 0x98, 0x50):
            vm.write_i(table + n, vm.code + 0xb00 + n)
        output = []

        def hook(cpu, address, size, data):
            """只提供外部对象和容器写入，保留原版比较、遍历和浮点截断。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            this = cpu.reg_read(UC_X86_REG_ECX)

            def ret(value=0, pop=0):
                """按原调用约定返回给装备回调。"""
                cpu.reg_write(UC_X86_REG_EAX, value)
                cpu.reg_write(UC_X86_REG_EIP, vm.read_i(sp))
                cpu.reg_write(UC_X86_REG_ESP, sp + 4 + pop)

            if address == 0xc5ba03:
                ret(vm.read_i(sp + 4))
            elif address == 0x407070:
                if not vm.read_i(this + 4):
                    items = vm.allocate(24)
                    vm.write_i(this + 4, items)
                    vm.write_i(this + 8, items)
                    vm.write_i(this + 12, items + 24)
                cursor = vm.read_i(this + 8)
                vm.write_i(cursor, vm.read_i(vm.read_i(sp + 4)))
                vm.write_i(this + 8, cursor + 4)
                ret(0, 4)
            elif address == 0x4f7900:
                ret(vm.actor)
            elif address == 0xc5abe3:
                ret()
            elif address == vm.code + 0xb9c:
                output.append('clear')
                ret()
            elif address == vm.code + 0xb98:
                output.append(struct.unpack('<iif', cpu.mem_read(sp + 4, 12)))
                ret(0, 12)
            elif address == vm.code + 0xb50:
                output.append('apply')
                ret(1, 28)
            elif address == vm.code + 0xb00:
                output.append('delete')
                ret(0, 4)

        vm.cpu.hook_add(UC_HOOK_CODE, hook)
        vm.call(vm.read_i(0xd3d384 + 0xdc), [], worn)
        self.assertEqual(vm.read_i(worn + 0x808), 500)
        vm.write_i(worn + 0x920, status)
        for slot, kind in enumerate([5, 0, 0, 1, 3, 4, 2, 5], 2):
            item = vm.allocate(0x930)
            vm.write_i(bag + 0x30 + 4 * slot, item)
            vm.write_i(item, 0xd29dfc)
            vm.write_i(item + 0x54, int(slot != 7))
            vm.protect(item + 0x128, kind)
        for now, count, events in [
            (499, 0, []), (500, 4, ['clear', (4, 0, 244.), 'apply']),
            (1017, 4, []), (1516, 4, []), (1517, 6, ['clear', (4, 0, 367.), 'apply']),
            (2017, 0, ['clear']),
        ]:
            if now == 1516:
                vm.write_i(vm.read_i(bag + 0x30 + 4 * 7) + 0x54, 1)
                vm.protect(vm.read_i(bag + 0x30 + 4 * 4) + 0x128, 5)
            if now == 2017:
                vm.cpu.mem_write(bag + 0x30 + 4 * 3, bytes(24))
            vm.write_i(0x20c7020, now)
            vm.call(0x459df0, [], worn)
            self.assertEqual(vm.read_i(worn + 0x91c), count)
            self.assertEqual(output, events)
            output.clear()
        vm.call(vm.read_i(0xd3d384 + 0xe0), [], worn)
        self.assertEqual(output, ['delete'])
        self.assertEqual([vm.read_i(worn + k) for k in (0x804, 0x808, 0x920)], [0, 0, 0])

    def test_fast_equip(self):
        """实际 EQU 与技能等级行经过原版 89C230、562690 和穿戴冷却取值。"""
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        equ = {k: v for k, v, _ in fields(pvf.read(
            'equipment/character/swordman/weapon/hsword/n_sswd_soldros.equ'))}
        skl = {k: v for k, v, _ in fields(pvf.read('skill/swordman/fastequip.skl'))}
        tokens = [int(t) if t.isdigit() else t for t in equ['[skill data up]']]
        rule, = OriginalEquipmentSkillData().evaluate(tokens)
        rule['source'] = SOURCES[rule['source']]
        slots = [dict(equipment=[], appendage=[]) for _ in range(23)]
        slots[9]['equipment'] = [rule]
        vm = OriginalSkills()
        vm.protect(vm.skill + 8, 37)
        vm.protect(vm.skill + 0x31c, 1)
        vm.write_vector(vm.skill + 0x23c, [[int(skl['[level info]'][1])]], 16,
                        lambda at, values: vm.write_vector(at, values, 8, vm.protect))
        vm.configure_owner(dict(chain=dict(job=0, mode=3, slots=slots, ai=None),
                                skill_mp_multiplier=1, weapon_multipliers=[1]*4,
                                cool_time_multiplier=1))
        value = vm.call(0x562690, [0, 1, vm.actor, -1, -1, 13, 0, 0])
        self.assertEqual(value, 74)
        self.assertEqual(OriginalItemMove().wear_time(9, int(equ['[cool time]'][0]), 1, value)[0], 7400)

    def test_client(self):
        """锁定洛兰战斗和组合穿戴用例，避免筛选名变动导致空跑。"""
        result = subprocess.run(
            ['cargo', 'test', '--locked', '--offline', '-p', 'dnf-client', '--lib',
             'dungeon::equipment::tests::soldoros', '--', '--test-threads=1', '--nocapture'],
            cwd=ROOT, stdout=subprocess.PIPE, encoding='utf8', timeout=1200)
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn('3 passed', result.stdout)

    def test_session(self):
        """宽屏离屏回放通过真实 TCP 穿戴、拖入、移回，检查本人武器攻击和疾影手。"""
        session = moves.ItemMoveSession()
        session.setUp()
        self.addCleanup(session.tearDown)
        session.seed([(0, 3, 27095, 123, 25, b'', 0), (0, 9, 27000, 456, 12, b'', 0),
                      (0, 10, 27300, 456, 12, b'', 0)]).close()
        with closing(mysql_database.Session(session.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=55,grow_type=1')
            db.execute('DELETE FROM character_skills WHERE skill_id=37')
            db.execute('INSERT INTO character_skills SELECT character_id,37,1 FROM characters')
        sync = dict(type='wait_server')
        events = gate_events() + [dict(type='click', control='worldmap-start'), sync,
                                  dict(type='tick', milliseconds=1000), sync,
                                  dict(type='tick', milliseconds=2400),
                                  moves.key('Digit1', True), moves.key('Digit1', False), sync,
                                  dict(type='key', key='I')]
        for i, step in enumerate([0, 1, 2, -1, -2]):
            if step:
                inventory = (318 + 30 * abs(step), 220)
                quick = (68 + 30 * abs(step), 455)
                events += moves.drag(inventory, quick) if step > 0 else moves.drag(quick, inventory)
            events += [dict(type='tick', milliseconds=1200), sync, dict(type='checkpoint', name=str(i))]
        frames = session.ui(events, 'soldoros')[0]['checkpoints']
        for i, expected in enumerate([612, 673, 734, 673, 612]):
            frame = frames[str(i)]
            self.assertEqual(frame['dungeon']['equipment_cool_times']['9'][0], 7400)
            attrs = frame['active_character']['status']['attributes']
            self.assertEqual([a['base'] for a in attrs['weapon_attack']], [expected, 461])


if __name__ == '__main__':
    unittest.main()
