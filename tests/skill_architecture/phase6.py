"""按职业与编号检查双向清单、同版生产锚点、动态回调和实际公共函数调用。"""
from collections import Counter
import csv
from functools import cache
import re

from phase5 import ROOT, position


DOCS = ROOT / 'docs/skill-architecture'
SRC = ROOT / 'crates/game/src'


def table(file):
    """读取包含原始大小写的登记表，保留原编号。"""
    with (DOCS / file).open(encoding='utf-8-sig', newline='') as stream:
        return list(csv.DictReader(stream, delimiter='\t'))


@cache
def verify_symbol(reference):
    """只把函数或宏声明当作可导航的生产入口，排除文本引用。"""
    path, symbol = reference.split('#')
    file = (SRC / path).resolve()
    assert file.is_relative_to(ROOT / 'crates') and file.suffix == '.rs', reference
    assert re.search(r'\b(?:fn |macro_rules! )' + re.escape(symbol) + r'\b', file.read_text()), reference


def hard_attack(data):
    """核实状态 20 的两组参数与实际消费点，禁止把普通鬼斩的入口配到噬灵鬼斩。"""
    rows = {r['编号']: r for r in data if r['职业号'] == '0'}

    def body(key, column, symbol):
        """按清单查实际函数，只比较本分支的语句，允许移动文件和调整缩进。"""
        reference = rows[key][column]
        path, name = reference.split('#')
        assert name == symbol and path.startswith('jobs/'), (key, column, reference)
        _, lines = position(path.removeprefix('jobs/').removesuffix('.rs'), name)
        return ''.join(word for _, text in lines for word in text.split())

    for key in ('5', '28'):
        ordinary = body(key, '当前入口', 'checkExecutableSkill_HardAttack')
        assert 'GetSkillLevel(input.skills,CHARGE)!=0' in ordinary and '&ARGUMENTS' in ordinary
        assert 'request.arguments==ARGUMENTS' in body(key, '当前消费点', 'onSetState_HardAttack')
        path = rows[key]['当前入口'].split('#')[0]
        assert path == rows[key]['当前消费点'].split('#')[0]
        code = ''.join((SRC / path).read_text().split())
        assert 'constARGUMENTS:[i32;2]=[0,0];' in code
    identifiers = ''.join((SRC / 'jobs/constants/swordman.rs').read_text().split())
    assert 'constHARD_ATTACK:i32=5;' in identifiers and 'constHARD_ATTACK_CHARGE:i32=6;' in identifiers
    for key in ('5', '6'):
        source = SRC / rows[key]['当前入口'].split('#')[0]
        assert 'usecrate::jobs::constants::swordman::{HARD_ATTACKasSKILL,HARD_ATTACK_CHARGEasCHARGE};' in ''.join(source.read_text().split())
    charged = body('6', '当前入口', 'request_charged_hard_attack')
    assert 'GetSkillLevel(input.skills,CHARGE)>0' in charged
    assert 'self.request_held_skill(input,queue,SKILL,State::HardAttack,&[1,0])?' in charged
    # 噬灵鬼斩沿用鬼斩的发动组。入队失败不能替换当前动作的键组。
    _, lines = position('swordman/techniques/input', 'request_held_skill')
    held = ''.join(word for _, text in lines for word in text.split())
    assert 'letaction=Action::for_job(state);' in held
    assert ('if!keys.matched(input,skill)?||!basic::request_matched_skill(input,queue,skill,action,args)?'
            '{returnOk(false);}self.charge_input=keys;self.charge_owner=Some(action);') in held
    assert 'self.charged_attack(' in body('6', '当前消费点', 'advance_hard')
    assert rows['6']['当前入口'].split('#')[0] == rows['6']['当前消费点'].split('#')[0]
    _, lines = position('swordman/attack', 'enter_action')
    route = ''.join(word for _, text in lines for word in text.split())
    assert 'request.arguments.first().is_some_and(|&n|n!=0)' in route
    assert route.index('iftechnique{') < route.index('elseifmelee{') < route.index('.onSetState_HardAttack(')


def inventory(api):
    """检查六张职业表、普通攻击、共用条目和未获同版证据的保留项。"""
    data = table('phase6.tsv')
    keys = {(row['职业号'], row['编号']) for row in data}
    assert len(keys) == len(data) == 761
    assert Counter(j for j, _ in keys) == dict(zip('012345', (123, 126, 121, 139, 131, 121)))
    members = {r['编号'] for r in table('members.tsv')}
    for row in data:
        job, skill = row['职业号'], row['编号']
        assert row['原名'] and row['转职上限与赠送'] and row['CHR'].endswith('.chr')
        if skill != 'basic':
            assert row['SKL'].endswith('.skl') and re.fullmatch(r'skill/.*\.lst#\d+', row['职业表']), row
            if int(skill) >= 169:
                assert all((other, skill) in keys for other in '012345')
        for key in row['参考编号'].split():
            if key not in ('—', '阶段外'):
                assert key in api and (api[key]['分类'] != '成员方法' or key in members)
        for key in row['同入口主表与探针编号'].split():
            assert key == '—' or key in api, key
        for key in row['函数体直接全局调用'].split():
            assert key == '—' or api[key]['分类'] == '全局函数', key
        assert row['验证'] and row['残留'] and row['批次'] in set('123456')
        if row['结论'] in ('仅资源', '缺证据'):
            assert (job, skill) in {('0', '42'), ('0', '43'), ('1', '41'), ('4', '65')}
            assert row['当前入口'] in ('—', '-') and row['当前消费点'] in ('—', '-')
        else:
            for name in ('当前入口', '当前消费点'):
                verify_symbol(row[name])
    hard_attack(data)
    reviewed = {(r['职业号'], r['编号']): r for r in data if r['初查'] == '待迁移'}
    assert Counter(r['验证层级'] for r in reviewed.values()) == {'直接验证': 299}
    # 追加的测试按职业与实际分支索引。旧的同组用例继续保留，不能用来替代同职业执行。
    followup = {}
    for job in '012345':
        for index in ('171', '177'):
            followup[job, index] = {'common_throw'}
        followup[job, '190'] = {'common_quick_input', 'common_quick_state'}
    for job in '25':
        for index in ('5', '11', '20', '47'):
            followup[job, index] = {'gunner_shooting_cancel'}
        followup[job, '9'] = {'dance_captured_poses', 'dance_wire'}
    followup['2', '9'].add('dance_seed_range')
    followup['3', '17'] = {'mage17_fluorescent_control_and_peer'}
    followup['5', '51'] = {'at_gunner_hawk_room'}
    folder = ROOT / 'tests/skill_architecture/phase6_followup'
    tests = [name for path in folder.glob('*_test.rs') for name in
             re.findall(r'#\[test\]\s+fn phase6_followup_(\w+)\(', path.read_text())]
    assert len(tests) == 9 and set(tests) == set.union(*followup.values())
    for key, row in reviewed.items():
        found = {s.removeprefix('phase6_followup_') for s in row['验证'].split(' / ')
                 if s.startswith('phase6_followup_')}
        assert found == followup.get(key, set()), key
    # mechanic_robot_inputs 的工厂固定男枪手，只实际设置 28、29。其它组合须有本职业直接施放记录。
    assert {k for k, r in reviewed.items() if 'mechanic_robot_inputs' in r['验证'].split(' / ')} == {
        ('2', '28'), ('2', '29')
    }
    for job in '25':
        for index, test in [('27', 'gunner_ordnance_rx78_attack'),
                            ('28', 'mechanic_robot_inputs' if job == '2' else 'at_mechanic_controls_peer'),
                            ('29', 'mechanic_robot_inputs' if job == '2' else 'at_mechanic_controls_peer'),
                            ('63', 'at_mechanic_robots_and_voices')]:
            evidence = reviewed[job, index]['验证'].split(' / ')
            assert test in evidence and 'phase6_robot_limit_both_jobs' in evidence
    assert all(r['实测范围'] for r in data)
    counts = Counter(r['结论'] for r in data)
    assert counts == {'已迁移': 302, '已充分复用': 455, '仅资源': 2, '缺证据': 2}
    print('职业条目', len(keys), '当前锚点', verify_symbol.cache_info().currsize, counts)


def callbacks(api):
    """同名调用分别核实受体、参数顺序及返回消费，按已登记入口核对动态后缀。"""
    character = '(IRDSQRCharacter)'
    hit = '(IRDSQRCharacter, IRDCollisionObject, BoundingBox, bool)'
    state = '(IRDSQRCharacter, integer, IntVector, bool)'
    for key, domain, args, result in [
        ('B44', '角色', hit, 'integer'), ('B105', '状态', hit, 'void'),
        ('B47', '角色', character, 'void'),
        ('B108', '状态', '(CNAvenger, IRDCollisionObject, BoundingBox)', 'void'),
        ('B109', '状态', hit, 'void'), ('B97', '状态', state, 'void'),
        ('B134', '状态', state, 'void'), ('B51', '角色', character, 'void'),
        ('B130', '状态', character, 'void'), ('B146', '技能', character, 'bool'),
        ('B122', '状态', '(IRDSQRCharacter, integer)', 'void'),
        ('B110', '状态', '(IRDSQRCharacter, integer, stBinaryData)', 'void'),
    ]:
        row = api[key]
        assert row['所属或触发范围'] == domain and row['参数类型或声明'] == args, key
        assert int(row['显式参数个数']) == args.count(',') + 1 and row['返回读取'] == result, key
    suffixes = {
        'B51': 'Gunner',
        'B97': 'Gunner',
        'B105': 'BrawlerStrikes DashPunch Mage DashAttack ShoulderTackle PunchAfterReturn Chaser',
        'B110': 'EnergyBall RandomKick PunchAfterReturn MachineGunJab',
        'B122': 'Fighter Priest',
        'B130': 'EnergyBall DashPunch DashAttack UpperSwing AerialKnee AntiairUpper Priest LiftUpper Chaser HealWind',
        'B134': 'BasicAttack DashPunch Mage UpperSwing AerialKnee AntiairUpper Priest LiftUpper HealWind',
        'B146': 'DashPunch LiftUpper',
    }
    for key, values in suffixes.items():
        for suffix in values.split():
            name = api[key]['参考API名'] % suffix
            links = [s for s in api[key]['Rust入口'].split(' | ') if s.endswith('#' + name)]
            assert len(links) == 1, (key, name, links)
            path, line = links[0].split('#')[0].rsplit(':', 1)
            assert f'fn {name}(' in (ROOT / path).read_text().splitlines()[int(line)-1], links
            if key == 'B105':
                assert not any(s.endswith('#' + name) for s in api['B44']['Rust入口'].split(' | '))
    print('动态回调', sum(len(v.split()) for v in suffixes.values()))


def consumers(api):
    """逐个检查选定消费者内的实际调用；清单里的参考编号仅标示复核范围。"""
    owners = {'can_throw_item': 'CharacterRuntime', 'throw_mastery': ''}
    for file, caller, keys in [
        ('fighter/common/lift_upper/mod', 'onSetState_LiftUpper', 'A1016'),
        ('fighter/common/lift_upper/mod', 'onProc_LiftUpper', 'A597'),
        ('fighter/callbacks', 'retain_targets', 'A1239'),
        ('mage/common/upper_swing/mod', 'process_ground', 'A1011'),
        ('mage/common/upper_swing/mod', 'onProc_UpperSwing', 'A1026'),
        ('common/quick_standing', 'enter', 'A1047 A1048'),
        ('common/quick_standing', 'exit', 'A1096 A1047 A1048'),
        ('common/buff', 'finish_common', 'A1047 A1048'),
        ('common/throwing', 'request_throw', 'A1010 A1011'),
        ('common/throwing', 'can_throw_item', 'A1010 A1049'),
        ('common/throwing', 'throw_mastery', 'A1096 A1095'),
        ('player/grabs', 'bind_peer_grab', 'A1239 A1026 A1010'),
        ('player/grabs', 'receive_direct', 'A1239 A1026'),
    ]:
        location, body = position(file, caller, owner=owners.get(caller))
        for key in keys.split():
            name = api[key]['参考API名'].split('.')[-1]
            hits = [n for n, line in body if re.search(r'\b' + name + r'\s*\(', line)]
            assert hits, (key, location, name)
            print(key, name, location, *hits, sep='\t')


if __name__ == '__main__':
    api = {r['编号']: r for r in table('0627-rust.tsv')}
    inventory(api)
    callbacks(api)
    consumers(api)
