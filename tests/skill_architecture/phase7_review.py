"""复查第七阶段的实际调用方、消费者和签名，不把静态清单当成游戏回放。"""
import csv
from functools import cache
from pathlib import Path
import re
import phase7
import run

ROOT = run.ROOT
DOC = Path('docs/skill-architecture')


def rows(path):
    """按原字段读取含中文和动态后缀的制表符表。"""
    with path.open(encoding='utf-8-sig') as f:
        return list(csv.DictReader(f, delimiter='\t'))


@cache
def rust(file):
    """保留源码行号，排除文档、注释与字符串中的同名引用。"""
    assert file.startswith(('crates/game/src/', 'crates/client/src/'))
    assert '/tests/' not in file and not file.endswith('_test.rs')
    return re.sub(r'//[^\n]*|"(?:[^"\\]|\\.)*"', '', (ROOT / file).read_text())


@cache
def body(anchor):
    """只查实际函数体或明确指向的光环回调表。召唤光环选择公开给场景的实现。"""
    file, name = anchor.split('#')
    text = rust(file)
    if name == 'SKILL_AURAS':
        # 只读本表的初始化表达式，不能把前面的牵引回调或下方角色方法当作登记。
        table, = re.finditer(r'\bconst\s+SKILL_AURAS\s*:\s*&\[SkillAura\]\s*=\s*&\[', text)
        start = table.end()
        depth = 1
        for b in re.finditer(r'[\[\]]', text[start:]):
            depth += 1 if b[0] == '[' else -1
            if not depth:
                return text[start:start+b.start()]
        raise ValueError(anchor)
    if '::' in name:
        receiver, name = name.split('::')
        start = re.search(r'impl HitReceiveEnvironment for ' + re.escape(receiver) + r"<[^>]+>\s*\{", text)
        assert start, anchor
        text = text[start.end():text.index('\n}', start.end())]
    prefix = r'pub\(crate\)\s+' if name == 'advance_summon_aura' else ''
    definitions = list(re.finditer(prefix + r'\bfn\s+' + re.escape(name) + r'\b', text))
    assert len(definitions) == 1, (anchor, len(definitions))
    pos = definitions[0].end()
    start = text.index('{', pos)
    depth = 1
    for b in re.finditer('[{}]', text[start+1:]):
        depth += 1 if b[0] == '{' else -1
        if not depth:
            return text[start+1:start+1+b.start()]
    raise ValueError(anchor)


def order(anchor, *symbols):
    """按源文件中的消费者先后检查，在运行对照外再检查分支的相对位置。"""
    src = re.sub(r'\s+', '', body(anchor))
    pos = 0
    for token in symbols:
        pos = src.index(token, pos) + len(token)


def calls():
    """逐行检查真实调用，并验证分支保留的独立约束。"""
    data = rows(ROOT / DOC / 'phase7.tsv')
    assert {r['批次'] for r in data} == set('12345')
    pairs = {(r['生产入口'], r['实际消费点']) for r in data}
    assert len(pairs) == len(data)
    for row in data:
        src, dst = row['生产入口'], row['实际消费点']
        name = dst.split('#')[1]
        assert body(dst) and re.search(r'\b' + name + r'\s*\(', body(src)), (src, dst)
        proof = row['复核线索']
        if proof != '旧回归' and not proof.startswith('B'):
            assert (run.SUITE / 'phase7' / (proof + '_test.rs')).is_file()
    party = 'crates/client/src/dungeon/party.rs#receive_inner'
    player = 'crates/game/src/jobs/player.rs#'
    obj = 'crates/game/src/passive_object/peer/publication.rs#'
    creation = 'crates/game/src/jobs/player/creation.rs#receive_moving_skill'
    order(party, 'receive_remote_skill_effect(')
    order('crates/game/src/dungeon/battle/peer/skill_effect.rs#receive_remote_skill_effect',
          'dispatch_profession_effect(', 'player.receive_object_effect(',
          'receive_apc_object_effect(', 'dispatch_target_effect(', 'dispatch_character_effect(')
    assert len(re.findall(r'\bmember\.receive_skill_object\(', body(party))) == 17
    order(party, 'matches!(header.index,22234..=22236)', '!header.moving', 'accepts_moving_payload(')
    order('crates/game/src/jobs/player/creation.rs#accepts_moving_payload',
          'fighter_following(', 'header.secondary!=', 'moving_mastery_object(', 'CORONA_BULLET',
          'SPEAR_OF_VICTORY', 'fighter_moving(', 'napalm_moving(', 'grenade_moving(',
          'APC_NETWORK', 'moving_spell_object(', 'decode_particle(', 'data.is_empty()')
    order('crates/game/src/passive_object/mage/devices.rs#device_effect_source',
          'gravity_direct()', 'fusion_rate_source()', 'fluore_circle()', 'decode_body(',
          'decode_byte_count(', 'HEATING_FURNACE')
    order('crates/game/src/dungeon/battle/hit.rs#Collision::hit_callback',
          'collider_hold(', 'eligible_for_grab()', 'anti_gravity_starter()', 'gravity_hit(')
    order(creation, 'receive_spear_of_victory(', 'receive_mage_moving(', 'receive_fighter_moving(',
          'receive_steyr_projectile(', 'receive_gseries_moving(', 'receive_napalm(',
          'receive_grenade_moving(', 'returnOk(None)', 'Ok(Some(accepted))')
    order(obj + 'publish_from', 'bind_g_manager(', 'publish_g_shot(', 'publish_wall_piece(',
          'bind_emp_publication(', 'publish_baekho_request(')
    state = 'crates/game/src/jobs/player/state.rs#'
    order(state + 'receive_state', 'self.prepare_entry(', 'self.commit_entry(')
    order(state + 'commit_entry', 'self.priest_actions.entering_death(', 'self.receive_state_entry(',
          'self.sacrifice_soul(')
    order(state + 'receive_state_entry', 'self.leave_cast(', 'onEndState_Gunner(')
    order(state + 'leave_cast', 'self.gunner_actions.leave_state(', 'self.priest_actions.leave_attack(')
    fields = 'crates/game/src/jobs/player/fields.rs#'
    order('crates/client/src/dungeon/equipment.rs#update_auras',
          'self.combat.battle.needs_aura_targets(', 'self.combat.battle.object_aura_changes(')
    order('crates/game/src/dungeon/battle/equipment.rs#needs_aura_targets',
          'self.has_monster_auras()', 'p.runtime.on_field()', '.any(PlayerCharacter::has_auras)',
          'a.player.has_auras(')
    order(fields + 'needs_aura_target_kinds', 'self.needs_field_target_kinds(')
    order(fields + 'has_auras', 'SKILL_AURAS.iter().any(|source|(source.needs_targets)(self))')
    order(fields + 'advance_skill_auras', 'forsourceinSKILL_AURAS{(source.advance)(')
    order(fields + 'SKILL_AURAS', 'p.gunner_actions.active_radar(', 'p.gunner_actions.advance_auras(',
          'p.priest_actions.has_faith(', 'p.priest_actions.advance_auras(',
          'PlayerCharacter::charging_strongest', 'f.strongest.scan(', 's.has_dark_aura(', 's.advance_auras(')
    order(player + 'body_hit_callback', 'onAttack_Priest(', 'onAttack_Fighter(')
    assert body('crates/game/src/jobs/player/state.rs#receive_state_entry').count('.buff_caster(') == 2
    for func in ['enter','exit']:
        assert 'PlayerCharacter' not in body('crates/game/src/jobs/common.rs#' + func)
    return len(data)


def signatures():
    """对照两版的原始登记、实参、分支、动态名和返回值读取。只允许 Rust 侧的定位与复用说明更新。"""
    path = DOC / '0627-rust.tsv'
    old, now = (rows(p / path) for p in (phase7.BASE.parent/'original', ROOT))
    assert len(old) == len(now) == 1734
    for a,b in zip(old,now,strict=True):
        for key in a:
            if key not in ('Rust入口','Rust复用边界'):
                assert a[key] == b[key], (b['编号'], key)
    index = {v['编号']:v for v in now}
    assert len(index) == len(now)
    for key, scope, count, result in [('B44','角色',4,'integer'), ('B105','状态',4,'void'),
                                      ('B47','角色',1,'void'), ('B108','状态',3,'void'), ('B109','状态',4,'void')]:
        item = index[key]
        assert (item['所属或触发范围'], item['显式参数个数'], item['返回读取']) == (scope, str(count), result)
        assert ('CNAvenger' in item['参数类型或声明']) == (key == 'B108')
    assert '#onAttack_Priest' in index['B105']['Rust入口'] and '#onAttack_Priest' not in index['B44']['Rust入口']
    for key in ['B48','B110']:
        assert '#dispatch_profession_effect' in index[key]['Rust入口']
    assert '#onSetState_Throw' in index['B134']['Rust入口']
    return len(index)


if __name__ == '__main__':
    base = phase7.baseline()
    print('开工快照',len(base['files']),'0627 原始记录',signatures(),'生产调用',calls())
