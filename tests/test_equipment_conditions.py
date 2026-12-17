"""按原注册表独立重建普通装备条件清单，并核对消费路径和 EXE 指纹。"""
import json
import struct
import subprocess
import sys
import unittest
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from equipment_effect_evidence import Archive, OUTPUT, decode, lex, machine, registry

SLOTS = {'[weapon]', '[title name]', '[coat]', '[shoulder]', '[pants]',
         '[shoes]', '[waist]', '[amulet]', '[wrist]', '[ring]'}
ACTIONS = {'[add absolute damage]', '[add absolute defense]', '[restore]', '[increase damage]',
           '[increase critical damage]', '[thorn]', '[knockback]', '[reduction]',
           '[disenchant]', '[skill levelup]'}


# 普通装备原清单按标签分七批，每批四项，顺序与汇总表一致。
BATCH_TAGS = (
    ('[active status]', 475),
    ('[add absolute damage]', 279),
    ('[add absolute defense]', 25),
    ('[attacker]', 6),
    ('[check damage]', 1),
    ('[disable pvp]', 3),
    ('[disenchant]', 6),
    ('[event attack success]', 18),
    ('[hit]', 189),
    ('[increase critical damage]', 2),
    ('[increase damage]', 15),
    ('[knockback]', 3),
    ('[module]', 8),
    ('[overkill]', 2),
    ('[reduce duration at pvp module]', 68),
    ('[reduce duration to human armor at pvp module]', 86),
    ('[reduce probability at pvp module]', 12),
    ('[reduce probability to human armor at pvp module]', 46),
    ('[reduction]', 8),
    ('[restore]', 38),
    ('[skill levelup]', 20),
    ('[skill]', 10),
    ('[stat]', 3),
    ('[target active status]', 24),
    ('[target death]', 6),
    ('[target type]', 147),
    ('[target]', 21),
    ('[thorn]', 12),
)


def declarations(archive):
    """只读有条件的普通装备，逐段保留原标签和参数，包括计件、整套及重复目标。"""
    for row in registry(archive, 'equipment/equipment.lst'):
        raw = archive.read(row['path'])
        if b'[if]' not in raw.lower():
            continue
        tokens, _, diagnostics = lex(decode(raw)[1])
        assert not diagnostics, row
        fields = []
        for t in tokens:
            if t['kind'] == 'tag':
                fields.append((t['value'].lower(), []))
            elif fields:
                fields[-1][1].append(t['value'].strip(chr(96)))
        if not any(name == '[equipment type]' and args[0] in SLOTS for name, args in fields):
            continue
        branch = None
        for name, args in fields:
            if name == '[if]':
                tests, effects = [], []
                branch = tests
            elif name == '[then]':
                branch = effects
            elif name == '[/if]':
                branch = None
            elif name == '[/then]':
                branch = None
                yield row['id'], tests, effects
            elif branch is not None:
                branch.append((name, args))


class EquipmentConditions(unittest.TestCase):
    """检查 1533 处原始记录，不用静态标签计数代替运行时断言。"""

    def test_sources(self):
        """核对同一 EXE 的范围摘要、反伤表及原版受击入口。"""
        current = machine()
        saved = json.loads(OUTPUT.read_bytes())
        for key, value in current.items():
            self.assertEqual(value, saved[key])
        self.assertEqual([int(current['tables']['0xd20514'][hex(i)], 16)
                          for i in range(0, 20, 4)], [48066, 48065, 48067, 48068, 48069])

    def test_baseline(self):
        """按每处出现位置计数，随机异常和施法目标属于重复检查，不去重。"""
        rows = list(declarations(Archive.open(ROOT / 'dnf-client/Script.pvf')))
        self.assertEqual(len(rows), 1282)
        counts = Counter()
        by_tag = Counter()
        for _, tests, effects in rows:
            casting = any(tag == '[casting]' for tag, _ in tests)
            pvp = any(tag == '[module]' and '[dungeon]' not in args for tag, args in tests)
            for tag, args in tests:
                if tag in ('[attacker]', '[target type]', '[skill]', '[target active status]',
                           '[target death]', '[overkill]'):
                    counts['命中参数'] += 1
                    by_tag[tag] += 1
                if tag in ('[hit]', '[check damage]') and not pvp:
                    counts['被击'] += 1
                    by_tag[tag] += 1
                if tag == '[event attack success]':
                    counts['攻击事件'] += 1
                    by_tag[tag] += 1
                if tag == '[disable pvp]' or (tag == '[module]' and pvp):
                    counts['模式'] += 1
                    by_tag[tag] += 1
            target = None
            for tag, args in effects:
                if tag == '[target]':
                    target = args[0]
                    if target not in ('enemy', 'myself', 'party'):
                        counts['选敌'] += 1
                        by_tag[tag] += 1
                if tag in ACTIONS:
                    counts['执行'] += 1
                    by_tag[tag] += 1
                if 'pvp module' in tag:
                    counts['修正'] += 1
                    by_tag[tag] += 1
                if target == 'enemy' and tag in ('[active status]', '[stat]'):
                    counts['怪物'] += 1
                    by_tag[tag] += 1
                    if casting:
                        counts['施法'] += 1
                        by_tag[tag] += 1
                if tag == '[active status]' and args[0] == 'any':
                    counts['随机'] += 1
                    by_tag[tag] += 1
        self.assertEqual(counts, Counter(命中参数=195, 被击=190, 攻击事件=18, 模式=11,
                                         选敌=21, 执行=408, 修正=212, 怪物=470, 施法=2, 随机=6))
        self.assertEqual(sum(counts.values()), 1533)
        self.assertEqual(len(BATCH_TAGS), 28)
        self.assertEqual(by_tag, dict(BATCH_TAGS))
        table = (ROOT / 'docs/pvf-script/generated/types/equ.md').read_text(encoding='utf8')
        descriptions = {line.split('|')[1].strip() for line in table.splitlines()
                        if '普通装备条件 · ' in line}
        for i in range(0, len(BATCH_TAGS), 4):
            with self.subTest(batch=i // 4 + 1):
                for tag, count in BATCH_TAGS[i:i + 4]:
                    self.assertEqual(by_tag[tag], count)
                    self.assertIn(tag, descriptions)

    def test_native_boundaries(self):
        """在本地映像原指令上复核持续时间取整、随机跳号和两个伤害分支的边界。"""
        from unicorn import Uc, UC_ARCH_X86, UC_MODE_32
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX
        from exe_disasm import load_pe
        raw, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
        cpu = Uc(UC_ARCH_X86, UC_MODE_32)
        for base in (0x461000, 0x46c000, 0x46d000, 0xd20000):
            cpu.mem_map(base, 4096)
            cpu.mem_write(base, raw[off(base):off(base) + 4096])
        frame = 0x200400
        cpu.mem_map(0x200000, 4096)
        cpu.reg_write(UC_X86_REG_EBP, frame)
        for total in (1, 7001, 100000):
            for rate in (50, 70, 75, 100):
                cpu.mem_write(frame - 0xc0, struct.pack('<i', rate))
                cpu.mem_write(frame - 0x18, struct.pack('<i', total))
                cpu.emu_start(0x46ceac, 0x46ced5)
                self.assertEqual(struct.unpack('<i', cpu.mem_read(frame - 0x14, 4))[0],
                                 total * (100 - rate) // 100)
        # 20131 的同次分派先眩晕后灼烧。第二个 duration 写入 -18，不覆盖 -14。
        cpu.mem_write(frame - 0x14, bytes(4))
        cpu.reg_write(UC_X86_REG_EBX, 0)
        for duration in (1500, 3000):
            cpu.reg_write(UC_X86_REG_EAX, duration)
            cpu.emu_start(0x46ce0e, 0x46ce11)
            cpu.emu_start(0x46d05b, 0x46d095)
            self.assertEqual(struct.unpack('<i', cpu.mem_read(frame - 0x14, 4))[0], 1500)
        for roll in range(16):
            cpu.reg_write(UC_X86_REG_EAX, roll)
            cpu.emu_start(0x46cf86, 0x46d040)
            self.assertEqual(struct.unpack('<i', cpu.mem_read(frame + 12, 4))[0],
                             roll if roll < 12 else roll + 2)
        for hp, damage in ((5, 5), (10, 11), (30, 29), (100, 30), (100, 31)):
            cpu.reg_write(UC_X86_REG_EAX, hp)
            cpu.reg_write(UC_X86_REG_EBX, damage)
            cpu.emu_start(0x461e29, 0x461e2d, count=2)
            from unicorn.x86_const import UC_X86_REG_EIP
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP) == 0x461dde, hp < damage)
            cpu.reg_write(UC_X86_REG_EAX, hp)
            cpu.mem_write(frame - 12, struct.pack('<f', damage))
            cpu.emu_start(0x461dc8, 0x461dde, count=7)
            scale = struct.unpack('<f', raw[off(0xd20138):off(0xd20138)+4])[0]
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP) == 0x461dde, hp * scale <= damage)

    def test_runtime(self):
        """无界面运行装备条件、实际 PVF、组队和伤害回归，拒绝零用例通过。"""
        result = subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game',
                                 '--lib', 'equipment_'], cwd=ROOT, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, encoding='utf-8', errors='replace')
        self.assertEqual(result.returncode, 0, result.stdout)
        for name in ('equipment_catalog_conditions', 'equipment_restore', 'equipment_modes',
                     'equipment_predicates', 'equipment_random_and_thorn', 'goblin_equipment_attack',
                     'goblin_equipment_receiver', 'goblin_equipment_damage', 'goblin_equipment_status_catalog',
                     'goblin_equipment_targets', 'equipment_skill_catalog', 'equipment_hit_snapshots',
                     'equipment_duration_and_probability', 'goblin_equipment_modifiers'):
            self.assertIn('::' + name + ' ... ok', result.stdout)


if __name__ == '__main__':
    unittest.main()
