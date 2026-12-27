"""原版战斗法师的成长列、莎兰技能、武器消耗和指令运算。"""
import hashlib
import json
import re
import sys
import unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows
from reference_mage_exe import level_columns, static_columns
from reference_skill_exe import OriginalSkills
from reference_pvf import Archive
from equipment_effect_evidence import registry
from mage_evidence import shield_rows

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'docs/pvf-script/evidence/battle-mage.json'
EXE = ROOT / 'raw-exe/DNF.exe'
PVF = ROOT / 'dnf-client/Script.pvf'


def numbers(text, tag):
    """只返回指定标签直接声明的数值，不向后吞掉下一标签。"""
    block = re.search(r'\[' + re.escape(tag) + r'\]([\s\d-]*)', text)
    return list(map(int, block[1].split())) if block else []


def skills(a):
    """从角色表及双层技能注册表取实际资格，单列可购买和角色自带。"""
    cls = a.read('character/mage/mage.chr').decode('cp949')
    block = cls.split('[growtype 4]')[1].split('[growtype 5]')[0]
    grants = numbers(block, 'skill')
    second = numbers(block, 'awakening skill')
    teach = a.read('npc/sharan.npc').decode('cp949').split('[skill]')[-1].split('[/skill]')[0]
    teacher = list(map(int, teach.split()[1:]))
    paths = registry(a, 'skill/skilllist.lst')
    data = dict(grants=list(zip(grants[::2], grants[1::2])), awakening=list(zip(second[::2], second[1::2])),
                skills=[], common=[])
    for entry in registry(a, paths[3]['path']):
        text = a.read(entry['path']).decode('cp949')
        caps = numbers(text, 'growtype maximum level')
        awake = numbers(text, 'second growtype maximum level')
        if not (len(caps) >= 4 and caps[3] or len(awake) >= 7 and awake[6]):
            continue
        i = entry['id']
        if sum(n > 0 for n in caps) > 1:
            data['common'].append(i)
            continue
        raw = numbers(text, 'pre required skill')
        data['skills'].append(dict(id=i, file=entry['path'], normal=caps[3], awakening=awake[6] if awake else 0,
            offered=i in teacher, price=numbers(text, 'purchase cost'), required=numbers(text, 'required level'),
            interval=numbers(text, 'required level range'), prerequisites=list(zip(raw[::2], raw[1::2])),
            fitness=numbers(text, 'skill fitness growtype'), second=numbers(text, 'skill fitness second growtype')))
    return data


def weapon_costs(a, rows):
    """逐把武器给 5631F0 和 563460 传入 CHR 系数，分别查询普通消费和有效指令优惠。"""
    m = OriginalSkills()
    mage = a.read('character/mage/mage.chr').decode('cp949')
    rates = list(map(float, re.search(r'\[weapon skill info\]([^\[]*)', mage)[1].split()))
    chain = dict(job=3, mode=0, slots=[dict(equipment=[], appendage=[]) for _ in range(23)], ai=None)
    result = []
    for row in rows:
        i = row['id']
        text = a.read(row['file']).decode('cp949')
        kind = re.search(r'\[weapon effect type\]\s*.\[(\w+)\]', text)
        mp, cd = numbers(text, 'consume MP'), numbers(text, 'cool time')
        if not mp or not cd:
            continue
        adv = numbers(text, 'skill command advantage') or [0, 0]
        data = dict(weapon_effect_type=kind[1].title() if kind else 'None',
                    command_cool_time_reduction=adv[0], command_mp_reduction=adv[1],
                    consume_mp=mp[:1], cool_time=cd[:1], static_data=[], level_info=[], consume_items=[])
        for weapon in range(5):
            owner = dict(skill_mp_multiplier=1, cool_time_multiplier=1, chain=chain,
                         weapon_multipliers=rates[weapon * 4:weapon * 4 + 4])
            for command in (False, True) if any(adv) else (False,):
                out = m.skill_case(dict(index=i, level=1, data=data, command_advantage=command, owner=owner,
                                        reads=[], now_ms=0, duration_ms=0, clocks=[], consume_maximum=2))
                result.append(dict(skill=i, weapon=weapon, command=command, mp=out['mp'], cool_time=out['cool_time']))
    return result


def native_rows():
    """执行 13、65、68、69 的原指令段。替代外部技能读值与保护字段赋值，保留插值、截断、调用约定。"""
    a = Archive.open(PVF)
    data = skills(a)
    data['shield'] = shield_rows(static_columns(a, 'skill/mage/aurashieldmastery.skl')[0])
    data.update(exe=hashlib.sha256(EXE.read_bytes()).hexdigest(), pvf=hashlib.sha256(PVF.read_bytes()).hexdigest(),
                weapon_costs=weapon_costs(a, data['skills']), attacks=[])
    m = OriginalGameWindows()
    table, actor, skill = (m.manager + v for v in (0, 0x1000, 0x6000))
    m.write(actor, table)
    m.write(table + 0x1DC, m.stop + 0x100)
    m.cpu.mem_write(m.stop + 0x100, bytes.fromhex('33c0c3'))
    for address, code in ((0x404540, '8b4424048b108911c20400'), (0x40FF90, '8b4424048b100111c20400'),
                          (0x562760, 'c21800'), (0x562690, 'c22000')):
        m.cpu.mem_write(address, bytes.fromhex(code))

    def reads(cpu, address, size, user):
        """原调用位置传入列号，读取同版通用或地下城等级行。"""
        if address in (0x562690, 0x562760):
            column = m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
            cpu.reg_write(UC_X86_REG_EAX, values[column])

    m.cpu.hook_add(UC_HOOK_CODE, reads)
    bp = m.stack-0x100
    for i, begin, end in [(13, 0x74780D, 0x74788C), (65, 0x748A5A, 0x748A8C),
                          (68, 0x748235, 0x748314), (69, 0x74528B, 0x7452BC)]:
        path = next(s['file'] for s in data['skills'] if s['id'] == i)
        limit = static_columns(a, path)[2] if i == 68 else 0
        for level in (1, 5, 20):
            values = level_columns(a, path, level)
            for ms in (0, 1, limit//2, limit-1, limit, limit+100) if limit else (0,):
                m.cpu.mem_write(m.stack-0x2000, bytes(0x2000))
                for reg, v in [(UC_X86_REG_ESI, actor), (UC_X86_REG_EDI, skill), (UC_X86_REG_EBX, 0),
                               (UC_X86_REG_EBP, bp), (UC_X86_REG_ESP, m.stack-0x1000)]:
                    m.cpu.reg_write(reg, v)
                m.write(bp-0x24, skill, level, level, skill, 0, level)
                m.write(actor+0x38A8, limit, ms)
                for off in (0x244, 0x324, 0x32C):
                    m.write(actor+off, 0)
                m.cpu.emu_start(begin, end, count=20000)
                data['attacks'].append(dict(skill=i, level=level, ms=ms, bonus=m.read(actor+0x244),
                    push=m.read(actor+0x324), lift=m.read(actor+0x32C)))
    return json.loads(json.dumps(data))


class BattleMage(unittest.TestCase):
    """测试底稿由本机归档与原版指令共同生成。"""

    def test_spear_death(self):
        """执行煌龙偃月附加对象的 HP 虚表入口，验证首击致死及后续治疗请求。"""
        m = OriginalGameWindows()
        table, actor, value = 0xDDCBCC, m.manager, m.manager + 0x100
        self.assertEqual(m.read(table + 0x50), 0x578F40)
        self.assertEqual(m.read(table + 0x1C), 0x5D7ED0)
        self.assertEqual(m.read(table + 0x34), 0x5D7EA0)
        self.assertEqual(m.read(table + 0x20), 0x5D81D0)
        m.write(actor, table)
        for initial in (0, -50):
            m.write(actor + 0x78, 0)
            for requested, expected, pending in ((80, 80, 0), (initial, 1, 1), (300, 1, 1)):
                m.write(value, requested)
                m.call(m.read(table + 0x34), actor, value, 0)
                self.assertEqual((m.read(value), m.read(actor + 0x78)), (expected, pending))

    def test_spear_attachments(self):
        """在三段真实 +104 调用处截取图层顺序、卸层位和同步位，忽略动画指针实际分配。"""
        m = OriginalGameWindows()
        table, actor, stub = m.manager, m.manager + 0x1000, m.stop + 0x100
        m.write(actor, table)
        m.write(table + 0x104, stub)
        m.cpu.mem_write(stub, bytes.fromhex('c22800'))
        args = []

        def record(cpu, address, size, user):
            """+104 已压返回地址，取其后十个原始 DWORD。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            args.append([m.read(stack + 4 * i) for i in (1, 7, 10)])

        m.cpu.hook_add(UC_HOOK_CODE, record, begin=stub, end=stub)
        for start, end in ((0x7452BC, 0x745310), (0x7457BB, 0x74581D), (0x745876, 0x7458C0),
                           (0x7453B0, 0x7453BA)):
            for reg, value in ((UC_X86_REG_ESI, actor), (UC_X86_REG_EBX, 0),
                               (UC_X86_REG_EBP, m.stack-0x400), (UC_X86_REG_ESP, m.stack-0x1000)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(start, end, count=200)
        self.assertEqual(args, [[1, 0, 1], [2, 0, 1], [3, 0, 1]] * 2 + [[1, 1, 1], [2, 0, 1]])
        self.assertEqual(m.read(actor + 0x358C), 322)

    def test_native(self):
        """原始列、武器消费、指令快照与清单均不得漂移。"""
        self.assertEqual(native_rows(), json.loads(OUT.read_text(encoding='utf8')))


if __name__ == '__main__':
    unittest.main()
