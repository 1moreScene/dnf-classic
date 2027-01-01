"""比较本地 60 版的技能表、隔离执行的整数运算、Rust 控制端和接收端。"""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import unittest

from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_physics_exe import OriginalPhysics

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'tools'))
from swordman_evidence import Archive, OUT, build, decode, sha


def native_wear(machine, base, reduction, multiplier):
    """从 780F13 或 780F2F 执行到返回前，跳过外部实例查询，保留全部有符号截断。"""
    cpu = machine.cpu
    cpu.reg_write(UC_X86_REG_ESI, base)
    cpu.reg_write(UC_X86_REG_EDI, machine.obj)
    cpu.reg_write(UC_X86_REG_ESP, machine.vector)
    machine.write_i(machine.obj + 0x3b70, multiplier or 0)
    machine.write_i(machine.obj + 0x3b74, reduction)
    cpu.emu_start(0x780f2f if multiplier is None else 0x780f13, 0x780f52, count=40)
    return cpu.reg_read(UC_X86_REG_EAX)


def native_learning(machine, start, value, adjustment):
    """91D180、91D1B0 共用两个整数参数，直接执行原返回路径。"""
    cpu = machine.cpu
    stack = machine.vector
    cpu.reg_write(UC_X86_REG_ESP, stack)
    for i, n in enumerate((0x401000, value, adjustment)):
        machine.write_i(stack + 4*i, n)
    cpu.emu_start(start, 0x401000, count=120)
    return cpu.reg_read(UC_X86_REG_EAX)


class Swordman(unittest.TestCase):
    """仅普通地下城。原客户端和服务器不参与运行。"""

    def test_ghost_layers(self):
        """执行 CNGhost 和 CNEpidemicRasaCreater 原调用点，记录动作下标、层号和地面标记。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EIP
        m = OriginalPhysics()
        m.write_i(m.obj, m.table)
        m.write_i(m.obj + 0xf4, m.owner)
        for i in range(6):
            m.write_i(m.owner + i * 4, i)
        hook = m.code + 0x400
        m.write_i(m.table + 0x104, hook)
        m.cpu.mem_write(hook, bytes([0xc2, 40, 0]))
        rows = []

        def attach(cpu, address, size, data):
            """只截取 +104 的十个栈参数，不替代调用方的选择逻辑。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            rows.append(tuple(m.read_i(stack + i * 4) for i in (2, 1, 6)))

        m.cpu.hook_add(UC_HOOK_CODE, attach, begin=hook, end=hook)
        for start, end, expected in [
            (0x6414b0, 0x641555, [(0, 2, 0), (1, 1, 0), (2, 1, 1), (3, 2, 1)]),
            (0x640796, 0x6407bc, [(4, 2, 1)]),
            (0x6407f1, 0x640817, [(5, 2, 1)]),
            (0x63eb30, 0x63eb95, [(3, 2, 0), (4, 3, 0)]),
            (0x63ed55, 0x63ed88, [(0, 1, 1)]),
            (0x63f220, 0x63f248, [(1, 1, 1)]),
            (0x63f28a, 0x63f2b2, [(2, 1, 1)]),
        ]:
            rows.clear()
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
            m.cpu.reg_write(UC_X86_REG_ESP, m.vector)
            m.cpu.emu_start(start, end, count=140)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
            self.assertEqual(rows, expected)

    def test_ghost_alpha(self):
        """执行两种对象的绘制前回调，保留 BC7400 插值、截断及 AD79D0 掩码写入。"""
        from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_FPCW
        m = OriginalPhysics()
        m.write_i(m.obj + 0xf4, m.table)
        for i in range(6):
            m.write_i(m.table + 4*i, m.owner + 0x200*i)
        # 替换外部更新、时钟读取和 ANI 取帧，保留两个循环各自选择的实际槽位。
        m.cpu.mem_write(0x4abd50, b'\xc3')
        m.cpu.mem_write(0xadabe0, b'\xc3')
        m.cpu.mem_write(0xbc3b90, b'\x8b\x01\xc3')
        m.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        for entry, phase_offset, begin, slots in [
            (0x640580, 0x894, 0x888, (0, 1)), (0x63eba0, 0x88c, 0x87c, (3, 4))
        ]:
            for i, t in enumerate((1040, 19680, 20000)):
                m.write_i(m.obj + begin + 4*i, t)
            for phase, now, alpha in [(0, 0, 0), (0, 660, 114), (1, 8000, 180),
                                      (2, 19800, 112), (2, 20000, 0)]:
                m.write_i(m.obj + 0x50, now)
                m.write_i(m.obj + phase_offset, phase)
                colors = [m.owner + 0x200*i + 0x88 for i in range(6)]
                for address in colors:
                    m.write_i(address, 0xffabcdef)
                m.write_i(m.vector, m.stop)
                m.cpu.reg_write(UC_X86_REG_ESP, m.vector)
                m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
                m.cpu.emu_start(entry, m.stop, count=400)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
                self.assertEqual([m.read_i(a) & 0xffffffff for a in colors],
                                 [((alpha if i in slots else 255) << 24) | 0xabcdef for i in range(6)])

    def test_hundred_sword_frame_audio(self):
        """按原 ANI 帧号核对暴风式主体、特效、被动对象三类声音均已挂载。"""
        from reference_ani import parse
        root = ROOT / 'dnf-client'
        pvf = Archive.open(root / 'Script.pvf')
        manifest = json.loads((root / 'swordman-skill-audio.json').read_bytes())
        for path, index, tag in (
            ('character/swordman/animation/hundredswordfinish.ani', 2, 'SM_BLOOD_RAVE_ATK'),
            ('character/swordman/effect/animation/hundredsword/finishslash.ani', 0, 'W_MOVING_ATK_FIN'),
            ('passiveobject/character/swordman/animation/hundredswordhit.ani', 1, 'W_WEAPON_DRIVE'),
        ):
            with self.subTest(path=path):
                frame = parse(pvf.read(path))['frames'][index]
                self.assertEqual([p['value']['value']['text'] for p in frame['parameters']
                                  if p['tag'] == '[PLAY SOUND]'], [tag])
                self.assertIn(tag, manifest['tags'])

    def test_flip_frames(self):
        """执行 4BA080 和 AD8030，检查全部帧以及已选帧的缓存，未选帧保持原值。"""
        m = OriginalPhysics()
        frames = m.owner
        m.write_i(m.obj + 0x60, frames)
        m.write_i(m.obj + 0x64, frames + 3 * 0x8c)
        for current, flip in [(-1, 3), (1, 1), (2, 2), (0, 3), (0, 0)]:
            m.write_i(m.obj + 0xf8, current)
            m.write_i(m.obj + 0xc0, -1)
            m.write_i(m.vector, m.stop)
            m.write_i(m.vector + 4, flip)
            m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
            m.cpu.reg_write(UC_X86_REG_ESP, m.vector)
            m.cpu.emu_start(0x4ba080, m.stop, count=400)
            self.assertEqual([m.read_i(frames + i*0x8c + 0x54) for i in range(3)], [flip]*3)
            self.assertEqual(m.read_i(m.obj + 0xc0), flip if current >= 0 else -1)

    def test_steel_learning(self):
        """独立执行原 SP 和等级修正，并检查原 NPC 的职业表。"""
        machine = OriginalPhysics()
        self.assertEqual([native_learning(machine, 0x91d180, n, 200) for n in (25, 30)], [49, 59])
        self.assertEqual(native_learning(machine, 0x91d1b0, 20, 4), 24)
        pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
        text = ' '.join(decode(pvf.read('npc/albert.npc'))[1].split())
        self.assertIn('[skill] `[swordman]` 7 31 41 50 [/skill]', text)

    def test_sources(self):
        """核对同版映像、技能适合度、实际音频和原虚表。"""
        evidence = build()
        self.assertEqual(evidence, json.loads(OUT.read_bytes()))
        self.assertEqual(evidence['overdrive'], 38)
        self.assertEqual(evidence['virtual']['0x27c'], '0x783f90')
        self.assertEqual(evidence['virtual']['0x650'], '0x780ed0')
        self.assertEqual(evidence['hitback_end'], 0x7885e9)
        # 比对全部武器、取剑顺序、主体下标、图层数量及深度，含未启用的 -1。
        src = (ROOT/'crates/game/src/jobs/swordman/weapon_master/hundred/mod.rs').read_text('utf8')
        for name, address in [('WEAPONS', '0xdea130'), ('ORDER', '0xdea190'), ('MOTION', '0xdea1f0'),
                              ('COUNT', '0xdea208'), ('DEPTH', '0xdea220')]:
            with self.subTest(table=name):
                initializer = src.split('const ' + name + ':', 1)[1].split('=', 1)[1].split('];', 1)[0]
                values = re.findall(r'-?\d+', initializer.replace('[-1; 4]', '[-1,-1,-1,-1]'))
                self.assertEqual([int(v) & 0xffffffff for v in values], evidence['tables'][address])
        rays = src.split('const RAYS:', 1)[1].split('=', 1)[1].split('];', 1)[0]
        values = [int(v) for v in re.findall(r'-?\d+', rays)]
        self.assertEqual([v for i, v in enumerate(values) if i % 3 != 2], evidence['tables']['0xdea280'])
        self.assertEqual(values[2::3], evidence['tables']['0xdea2b8'])
        # 避免转职、觉醒和偷学项从复核表中漏掉或重复，名称取同版脚本。
        page = (ROOT/'docs/pvf-script/swordman.md').read_text('utf8')
        reviewed = re.findall(r'^\| (\d+) \| ([^|]+) \| [0-9A-F]{6}', page, re.M)
        self.assertCountEqual(reviewed, [(key, data['name'])
            for group in ('base', 'skills', 'steal')
            for key, data in evidence[group].items() if int(key) < 169])
        self.assertEqual(len(evidence['base']), 45)
        self.assertEqual({int(key) for key in evidence['base'] if int(key) < 169},
                         {1, 5, 8, 11, 12, 13, 14, 15, 16, 17, 20, 25, 26, 28, 45, 46, 48, 58, 59, 64, 65, 77})
        self.assertEqual(set(evidence['shared']), {'172'})
        self.assertEqual(set(evidence['steal']), {'31', '32', '41', '50'})
        self.assertEqual({int(key) for key in evidence['skills']},
                         {3, 4, 7, 9, 27, 33, 37, 38, 39, 49, 67, 68, 69, 72, 73, 86, 91, 94})
        manifest = json.loads((ROOT/'dnf-client/swordman-skill-audio.json').read_bytes())
        self.assertEqual(set(manifest['roots']), {'SM_OVERDRIVE', 'BUFF_OVERDRIVE', 'AUTO_GUARD',
                      'CHASERP_HIT', 'R_DRAWING_SWORD_HIT',
                      'SM_BLOOD_RAVE_ATK', 'W_MOVING_ATK_FIN', 'W_WEAPON_DRIVE',
                      'SKYRADE_SWING', 'SAJAHU_SPREAD', 'THRUST_BEAMS', 'SM_TRIPLE1', 'SM_TRIPLE2', 'SM_TRIPLE3',
                      'SWD_GUARD', 'SM_GUARD', 'SWD_GUARDED', 'SM_UPPERSLASH_ADD',
                      'SM_BAL_READY', 'SM_BAL_SHOT', 'SM_CHARGE_CRASH', 'SM_CHARGE_CRASH_UP',
                      'SM_CHARGE_CRASH_DOWN', 'CCRASH_MOVING', 'CCRASH_GET', 'CCRASH_CRASH', 'JAKYEOL_SWING',
                      'SM_MENGRYONG_START', 'SM_MENGRYONG_FIN', 'R_SM_MENGRYONG', 'MENGRYOUNG_ATK',
                         'SM_HITBACK', 'MOON_ATK_01', 'SM_MOON_ATK', 'MOON_ATK_02', 'SM_FULLMOON_ATK',
                         'SM_HOANYOUNG_START', 'R_SM_HOANYOUNG', 'SM_HOANYOUNG_FIN',
                         'HOANYOUNG_WAVE', 'HOANYOUNG_HIT', 'R_SQUARESWDC_HIT', 'R_W_MOVING_ATK', 'R_SLESSSWDA_HIT',
                         'W_GET_SPIRITS', 'W_SPIRITS_FLASH', 'W_WEAPON_MOVING', 'SM_GORECROSS', 'R_TSLASH', 'R_GORECROSS_HIT',
                         'HADOUKEN', 'FLAMES_HIT', 'SM_BOONGSAN',
                         'GHOST_SAYA', 'SM_GHOST_SAYA', 'WAVE_HIT',
                         'SM_ICEWAVE', 'SM_FIREWAVE', 'ICEWAVE_CREATE', 'G_ICEWAVE_MOVING', 'R_SLASH_HIT',
                         'GHOST_BREMEN', 'SM_GHOST_BREMEN', 'SM_GUE_CHARGE', 'AIR_SWORD_READY',
                         'SM_SURA_JINGONG', 'SM_JINGONG', 'AIR_SWORD', 'BLOODR_GET', 'BLOOD_SUCK',
                         'BLOODR_FIRE', 'FIRE_PILLAR_HIT', 'GHOSTSLASH_CHARGE_END', 'GHOSTSLASH_CRY',
                         'GHOST_KAJAN', 'SM_GHOST_KAZHAN', 'SM_YEOLPA_UP', 'SM_YEOLPA_DOWN',
                         'UPPER_SLASH_02', 'YEOLPA_WIND', 'YEOLPA_WIND_HIT',
                         'ASTORM_HIT_FIRE', 'BLOODYR_BLACKHOLE_LOOP', 'BLOOD_CIRCLE_CREATE',
                         'BUFF_CONGESTION', 'B_FIRE_COLUMN_LOOP', 'B_FIRE_EXPLOSION',
                         'B_FIRE_EXPLOSION_READY', 'B_START', 'DRAWING_SWORD', 'FIRE_PILLAR_UP',
                         'FLENSE_FLASH', 'FLENSE_GET', 'FLENSE_SUCK', 'MINERALSWDC_HIT_01',
                         'OUTRAGE_CRASH', 'OUTRAGE_READY', 'OUTRAGE_SWING', 'SACRIFICE_BEGIN',
                         'SM_BLOOD_CAST', 'SM_BLOOD_RAVE_STORM', 'SM_CONGESTION', 'SM_FLENSE',
                         'SM_MUSSANG_START', 'SM_SACRIFICE_CAST',
                         'ASTORM_HIT_LIGHT', 'A_DARK', 'A_EYE_FLASH', 'A_FINISH',
                         'A_FIREWAVE', 'A_GLASS_BREAK', 'A_ICEWAVE', 'A_WHEEL',
                         'A_WHEEL_CREATION', 'A_WHEEL_HIT', 'A_WING_CREATION', 'BECK_HIT',
                         'BL_SHELL_HIT', 'BOODONG_BALL', 'BOODONG_CIRCLE_LOOP', 'BOODONG_EXPLOSION',
                         'BUDD_LIGHTBALL', 'BUFF_MOONCURTAIN', 'FIRE_EXPLOSION_CREATE', 'GHOST_BALL',
                         'GHOST_DRIVE_BREMEN', 'GHOST_DRIVE_HIT', 'GHOST_DRIVE_KHAZAN', 'GHOST_DRIVE_SAYA',
                         'HOOP_SHIELD', 'JAKYEOL_FLASH', 'JAKYEOL_HIT', 'JAKYEOL_LAND',
                         'KALA_ATK_12', 'KALA_ATK_3', 'KALA_READY', 'KALA_SUMMON',
                         'KALA_THROW', 'KEIGA_ATK', 'KEIGA_IN', 'KEIGA_OUT',
                         'KEIGA_SHIELD_LOOP', 'KEIGA_SUMMON', 'KEIGA_SHIELD_SUMMON', 'KILL_WAVE_LOOP', 'MUSSANG_ATK_01',
                         'MUSSANG_ATK_02', 'QUAKE_WAVE_LOOP', 'R_BOODONG_HIT', 'R_GHOSTRUN_HIT',
                         'SM_BOODONG_EXLPOSION', 'SM_BOODONG_START', 'SM_GHOSTSTEP', 'SM_HOANYOUNG_02',
                         'SM_JAKYEOL_WAVE_01', 'SM_JAKYEOL_WAVE_02', 'SM_KALRA_01', 'SM_KALRA_02',
                         'SM_KALRA_ATK', 'SM_KALRA_FIN', 'SM_KEIGA', 'SM_KILL_WAVE',
                         'SM_MOON_CURTAIN', 'SM_MUSSANG_STRONG', 'SM_MUSSANG_WEAK', 'SM_RASA',
                         'SM_RETURN_DISK', 'SM_STONE_SHOWER', 'SM_WAVE_CARVING', 'S_BLASHU_ENTER',
                         'S_BLASHU_OUT', 'S_BLASHU_SCREAM', 'S_LAND', 'S_SWAMP',
                         'S_SWAMP_CREATION', 'WAVE_CARVING', 'WAVE_CARVING_END', 'WAVE_CARVING_GET',
                         'WAVE_CARVING_LOOP'})
        # 7893D5 的调用字面量和 audio.xml 中的 UPPER_SLASH_01 不同。
        self.assertEqual(manifest['missing_roots'], ['FLENSE_CHARGE', 'SACRIFICE_CURED', 'UPPER_SLASH01'])
        for package in manifest['packages']:
            self.assertEqual(sha((ROOT/'dnf-client'/package['path']).read_bytes()), package['sha256'])

    def test_thrust_audio(self):
        """五类武器分别空挥和命中，独立混音武器、剑气与受击请求。"""
        output = subprocess.check_output(
            ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-client', '--lib', 'swordman_thrust_audio'],
            cwd=ROOT, text=True, encoding='utf8')
        self.assertIn('swordman_thrust_audio ... ok', output)

    def test_render(self):
        """用正式角色层和本地 NPK 离屏绘制，不打开游戏窗口。"""
        output = subprocess.run(
            ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-client', '--lib', 'swordman_render'],
            cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True, encoding='utf8').stdout
        self.assertIn('swordman_render ... ok', output)
        self.assertIn('swordman_render_ashen_fork ... ok', output)
        self.assertIn('swordman_render_jump_chain ... ok', output)
        self.assertIn('swordman_render_ghost_fields ... ok', output)
        self.assertIn('swordman_render_asura_waves ... ok', output)

    def test_vane_apc(self):
        """用实际地图 APC 和裂波斩动画验证最远接触、落空、抓取、直击与解抓。"""
        output = subprocess.run(
            ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-client', '--lib', 'swordman_vane_apc'],
            cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True, encoding='utf8').stdout
        self.assertIn('swordman_vane_apc ... ok', output)
        self.assertIn('swordman_vane_apc_attacks_player ... ok', output)
        self.assertIn('swordman_vane_apc_peer ... ok', output)

    def test_battle(self):
        """逐级读普通表。不同攻击列和暴击列经真实属性重算后对比，磨损直接对比原指令。"""
        output = subprocess.run(
            ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib', 'swordman_',
             '--', '--nocapture', '--test-threads=1'], cwd=ROOT, check=True, stdout=subprocess.PIPE,
            text=True, encoding='utf8', env=dict(os.environ, DNF_SWORDMAN_COMPARE='1')).stdout
        for name in ('swordman_critical_defense', 'swordman_auto_guard', 'swordman_buff_lifetime',
                     'swordman_hit_back', 'swordman_overdrive', 'swordman_moonlight', 'swordman_khazan',
                     'swordman_wave_hop', 'swordman_gore', 'swordman_vane_target', 'swordman_field_layers',
                     'swordman_illusion', 'swordman_hundred', 'swordman_illusion_input', 'swordman_hundred_input',
                     'swordman_stolen_casts', 'swordman_grand_wave', 'swordman_blood_lust',
                     'swordman_steal_learning', 'swordman_grand_charge', 'swordman_draw_tail', 'swordman_thrust_input',
                     'swordman_charge_crash_input', 'swordman_cancel_input', 'swordman_equipment_buff'):
            self.assertIn(name, output)
        values = [json.loads(line) for line in re.findall(r'swordman (\[.*?\])', output)]
        pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
        skills = json.loads(OUT.read_bytes())['skills']

        def rows(index):
            """从首段等级表逐行取整，避免复用 Rust 的表转置逻辑。"""
            text = decode(pvf.read(skills[str(index)]['path']))[1]
            width, *v = map(int, text.split('[level info]', 1)[1].split('[/level info]', 1)[0].split())
            return [v[n:n+width] for n in range(0, len(v), width)]

        machine = OriginalPhysics()
        # 原 79A425..79A43C 整除后，按 43F720 → BC7400 与 C5C294 的结果核对伤害。
        charges = [json.loads(line) for line in re.findall(r'charge (\[.*?\])', output)]
        self.assertEqual(len(charges), 30)
        for base, speed, elapsed, low, high, damage, full in charges:
            machine.write_i(machine.obj + 0x3bac, base)
            machine.cpu.reg_write(UC_X86_REG_ESI, machine.obj)
            machine.cpu.reg_write(UC_X86_REG_EAX, speed)
            machine.cpu.emu_start(0x79a425, 0x79a43c, count=10)
            limit = machine.read_i(machine.obj + 0x3bac)
            self.assertEqual(full, elapsed >= limit)
            for i, value in enumerate((machine.stop, low, high, elapsed, limit)):
                machine.write_i(machine.vector + 4*i, value)
            machine.cpu.reg_write(UC_X86_REG_ESP, machine.vector)
            machine.cpu.emu_start(0x43f720, machine.stop, count=150)
            self.assertEqual(damage, machine.cpu.reg_read(UC_X86_REG_EAX))
        expected = []
        for level, (buff, passive) in enumerate(zip(rows(38), rows(39)), 1):
            if level > skills['38']['limit']:
                break
            expected.append([level, buff[2], buff[3], native_wear(machine, 8, passive[0], None),
                             native_wear(machine, 8, passive[0], buff[1])])
        self.assertEqual(values, expected)


if __name__ == '__main__':
    unittest.main()
