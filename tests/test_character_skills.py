"""用原机器码覆盖公共技能参数、完整修正链、消耗和冷却边界。"""
from __future__ import annotations
import copy
import json
import os
from pathlib import Path
import random
import subprocess
import struct
import unittest
from unicorn import UcError
from unicorn.x86_const import UC_X86_REG_EIP
from reference_pvf import Archive
from reference_skill_exe import OriginalSkills, SOURCES
from test_pvf import ROOT, TOKEN_RE

PROBE = Path(os.environ.get('GAME_SKILL_PROBE', ROOT / 'target/town-review/debug/examples/skill_probe.exe'))


def run(cases):
    """只调用 Rust 实际公共消费者，不在 Python 中重新实现其算法。"""
    result = subprocess.run([str(PROBE)], input=json.dumps(cases).encode(), capture_output=True, timeout=30)
    if result.returncode:
        raise RuntimeError(result.stderr.decode())
    actual = json.loads(result.stdout)
    # 批量比较前先验证探针的返回条数，防止 zip 静默忽略末尾缺失的技能或模式。
    if not isinstance(actual, list) or len(actual) != len(cases):
        raise AssertionError(f'技能探针应为 {len(cases)} 个输入各返回一项结果')
    return actual


def chain():
    """提供原规定的 23 个独立槽位，避免测试数据自身发生列表别名共享。"""
    return dict(job=0, mode=0, slots=[dict(equipment=[], appendage=[]) for _ in range(23)], ai=None)


def skill_case():
    """构造完整输入记录；数值用于边界探索，不作为游戏缺省值写入实现。"""
    return dict(kind='skill', index=46, level=1, command_advantage=False,
                data=dict(static_data=[100, -250, 100, -50], level_info=[[100, 120, 150], [350, 370, 400]],
                          consume_mp=[6, 7, 8], cool_time=[2000, 2300, 2500],
                          consume_items=[dict(item=3037, first_level_amount=1, maximum_level_amount=4)],
                          linked_cooltime_skills=[], weapon_effect_type='Physical',
                          command_cool_time_reduction=5, command_mp_reduction=2),
                owner=dict(skill_mp_multiplier=1, weapon_multipliers=[1, 1, 1, 1], cool_time_multiplier=1, chain=chain()),
                reads=[[-1, 1], [0, 0], [0, 1], [1, 3], [2, 2], [4, 2147483647]],
                now_ms=100, duration_ms=2000, clocks=[99, 100, 2099, 2100, 2101], consume_maximum=3)


class CharacterSkillTests(unittest.TestCase):
    """原函数执行结果独立生成期待值，包含装备顺序和时钟回绕。"""
    @classmethod
    def setUpClass(cls):
        """加载固定哈希的私有映像及不访问操作系统的对象环境。"""
        cls.original = OriginalSkills()

    def test_level_interpolation_and_single_level_use_original_endpoint(self):
        """最大等级一选第二端点；逐等级插值保持原浮点转换与截断。"""
        cases = [dict(kind='table', range=values, maximum=maximum)
                 for values in ([6, 18], [-18, -6], [1.99, 8.01], [2147483648, -2147483648], [0, 0])
                 for maximum in (0, 1, 2, 3, 20)]
        actual = run(cases)
        for source, result in zip(cases, actual):
            with self.subTest(source=source):
                self.assertEqual(result, self.original.level_table(source))

    def test_limit_count_uses_unclamped_levels_and_zero_for_empty_table(self):
        """次数表直接读取声明整数，负数与空表不被改造成 MP 的插值或钳制行为。"""
        from reference_attack_info_exe import OriginalAttackInfo
        original = OriginalAttackInfo()
        rng = random.Random(0x4f3340)
        cases = []
        for count in range(1, 21):
            data = skill_case()['data']
            data['limit_count'] = [rng.randrange(-2147483648, 2147483648) for _ in range(count)]
            for level in range(1, count + 1):
                cases.append(dict(kind='limit', data=data, level=level, reads=[-1, *range(1, count + 1)]))
        data = skill_case()['data']
        data['limit_count'] = []
        cases.append(dict(kind='limit', data=data, level=0, reads=[-2147483648, -1, 0, 1, 999999]))
        for case, result in zip(cases, run(cases)):
            self.assertEqual(result, original.limit_counts(case))
        data['limit_count'] = [7]
        self.assertEqual(run([dict(kind='limit', data=data, level=0, reads=[-1, 0, 1, 2])]), [[None, None, 7, None]])

    def test_original_skill_declaration_blocks_flags_counts_and_duplicate_order(self):
        """原安装块直接生成期待值；重复次数表清空，未知类型保留前值，布尔声明保留整数。"""
        from reference_skill_declarations_exe import OriginalSkillDeclarations
        original = OriginalSkillDeclarations(); rng = random.Random(0x91e1b2)
        declarations = [[], [('[limit count]',[3,2,1]), ('[limit count]',[])],
                        [('[type]',['[passive]']), ('[type]',['[unknown]'])],
                        [('[type]',['[passive]']), ('[type]',['[active]'])]]
        for _ in range(80):
            rows = []
            for _ in range(rng.randrange(1,12)):
                tag = rng.choice(['[limit count]','[auto limit count reduce]','[auto cooltime apply]','[league ban]','[type]'])
                values = [rng.choice([-2147483648,-1,0,1,2,2147483647])] if tag not in ('[limit count]','[type]') else (
                    [rng.randrange(-100,101) for _ in range(rng.randrange(5))] if tag=='[limit count]' else [rng.choice(['[active]','[passive]','[unknown]'])])
                rows.append((tag,values))
            declarations.append(rows)
        cases = []
        for rows in declarations:
            text = '[maximum level]\n0\n'
            for tag, values in rows:
                text += tag + '\n' + ' '.join('`'+value+'`' if isinstance(value,str) else str(value) for value in values) + '\n'
                if tag=='[limit count]': text += '[/limit count]\n'
            cases.append(dict(kind='document', raw=list(text.encode('cp949')), job=0, mode=0))
        for rows, result in zip(declarations, run(cases)):
            expected = original.declarations(rows)
            self.assertEqual({key:result[key] for key in expected}, expected, rows)

    def test_full_modifier_chain_order_modes_jobs_sources_and_float_store(self):
        """执行原 562450 的全部槽位、槽内两来源及 AI 尾部；检查百分比先写成单精度。"""
        rng = random.Random(0x562450)
        cases = []
        for mode in (0, 4, 6, 7, 9, 10, 13, 14):
            for source in SOURCES:
                rules = chain()
                rules['mode'] = mode
                for slot in rules['slots']:
                    for key in ('equipment', 'appendage'):
                        slot[key] = [dict(job=rng.choice([0, 1, 6]), skill=rng.choice([46, 47]), index=rng.choice([0, 1]),
                                          operation=rng.choice([0, 1, -1]), amount=rng.randrange(-80, 81),
                                          source=rng.choice(SOURCES), mode=rng.choice([0, 4, 6, 9, 13, 14])) for _ in range(3)]
                rules['ai'] = [dict(job=6, skill=46, index=0, operation=1, amount=17, source=source, mode=14)]
                cases.append(dict(kind='modify', chain=rules, value=rng.choice([1, -1, 999, 16777217, 2147483647]), index=0, source=source, skill=46))
        # 三条确定可命中的有序修正：加法后百分比，与反向处理的结果不同。
        ordered = chain()
        ordered['slots'][0]['equipment'] = [dict(job=6, skill=46, index=0, operation=0, amount=7, source='ConsumeMp', mode=14)]
        ordered['slots'][0]['appendage'] = [dict(job=6, skill=46, index=0, operation=1, amount=33, source='ConsumeMp', mode=14)]
        ordered['slots'][22]['equipment'] = [dict(job=6, skill=46, index=0, operation=1, amount=-11, source='ConsumeMp', mode=14)]
        cases.append(dict(kind='modify', chain=ordered, value=101, index=0, source='ConsumeMp', skill=46))
        for source, result in zip(cases, run(cases)):
            with self.subTest(mode=source['chain']['mode'], source=source['source'], value=source['value']):
                self.assertEqual(result, self.original.modify(source))

    def test_skill_consumers_costs_tables_items_and_cool_time(self):
        """完整运行原数据读取、MP、冷却、物品和时钟函数，覆盖优惠与武器类型组合。"""
        cases = []
        for weapon in ('None', 'Physical', 'Magical'):
            for advantage in (False, True):
                for level in (1, 2, 3, 4):
                    for duration in (-1, 0, 1, 2000):
                        case = skill_case()
                        case['data']['weapon_effect_type'] = weapon
                        case['command_advantage'] = advantage
                        case['level'] = level
                        case['duration_ms'] = duration
                        case['owner'].update(skill_mp_multiplier=1.333, weapon_multipliers=[0.8, 1.05, 1.2, 0.95], cool_time_multiplier=0.87)
                        case['owner']['chain']['slots'][22]['appendage'] = [dict(job=6, skill=46, index=0, operation=0, amount=1, source='ConsumeMp', mode=14)]
                        cases.append(case)
        for owner in (None, skill_case()['owner']):
            for start in (2147483640, -2147483648):
                case = skill_case()
                case['owner'] = copy.deepcopy(owner)
                case['now_ms'] = start
                case['duration_ms'] = 20
                case['clocks'] = [2147483647, -2147483648, -2147483620]
                cases.append(case)
        for source, result in zip(cases, run(cases)):
            with self.subTest(weapon=source['data']['weapon_effect_type'], level=source['level'], duration=source['duration_ms']):
                self.assertEqual(result, self.original.skill_case(source))

    def test_single_level_consumed_item_reports_native_undefined_division(self):
        """原物品入口没有最大等级一的除零分支，Rust 明确报告该输入，不伪造数量。"""
        case = skill_case()
        case['consume_maximum'] = 1
        result = run([case])[0]
        self.assertIsNone(result['items'])
        self.assertIn('division', result['items_error'])
        with self.assertRaises(UcError):
            self.original.skill_case(case)
        self.assertTrue(0x5636d0 <= self.original.cpu.reg_read(UC_X86_REG_EIP) < 0x563840)
        case['data']['consume_items'] = []
        self.assertEqual(run([case])[0], self.original.skill_case(case))

    def test_shared_cool_time_uses_one_duration_and_ignores_missing_targets(self):
        """原 5635D0 给关联技能复用已计算的时长，重复或自引用不重新乘倍率。"""
        cases = []
        for override in (None, -1, -2, 0, 777):
            for level in (-1, 1, 2, 3, 4):
                data = skill_case()['data']
                data['linked_cooltime_skills'] = [48, 49, 48, 46, 50]
                cases.append(dict(kind='start', request=dict(level=level, multiplier=0.37, duration_override_ms=override, now_ms=2147483640),
                                  data=data, level=2, existing=[46, 48, 49, 51]))
        for case, result in zip(cases, run(cases)):
            with self.subTest(request=case['request']):
                self.assertEqual(result, self.original.start_case(case))

    def test_original_reset_cool_time_repeats_writes_and_reads_each_clock(self):
        """自动冷却 -1 分支清理自己和关联项，不能把 -1 当普通正时长或合并重复写入。"""
        rng=random.Random(0x561f10);cases=[]
        for _ in range(128):
            data=skill_case()['data'];data['linked_cooltime_skills']=rng.choices([46,48,49,50,51],k=rng.randrange(12))
            cases.append(dict(kind='reset',data=data,existing=[46,48,49,51],clocks=[rng.choice([-2147483648,2147483647,rng.randrange(-99999,99999)]) for _ in range(13)]))
        for case,actual in zip(cases,run(cases)):self.assertEqual(actual,self.original.reset_case(case))

    def test_all_source_skill_numeric_tables_and_mode_overrides(self):
        """独立词法读取全部有效 SKL 数值表，插值期待值继续由原 BC7400 和 CRT 生成。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        excluded = {'skill/fighter/dashpunch.skl', 'skill/mage/summonspiritwaterhigher.skl'}
        jobs = {'swordman': 0, 'fighter': 1, 'gunner': 2, 'mage': 3, 'priest': 4, 'atgunner': 5}
        cases = []
        paths = []
        for path in sorted(archive.by_path):
            if path.endswith('.skl') and path not in excluded and path.split('/')[1] in jobs:
                text = archive.read(path).decode('cp949')
                # 旧样例的结束标签缺失，解析器已有明确诊断；不能当成有效技能静默生成表。
                if '[level info]' in text.lower() and '[/level info]' not in text.lower():
                    continue
                cases.append(dict(kind='document', raw=list(archive.read(path)), job=jobs[path.split('/')[1]], mode=0))
                paths.append(path)
        for path in ('skill/swordman/upperslash.skl', 'skill/fighter/risingupper.skl', 'skill/mage/backstep.skl'):
            for mode in range(12):
                cases.append(dict(kind='document', raw=list(archive.read(path)), job=jobs[path.split('/')[1]], mode=mode))
                paths.append(path)
        # 公共技能编号 6 是解析器的独立分支；不是模式 6。
        cases.append(dict(kind='document', raw=list(archive.read('skill/swordman/upperslash.skl')), job=6, mode=0))
        paths.append('skill/swordman/upperslash.skl')
        actual = run(cases)
        for path, case, result in zip(paths, cases, actual):
            with self.subTest(path=path, mode=case['mode'], job=case['job']):
                expected = self.source_tables(bytes(case['raw']).decode('cp949'), case['job'], case['mode'])
                self.assertEqual(result, expected)

    def source_tables(self, text, job, mode):
        """用独立正则确定声明归属与原值，仅调用原函数完成非平凡数值运算。"""
        mode_tags = ['[dungeon]'] * 4 + ['[pvp]', '[dungeon]', '[warroom]', '[warroom]', '[dungeon]', '[pvp]', '[death tower]', '']
        tokens = [(match.lastgroup, match[0]) for match in TOKEN_RE.finditer(text) if match.lastgroup not in ('ws', 'line', 'block')]
        section = None
        maximum = 0
        mp = [0, 0]
        casting = [0, 0]
        cool = [0, 0]
        result = dict(static_data=[], level_info=[], consume_items=[], linked_cooltime_skills=[],
                      weapon_effect_type='None', command_cool_time_reduction=0, command_mp_reduction=0,
                      limit_count=[], auto_limit_count_reduce=1, auto_cooltime_apply=1, league_ban=0, skill_type='Active')
        for at, (kind, value) in enumerate(tokens):
            if kind != 'tag':
                continue
            tag = value.lower()
            if tag in mode_tags:
                section = tag
                continue
            if tag in ['[/dungeon]', '[/pvp]', '[/warroom]', '[/death tower]']:
                section = None
                continue
            if section not in (None, '[dungeon]', mode_tags[mode]):
                continue
            values = []
            cursor = at + 1
            while cursor < len(tokens) and tokens[cursor][0] != 'tag':
                values.append(tokens[cursor][1])
                cursor += 1
            if tag == '[weapon effect type]':
                result['weapon_effect_type'] = {'`[none]`': 'None', '`[physical]`': 'Physical', '`[magical]`': 'Magical'}.get(values[0], result['weapon_effect_type'])
                continue
            if tag == '[type]':
                result['skill_type'] = {'`[active]`': 'Active', '`[passive]`': 'Passive'}.get(values[0], result['skill_type'])
                continue
            if tag not in ('[maximum level]', '[consume mp]', '[casting time]', '[cool time]', '[static data]', '[level info]', '[consume item]', '[skill under cooltime effect]', '[skill command advantage]', '[limit count]', '[auto limit count reduce]', '[auto cooltime apply]', '[league ban]'):
                continue
            if tag == '[consume mp]':
                mp = [struct.unpack('<f', struct.pack('<f', float(value)))[0] for value in values]
                if job == 6:
                    factor = struct.unpack('<f', self.original.cpu.mem_read(0xd2b214, 4))[0]
                    mp = [struct.unpack('<f', struct.pack('<f', value * factor))[0] for value in mp]
                continue
            numbers = [int(float(value)) for value in values]
            if tag == '[maximum level]':
                maximum = numbers[0]
            elif tag == '[limit count]':
                result['limit_count'] = numbers
            elif tag in ('[auto limit count reduce]', '[auto cooltime apply]', '[league ban]'):
                result[tag[1:-1].replace(' ', '_')] = numbers[0]
            elif tag == '[casting time]':
                casting = numbers
            elif tag == '[cool time]':
                cool = numbers
            elif tag == '[static data]':
                result['static_data'] = numbers
            elif tag == '[level info]':
                width = numbers[0]
                result['level_info'] = [numbers[1 + index::width] for index in range(width)]
            elif tag == '[consume item]':
                result['consume_items'] = [dict(item=numbers[index], first_level_amount=numbers[index + 1], maximum_level_amount=numbers[index + 2]) for index in range(0, len(numbers), 3)]
            elif tag == '[skill under cooltime effect]':
                result['linked_cooltime_skills'] = numbers
            elif tag == '[skill command advantage]':
                result['command_cool_time_reduction'], result['command_mp_reduction'] = numbers
        result['consume_mp'] = self.original.level_table(dict(range=mp, maximum=maximum))
        result['casting_time'] = self.original.level_table(dict(range=casting, maximum=maximum))
        result['cool_time'] = self.original.level_table(dict(range=cool, maximum=maximum))
        return result
