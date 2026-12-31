"""按第六阶段清单校验职业和技能表，检查角色、职业动作、异常与联机分派的直接编号。"""
import csv
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / 'tools'))
import skill_sources as rust

GAME = ROOT / 'crates/game/src'
JOBS_TABLE = ROOT / 'crates/pvf/src/job.rs'
PACKAGES = {'game', 'client', 'protocol', 'pvf', 'server'}
CONSTANTS = GAME / 'jobs/constants'
JOBS = ('swordman', 'fighter', 'gunner', 'mage', 'priest', 'at_gunner')
DECL = re.compile(r'pub const ([A-Z][A-Z0-9_]*): i32 = (0|[1-9]\d*);')


def catalog():
    """职业号和中文原名来自职业表。只把同号又共用同名 SKL 的男女枪技能合入男枪表。"""
    titles = {}
    rows = {job: {} for job in JOBS}
    with (ROOT / 'docs/skill-architecture/phase6.tsv').open(encoding='utf-8', newline='') as f:
        for row in csv.DictReader(f, delimiter='\t'):
            n = int(row['职业号'])
            assert 0 <= n < len(JOBS), row
            job = JOBS[n]
            assert titles.setdefault(n, row['职业']) == row['职业'], row
            if row['编号'] == 'basic':
                continue
            number = int(row['编号'])
            assert number not in rows[job], row
            rows[job][number] = (row['原名'], Path(row['SKL']).name)
    assert len(titles) == len(JOBS) and all(rows.values()), '职业表不完整'
    shared = set.intersection(*(set(entries.items()) for entries in rows.values()))
    result = {'job': titles, 'common': {n: name for n, (name, _) in shared}}
    assert result['common'], '六职业没有共同技能'
    for job, entries in rows.items():
        result[job] = {n: name for n, (name, _) in entries.items() if n not in result['common']}
    for n, (female, skl) in rows['at_gunner'].items():
        if n in result['gunner'] and rows['gunner'][n][1] == skl:
            del result['at_gunner'][n]
            if result['gunner'][n] != female:
                result['gunner'][n] += f'（{titles[JOBS.index("at_gunner")]}为{female}）'
    return result


def declarations(path, unit, expected):
    """逐行核对技能编号、职业号及中文原名，公共职业与 EQU 标签由 PVF 另行提供。"""
    raw = path.read_text(encoding='utf-8').splitlines()
    identifiers = set()
    seen = set()
    for line, code in enumerate(unit.code.splitlines(), 1):
        if not code.strip():
            continue
        where = f'{path.relative_to(ROOT)}:{line}'
        if path == JOBS_TABLE and not re.match(r'pub const (?!COMMON|JOBS)\w+: i32', code.strip()):
            continue
        found = DECL.fullmatch(code.strip())
        assert found, f'{where} 请直接声明 const NAME: i32 = 编号'
        name, value = found.groups()
        n = int(value)
        assert name not in identifiers and n not in seen, f'{where} 重复声明 {name} 或 {n}'
        assert n > max(seen, default=-1), f'{where} 未按编号升序排列'
        assert n in expected, f'{where} {name} 的编号 {n} 不属于此表，请检查共用技能归属'
        doc = f'/// {expected[n]}'
        assert line > 1 and raw[line - 2].strip() == doc, f'{where} 声明上方应写 {doc}'
        if path.stem == 'job':
            assert name == JOBS[n].upper(), f'{where} {name} 与职业号 {n} 不符'
        identifiers.add(name)
        seen.add(n)
    assert seen and unit.targets & rust.GAME, f'{path.name} 未被游戏入口加载或没有声明'
    assert seen == set(expected), f'{path.name} 缺少编号 {sorted(set(expected) - seen)}'
    return len(seen)


# 仅匹配整型实参。技能列、坐标、计时以及 GetIntData(skill, 2, ...) 不查询技能号。
NUMBER = r'(?:0x[\da-fA-F_]+|0o[0-7_]+|0b[01_]+|\d[\d_]*)(?:[ui](?:8|16|32|64|128|size))?\b(?!\.\d)'
ARG = r'(?:[^,();{}]|\([^();{}]*\))+'
FIRST = (
    r'match_skill|use_skill|try_use_skill|request_skill_use|set_optional_skill_enabled|'
    r'set_skill_enabled|is_skill_enabled|is_learned|skill_level|static_skill_data|'
    r'apply_passive_bonus|getSkillLoad|ai_can_use_skill|skill_shortcut|cancel_passive|'
    r'effect_clock|append_projection|timed_projection|remove_effect|CNRDSkill::new|'
    r'passive_values|initialize_passive|learned|rank|register_passive|preparing_skill|sustained_for'
)
API = re.compile(
    rf'(?:\b(?:{FIRST})\s*\(|(?<!::)\bactive\s*\('
    rf'|\b(?:GetSkill|GetSkillLevel|keys\.matched)\s*\({ARG},'
    rf'|\b(?:request_skill|request_matched_skill|request_held_skill|skill_shake)\s*\({ARG},{ARG},'
    r'|\.\s*(?:loaded|learned)\s*\.\s*contains\s*\(\s*&'
    r'|\bskills\s*(?:\[|\.\s*(?:get|get_mut|contains_key)\s*\()\s*&'
    rf')\s*({NUMBER})'
)
JOB = r'(?:\bgetJob\s*\((?:[^();{}]|\([^();{}]*\))*\)|\b\w+\s*\.\s*job\b(?:\s*\(\s*\))?)'
SKILL = r'\b(?:casting_skill|current_attack_skill|skill_id|skill_index|getCurrentSkillIndex\s*\(\s*\))'
# 怪物脚本的 skill.index 是攻击槽，物件的 packet.skill 还可表示 1Ah 子命令。
# 职业目录的角色动作才扩展到这些字段。其余目录仍检查明确的技能 API 与角色技能号。
JOB_SKILL = rf'(?:{SKILL}|\bskill(?:\s*\.\s*(?:id|index))?)'
OTHER_SKILL = rf'(?:{SKILL}|(?<!\.)\bskill\b)'


def comparisons(field):
    """普通比较、Option 以及 matches! 的备选值都保留实际 Rust 整数的位置。"""
    return re.compile(
        rf'(?:{field}\s*(?:==|!=)\s*(?:Some\s*\(\s*)?'
        rf'|\bmatches!\s*\(\s*(?:\w+\s*\.\s*)*{field}\s*,\s*(?:Some\s*\(\s*)?'
        rf'(?:(?:[\w:]+)\s*\|\s*)*?)({NUMBER})'
    )


JOB_TEST = comparisons(JOB)
JOB_REVERSE = re.compile(rf'\b({NUMBER})\s*(?:==|!=)\s*{JOB}')
SKILL_TEST = comparisons(JOB_SKILL)
OTHER_TEST = comparisons(OTHER_SKILL)
FIELD = re.compile(
    rf'\b(?:skill|passive|skill_id|skill_index|current_attack_skill|casting_skill)'
    rf'\s*(?::|=(?!=))\s*(?:Some\s*\(\s*)?({NUMBER})'
)
ATTACK_FIELD = re.compile(rf'{SKILL}\s*(?::|=(?!=))\s*(?:Some\s*\(\s*)?({NUMBER})')


def bare_numbers(code, in_jobs):
    """检查已知位置的裸号。角色的无技能标记和鬼剑士零号都应具名，非职业目录保留物件指令零。"""
    for pattern in (API, JOB_TEST, JOB_REVERSE):
        yield from pattern.finditer(code)
    for pattern in ((SKILL_TEST, FIELD) if in_jobs else (OTHER_TEST, ATTACK_FIELD)):
        for match in pattern.finditer(code):
            if in_jobs or not re.fullmatch(r'0(?:[ui]\w+)?', match[1]):
                yield match


def check_detector():
    """回归跨行参数、同名时钟、职业零号、技能列与物件指令，不将语法相似当成编号相同。"""
    calls = (
        'GetSkill(&r.skills, 12); GetSkillLevel(&r.skills, 0x20_i32); r.skills.skills[&4]; '
        'input.use_skill(5, options); request_skill(input,\n queue, 8, state, &[]); '
        'self.loaded.contains(&3); c.active(6); x.set_optional_skill_enabled(7, true); '
        'matches!(cast.skill, skill_id::FIRST | 9); r.action.current_attack_skill = 10; '
        's.skill_id = Some(11); getJob(env) == 0; matches!(getJob(env), job::GUNNER | 5);'
    )
    found = sorted(bare_numbers(calls, True), key=lambda m: m.start(1))
    assert [m[1] for m in found] == ['12', '0x20_i32', '4', '5', '8', '3', '6', '7', '9', '10', '11', '0', '5']
    other = 'GetIntData(s, 2, None); SkillHold::active(0, 0); skill == NO_SKILL; // GetSkillLevel(a, 12)'
    assert not list(bare_numbers(rust.mask(other), True))
    assert not list(bare_numbers('packet.skill == 1; monster.skill.index == 2;', False))


# 保持数字所在域。这里的职业号只检查角色资料，不套到副职业和匿名怪物脚本的字段。
EXTRA = {
    '职业与技能': re.compile(
        rf'(?:\b(?:learning::load(?:_skill|_for_mode)?|equipped_skills|buff_kind|attach_buff)\s*\(\s*'
        rf'(?:{ARG},\s*)?'
        rf'|\b(?:learning::load(?:_skill|_for_mode)?|equipment_skills\.lookup)\s*\(\s*{ARG},\s*{ARG},\s*'
        rf'|\b(?:skill_coat|current_attack_skill|attack_skill)\s*(?::|=(?!=))\s*(?:\(\s*{NUMBER}\s*,\s*)?'
        rf'|\b(?:Cast|JobSpecific)\(\s*'
        rf'|\(\s*(?:getJob\([^)]*\)|job)\s*,\s*(?:skill|id|index|grow)\s*\)\s*(?:==|!=)\s*'
        rf'\(\s*(?:job::[A-Z_]+\s*,\s*)?'
        rf'|\b(?:header|self|packet|h|cast)\.skill\s*(?:==|!=)\s*'
        rf'|\b(?:(?:send_blessing_list|give_blessing)\(\s*{ARG},|heal_wind_message\()\s*'
        rf'|\bskill\s+in\s+\[\s*'
        rf'|\bjob::is_gunner\(\s*|\b(?:getJob\([^)]*\)|environment\.job\(\))\s*(?:==|!=)\s*'
        rf'|\b(?:getGrowType\([^)]*\)|grow)\s*(?:==|!=)\s*'
        rf'|\bequipment_skills\.lookup\s*\(\s*{ARG},\s*{ARG},\s*{ARG},\s*'
        rf'|\bEventUseSkill\s*\{{\s*job:\s*)'
        rf'(-?{NUMBER})'
    ),
    '公共状态': re.compile(
        rf'(?:\b(?:GetState\([^)]*\)|[\w.]+)\.native_code\(\)\s*[<>=!]=?\s*'
        rf'|\b(?:CharacterState|\w+(?:State|Phase|Style))::from_native\(\s*'
        rf'|\bitem_style\s*(?:==|!=|:|=)\s*'
        rf'|\b(?:CharacterState|Action)::(?:Casting|Jump|Damage)\s*,\s*(?:vec!|&)?\[\s*'
        rf'|\b(?:cmd|command|commands\[[^\]]+\])\.state\s*(?:==|!=|=)\s*)'
        rf'(-?{NUMBER})'
    ),
    '异常状态': re.compile(
        rf'(?:\b(?:ActiveStatus::from_id|has_status|IsValidActiveStatus)\s*\(\s*'
        rf'|\b(?:IsValidActiveStatus|[a-z_]+\.has_status)\s*\({ARG},\s*'
        rf'|\b(?:active_status|status_id|selected_status)\s*(?:==|!=|:|=)\s*'
        rf'|\b(?:status|ailment)\s*(?:==|!=|:(?!:)|=(?!=))\s*)({NUMBER})'
    ),
    '能力编号': re.compile(
        rf'\b(?:CreateChangeStatus|equipment_value|set_native_attribute_multiplier)\s*\(\s*({NUMBER})'
    ),
}
JOB_EXTRA = {
    '技能编号': re.compile(
        rf'(?:\b(?:SKILL|SKILL_ID|PASSIVE|PASSIVE_SKILL|ID)\s*:\s*i32\s*=\s*'
        rf'|\bid\s+in\s+\[\s*'
        rf'|\b(?:attached|skills|learned)\.(?:get|remove|contains_key|contains)\(&'
        rf'|\b(?:current_skill|preparing_skill)\(\)\s*[!=]=\s*(?:Some\(\s*)?)({NUMBER})'
    ),
    '技能阶段': re.compile(
        rf'(?:\b(?:phase|stage|substate|sub_state)\b\s*(?:==|!=|:(?!:)|=(?!=))\s*(?:Some\(\s*)?'
        rf'|\b(?:phase|stage|substate|sub_state)\s*(?:<=|>=|<|>)\s*'
        rf'|\b(?:(?:Swordman|Fighter|Mage|Gunner|Priest)State::\w+|CharacterState::for_job\([^)]*\))\s*,\s*(?:vec!|&)\[\s*)'
        rf'(-?{NUMBER})'
    ),
}


# 只解析指定分派的模式，不扫描分支结果。否则返回的帧号和列号会被误认成编号。
MATCH_VALUE = re.compile(
    r'\bmatch\s+(?:&(?:mut\s+)?)?(?P<field>(?:\w+\.)*(?:skill(?:\.index)?|skill_id|'
    r'casting_skill|current_attack_skill|phase|stage|substate|sub_state|job|status_id|active_status)'
    r'|getJob\([^)]*\)|\(\s*(?:job|getJob\([^)]*\)|i32::from\(job\))\s*,\s*(?:skill|id|index|grow)\s*\))\s*\{'
)
TUPLE_TEST = re.compile(
    r'\bmatches!\(\s*\(\s*(?:job|getJob\([^)]*\)|i32::from\(job\))\s*,'
    r'\s*(?:skill|id|index|grow)\s*\)\s*,'
)
DELIMITER = re.compile(r'=>|[(){}\[\],]')
PATTERN_NUMBER = re.compile(rf'(?<![\w:])(-?{NUMBER})')


def dispatch_numbers(code, jobs):
    """按花括号深度定位外层各匹配臂，跳过 guard、元组结果和内部的其他分派。"""
    for entry in TUPLE_TEST.finditer(code):
        # 从逗号后的模式开始，遇到宏本身的右括号即结束，后续表达式不计入。
        end = rust.end_of(code, entry.end())
        guard = re.search(r'\bif\b', code[entry.end():end])
        yield from PATTERN_NUMBER.finditer(code, entry.end(), entry.end() + guard.start() if guard else end)
    for entry in MATCH_VALUE.finditer(code):
        field = entry['field'].rsplit('.', 1)[-1]
        if not jobs and field in {'phase', 'stage', 'substate', 'sub_state', 'job', 'index'}:
            continue
        start = entry.end()
        depth = 0
        pattern = True
        for token in DELIMITER.finditer(code, start):
            ch = token[0]
            if ch in '([{':
                depth += 1
            elif ch in ')]}':
                if not depth:
                    break
                depth -= 1
                if not depth and ch == '}' and not pattern:
                    start, pattern = token.end(), True
            elif not depth and ch == ',':
                start, pattern = token.end(), True
            elif not depth and ch == '=>' and pattern:
                guard = re.search(r'\bif\b', code[start:token.start()])
                stop = start + guard.start() if guard else token.start()
                yield from PATTERN_NUMBER.finditer(code, start, stop)
                pattern = False


def check_domains():
    """同时验证数字的进制、后缀、分支位置，以及同名但语义不同的攻击槽。"""
    samples = {
        '职业与技能': ('learning::load(pvf, job, 7u8); buff_kind(job, 0x24); '
                     'keys.matched(input, skill_id::SHOT); header.skill == 26; getGrowType(a) != 4;',
                     ['7u8', '0x24', '26', '4']),
        '异常状态': ('ActiveStatus::from_id(11); status: 0x02; hit.active_status[0].level = 3;', ['11', '0x02']),
        '能力编号': ('CreateChangeStatus(4, n);', ['4']),
        '公共状态': ('CharacterState::Casting, vec![0, 0, 1]; c.native_code() == 0x13;', ['0', '0x13']),
        '技能阶段': ('p.phase == Some(1); r.stage = 0; stage += 1;', ['1', '0']),
    }
    for name, (source, expected) in samples.items():
        pattern = (EXTRA | JOB_EXTRA)[name]
        assert [m[1] for m in pattern.finditer(source)] == expected, name
    source = ('match (job, skill) { (job::A, s::K) => (1, 2), (job::B, s::L | 9) if col == 3 => 12, '
              '(2, x) => { match frame { 0 => 1, _ => 2 } } _ => 1 } '
              'match self.phase { NEXT => { a(5); } 0x10 | 21 => 2, _ => 3 }')
    assert [m[1] for m in dispatch_numbers(source, True)] == ['9', '2', '0x10', '21']
    matched = 'matches!((job, skill), (job::A, x) | (job::B, 2) if i != 0); other(8);'
    assert [m[1] for m in dispatch_numbers(matched, True)] == ['2']
    assert not list(dispatch_numbers('matches!((job, skill), (job::A, x)) && allowed(8)', True))
    other = 'match monster.skill.index { 0 => 5, _ => 3 } match (job, item.slot) { (job::A, 2) => 3 }'
    assert not list(dispatch_numbers(other, False))
    assert [m[1] for m in bare_numbers('a.keys.matched(input, 14); skill: 0;', True)] == ['14', '0']


def findings(units, root=ROOT):
    """沿五个运行时包的入口扫描，测试、探针、字符串、注释不参与业务检查。"""
    for path, unit in sorted(units.items()):
        rel = path.relative_to(root)
        if not rel.is_relative_to('crates') or rel.is_relative_to('crates/game/src/jobs/constants'):
            continue
        jobs = rel.is_relative_to('crates/game/src/jobs')
        for role, first, code in unit.parts():
            if role != '业务':
                continue
            yield None
            rules = {'技能入口': bare_numbers(code, jobs)}
            rules.update((k, p.finditer(code)) for k, p in EXTRA.items())
            if jobs:
                rules.update((k, p.finditer(code)) for k, p in JOB_EXTRA.items())
            rules['分派模式'] = dispatch_numbers(code, jobs)
            positions = set()
            for category, matches in rules.items():
                for match in matches:
                    if match.start(1) in positions:
                        continue
                    positions.add(match.start(1))
                    line = first + code.count('\n', 0, match.start(1))
                    yield category, str(rel), line, ' '.join(match[0].split())


def scan(units):
    """报告原文件行号及真实命中的数字；不以整文件忽略掩盖同域的新调用。"""
    failures = []
    count = 0
    for finding in findings(units):
        if finding is None:
            count += 1
            continue
        category, path, line, source = finding
        failures.append(f'{path}:{line} {category} {source}')
    assert count, '未找到游戏业务代码'
    print(f'已检查 {count} 个业务区间，编号检查命中 {len(failures)} 处')
    if failures:
        raise AssertionError('\n' + '\n'.join(failures))


def main():
    """核对完整职业表和已加载的各端调用。"""
    check_detector()
    check_domains()
    units = rust.sources(ROOT, packages=PACKAGES)
    expected = catalog()
    files = {path.stem for path in CONSTANTS.rglob('*.rs') if path.name != 'mod.rs'} | {JOBS_TABLE.stem}
    assert files == set(expected), f'常量表缺失或未分类 {files ^ set(expected)}'
    assert not re.search(r'\bconst\s+[A-Z]\w*', units[CONSTANTS / 'mod.rs'].code), '技能号应在所属表声明'
    for table, values in expected.items():
        path = JOBS_TABLE if table == 'job' else CONSTANTS / f'{table}.rs'
        n = declarations(path, units[path], values)
        print(f'{table} 已核对 {n} 个声明，职业表归属该模块 {len(values)} 项')
    scan(units)


if __name__ == '__main__':
    main()
