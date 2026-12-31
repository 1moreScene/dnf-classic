"""第四阶段只读验收。复用原表和回调查名校验，按编号输出责任及验证范围。"""
import argparse
import collections
import csv
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tools'))
import skill_capabilities as api
import skill_member_callbacks as callbacks

# 改造和复用描述的是 60 已有消费者，范围由主表的 Rust 复用边界限定。
CHANGED = {
    '装载和进入': (4, 79, 97, 122, 134),
    '命中和受击': (105, 107, 173),
    '逐帧和输入': (130, 144, 146),
    '过房': (51, 72),
    '角色特效': (48, 110),
    '登记和移除': (50, 112, 118, 155, 156),
    '物件动作': (157, 160),
    '附加状态': (183,),
}
REUSED = {
    '请求与确认': (1, 8, 78, 82, 84, 85),
    '动作和控制权': (10, 11, 18, 69, 70, 77, 120, 123, 132),
    '命中顺序': (43, 44, 45, 93, 95, 109, 116, 125),
    '物件和计时': (136, 147, 154, 159, 162, 163),
    '附加状态': (68, 169, 174, 175, 179, 180, 181),
}
# 这里逐号处理原局部项。主表保留各受体、证据和具体限制，不能按对照标签推断已经接线。
EXISTING = {
    '职业动作表': (9, 12, 14, 15, 16, 20, 24, 25, 30, 31, 32, 33, 34, 35, 36),
    '攻击资料': (17, 19, 26),
    '跳跃与后跳': (27, 28, 29, 39),
    '动作声音': (65, 66),
    '属性请求与接收': (74, 75, 76),
    '方向与暴击': (87, 114, 149),
    '物件命中阶段': (150, 151, 152, 153),
    '生命与附加': (170, 171, 177),
    '光环成员': (184, 185, 186),
}
COORDINATED = {
    '房间入口与副本重置': (62, 63, 73),
    '角色与职业推进顺序': (71,),
    '动作帧与效果装载': (80, 81),
}
UNPROVEN = {
    '投掷返回与准备字段': (2,),
    '免疫类型与倍率': (13, 22, 23, 167),
    '命中反馈或覆盖': (38, 46, 47, 91),
    '技能使用与遍历次序': (64, 139, 141, 142),
    '特效路径与镜头基准': (86, 89, 148),
    '关键帧标志的接收和返回': (127, 158, 176, 178),
    '物件重置与附加遍历': (161, 172),
}
OUTSIDE = {3, 5, 6, 7, 21, 41, 42, 49, *range(52, 62), 67, 128, 166, 168, 182, *range(234, 236), *range(237, 242)}
MISSING = {37, 40, 83, 236}


def negative(rows):
    """对内存副本逐项引入误合并，原表签名检查必须逐次拒绝。"""
    for dest, src, column in (
        (44, 105, '返回读取'), (104, 105, '参数类型或声明'),
        (47, 108, '显式参数个数'), (108, 109, '参数类型或声明'),
        (152, 153, '参数类型或声明'), (99, 100, '分支条件'),
        (234, 235, '0627调用点'), (150, 151, '参考API名'),
    ):
        changed = rows.copy()
        changed[dest-1] = dict(rows[dest-1])
        changed[dest-1][column] = rows[src-1][column]
        try:
            callbacks.callback_review(changed)
        except ValueError as e:
            api.require('回调签名' in str(e), e)
        else:
            raise ValueError(f'未拒绝 B{dest} 误用 B{src} 的{column}')


def verify_callback_links(rows):
    """从生产职责反查原 B 号，再校验拼写与消费。相同名称不能自行增加登记号。"""
    jobs = ROOT / 'crates/game/src/jobs'
    for file, ids in (
        ('fighter/callbacks.rs', (51, 97, 105, 107, 122, 130, 134)),
        ('gunner/callbacks.rs', (48, 51, 110, 122, 130, 134)),
        ('priest/callbacks.rs', (122, 130, 134)),
        ('mage/callbacks.rs', (48, 51, 110, 130, 134)),
        ('swordman/callbacks.rs', (51, 122, 130)),
        ('priest/monk/objects.rs', (105,)),
        ('priest/exorcist/mastery/mod.rs', (105,)),
    ):
        path = jobs / file
        linked = set()
        for name, lines in api.definitions(path).items():
            if not re.match(r'on[A-Z]', name):
                continue
            line, = lines
            link = f'{path.relative_to(ROOT).as_posix()}:{line}#{name}'
            refs = {r['编号'] for r in rows if link in r['Rust入口'].split(' | ')}
            expected = set()
            for i in ids:
                row = rows[i-1]
                if not re.fullmatch(re.escape(row['参考API名']).replace('%s', r'\w+'), name):
                    continue
                api.require(row['参数类型或声明'].startswith('(IRDSQRCharacter')
                            and row['返回读取'] == 'void', row['编号'])
                expected.add(row['编号'])
                linked.add(i)
            api.require(expected and refs == expected, (link, refs, expected))
        api.require(linked == set(ids), (file, linked, ids))


def verify_calls():
    """限定调用文件和函数，不把导入、定义、测试或仅同名方法当作交付。"""
    game = ROOT / 'crates/game/src'
    jobs = game / 'jobs'
    player = jobs / 'player.rs'
    obj = game / 'passive_object.rs'
    lifecycle = game / 'passive_object/lifecycle.rs'
    for path, name, calls in (
        (jobs / 'player/load.rs', 'load_job_in_mode', ['gunner::Actions::load']),
        (player, 'body_hit_callback', ['self.priest_actions.onAttack_Priest', 'self.dance_contact',
                                       'f.onBeforeAttack_Fighter', 'f.onAttack_Fighter']),
        (player, 'receive_hit_appendages', ['self.crisis_hit', 'fighter.blood.on_hit', 'barrier_hit']),
        (jobs / 'fighter/callbacks.rs', 'onBeforeAttack_Fighter', ['self.striker.before', 'spike_contact_damage']),
        (jobs / 'fighter/callbacks.rs', 'onAttack_Fighter', ['adjust_distance', 'crash_contact', 'self.striker.contact']),
        (jobs / 'priest/exorcist/mastery/mod.rs', 'onAttack_Priest',
         ['s.onAttack_Monk', 'self.exorcist_mastery.priest_weapon_hit', 'self.exorcist_mastery.expect_priest_damage']),
        (jobs / 'priest/monk/objects.rs', 'onAttack_Monk', ['sidewind_contact', 'body_hit', 'hurricane_roll_hit', 'pursuit']),
        (jobs / 'player/state.rs', 'receive_state', ['self.prepare_entry', 'self.commit_entry']),
        (jobs / 'player/state.rs', 'receive_state_on_map',
         ['self.prepare_entry', 'self.gunner_actions.prepare_movement', 'self.commit_entry', 'self.receive_state']),
        (jobs / 'player/state.rs', 'prepare_entry',
         ['Casting::resolve_item', 's.techniques.resolve_cast', 'fighter.resolve_cast', 'mage.resolve_cast',
          'self.priest_actions.resolve_cast', 'self.gunner_actions.resolve_cast', 'self.gunner_actions.validate_state']),
        (jobs / 'player/state.rs', 'commit_entry',
         ['self.runtime.suspend_hit_pause_for_state', 'self.receive_state_entry',
          'self.runtime.restore_hit_pause_after_state']),
        (jobs / 'player/state.rs', 'leave_cast',
         ['self.gunner_actions.leave_state', 'self.priest_actions.leave_attack',
          'mage.transition', 's.onEndState_Casting', 'fighter.leave_cast']),
        (jobs / 'player/state.rs', 'receive_state_entry',
         ['self.leave_cast', 's.onEndState_Swordman', 'self.gunner_actions.onEndState_Gunner',
          'fighter.onEndState_Fighter', 'crate::jobs::common::exit', 'self.priest_actions.onEndState_Priest',
          'fighter.onSetState_Throw', 'self.gunner_actions.onSetState_Gunner', 'fighter.onSetState_Fighter',
          'mage.onSetState_Mage', 'self.enter_priest', 'self.runtime.enter_common_action', 'job.refresh',
          'self.gunner_actions.refresh_twin', 'gunner.onAfterSetState_Gunner']),
        (jobs / 'mage/common/native/mod.rs', 'onSetState_Mage', ['self.onSetState_Casting']),
        (jobs / 'player/state.rs', 'finish_state',
         ['self.priest_actions.prepare_awakening', 'mage.after_entry', 'fighter.onAfterSetState_Fighter',
          'self.runtime.queue.acknowledge', 'CurrentAnimationProc']),
        (jobs / 'player/update.rs', 'update',
         ['self.gunner_actions.onProc_Gunner', 'self.priest_actions.onProc_Priest', 'crate::jobs::common::process',
          'self.gunner_actions.process', 'self.priest_actions.process', 'mage.process', 'fighter.process',
          'job.process', 's.onProc_Swordman', 'mage.onProc_Mage', 'fighter.onProc_Fighter']),
        (jobs / 'player/room.rs', 'leave_room_objects', ['mage.onEndMap_Mage', 'f.onEndMap_Fighter', 'self.gunner_actions.onEndMap_Gunner', 's.onEndMap_Swordman']),
        (jobs / 'gunner/callbacks.rs', 'validate_state', ['GetSkillLevel']),
        (jobs / 'swordman/callbacks.rs', 'onEndState_Swordman', ['letprevious=GetState', 'GetSkillLevel', 'ifstate!=GetState']),
        (ROOT / 'crates/client/src/dungeon/party.rs', 'receive_inner', ['self.combat.battle.receive_remote_skill_effect']),
        (ROOT / 'crates/game/src/dungeon/battle/peer/skill_effect.rs', 'receive_remote_skill_effect',
         ['dispatch_profession_effect', 'player.receive_object_effect', 'self.receive_apc_object_effect',
          'dispatch_target_effect', 'dispatch_character_effect']),
        (jobs / 'player/notifications.rs', 'receive_skill_effect', ['self.gunner_actions.onChangeSkillEffect_Gunner', 'mage.onChangeSkillEffect_Mage']),
        (jobs / 'gunner/spitfire/mod.rs', 'receive_c4_effect', ['t.c4.onChangeSkillEffect_C4Remote']),
        (jobs / 'gunner/spitfire/napalm/mod.rs', 'receive_napalm',
         ['self.fire_napalm', 'expected.accepts', '.skill_motion']),
        (jobs / 'gunner/spitfire/napalm/mod.rs', 'fire_napalm',
         ['.packet', 'launch.accepts', '.seek_frame', 'self.revolver_flash', 'world.skill_motion']),
        (obj, 'update_on_map', ['self.advance_action_events']),
        (obj, 'advance_with_source', ['self.retire_objects']),
        (lifecycle, 'advance_action_events', ['ProcAnimation', 'self.event(Event::Frame',
                                             'self.event(Event::End', 'self.event(Event::Tick']),
        (lifecycle, 'retire_objects', ['self.notify_removals', 'self.collect_outputs',
                                      'self.preserve_creation_sources', 'self.instances.retain',
                                      'self.spawn_last_action']),
        (lifecycle, 'receive_registered_removal', ['self.remove_peer_object']),
        (lifecycle, 'receive_forced_removal', ['self.remove_peer_object']),
        (game / 'combat/hit_receive.rs', 'receive_hit', ['HitCallback::dispatch', 'environment.target_is_active',
                                                        'environment.character_hit_effects', 'environment.character_hit_finished']),
    ):
        lines = path.read_text().splitlines()
        if name == 'receive_napalm':
            # 角色只选枪手，真正的分段、校验与消费在 Gunner 同名方法。
            outer, start = api.definitions(path)[name]
            prefix = ''.join(lines[outer-1:lines.index('    }', outer)])
            api.require(prefix.count('g.receive_napalm(') == 1 and prefix.count('self.profession.gunner_mut()') == 1, name)
        else:
            start, = api.definitions(path)[name]
        indent = re.match(r'\s*', lines[start-1])[0]
        end = lines.index(indent+'}', start)
        body = ''.join(line.partition('//')[0] for line in lines[start-1:end])
        body = re.sub(r'\s+', '', body)
        previous = -1
        for call in calls:
            needle = call if '(' in call else call+'('
            pos = body.find(needle)
            api.require(pos > previous and body.count(needle) == 1, (path, name, call))
            previous = pos


def verify_effects():
    """核对角色四字节路径只借用职业技能标识。实际有效性仍由职业的原接收方法判定。"""
    jobs = ROOT / 'crates/game/src/jobs'
    code = (jobs / 'player/skill_effect.rs').read_text()
    # 附加区字节数允许按协议定宽匹配，技能编号仍须由职业常量选择。
    widths = re.findall(r'match data\.len\(\) \{(.*?)^    \}', code, re.M | re.S)
    api.require(len(widths) == 1 and re.findall(r'^        (\d+)\s*=>', widths[0], re.M) == ['10', '6'], '回复与吸收宽度')
    checked = code.replace(widths[0], re.sub(r'^        (?:10|6)\s*=>', '', widths[0], flags=re.M))
    api.require(not re.search(r'^\s*\d+\s*=>', checked, re.M), '角色分派重复登记了技能编号')
    for key, handler, sender, symbol in (
        ('gunner::LAUNCHER_CANNON', 'receive_cannon_release', 'gunner/launcher/cannon/mod', 'ID'),
        ('gunner::NAPALM', 'receive_napalm_release', 'gunner/spitfire/napalm/mod', 'NAPALM'),
        ('gunner::ranger_awakening::DESPERADO', 'receive_desperado_speed', 'gunner/ranger/awakening/mod', 'DESPERADO'),
        ('monk::MACHINE_GUN_JAB', 'receive_machine_jab', 'priest/monk/input', 'MACHINE_GUN_JAB'),
        ('broom::BLACK_MANTLE', 'receive_mantle', 'mage/witch/broom/dark', 'BLACK_MANTLE'),
        ('striker_combo::BEAT', 'receive_random_kick', 'fighter/striker/beat/mod', 'BEAT'),
        ('teana::TEANA', 'receive_bellatrix_swing', 'mage/battle_mage/teana/combat', 'TEANA'),
    ):
        api.require(code.count(handler) == 1 and re.search(re.escape(key)+r' => [^\n]*'+handler, code), key)
        source = (jobs / (sender+'.rs')).read_text()
        production = re.sub(r'//[^\n]*', '', source)
        api.require(re.search(r'(?:skill:\s*|notify\(r,\s*)'+symbol+r' as u8', production), sender)
        target = {'receive_random_kick': 'fighter/striker/combo/peer',
                  'receive_mantle': 'player/notifications'}.get(handler, sender)
        path = jobs / (target+'.rs')
        lines = path.read_text().splitlines()
        # 角色只借出所需字段。先验外层唯一交付，再在实际消费方法验证技能号、载荷与身份。
        consumers = {
            'receive_cannon_release': 'receive_cannon_release',
            'receive_desperado_speed': 'receive_desperado_speed',
            'receive_napalm_release': 'receive_napalm_release',
            'receive_machine_jab': 'onChangeSkillEffect_MachineGunJab',
            'receive_random_kick': 'onChangeSkillEffect_RandomKick',
        }
        consumer = consumers.get(handler)
        positions = api.definitions(path)[handler]
        if consumer:
            if consumer == handler:
                outer, start = positions
            else:
                outer, = positions
                start, = api.definitions(path)[consumer]
            prefix = ''.join(lines[outer-1:lines.index('    }', outer)])
            api.require('SkillEffectPacket<4>' in prefix and prefix.count('.'+consumer+'(') == 1, handler)
        else:
            start, = positions
        end = lines.index('    }', start)
        body = ''.join(lines[start-1:end])
        api.require('SkillEffectPacket<4>' in body, handler)
        if consumer:
            api.require('IsMyControlObject(' in body and 'network_identity' in body, handler)
        if handler == 'receive_mantle':
            api.require('mage.broom.receive(' in body, handler)
            body = (jobs / 'mage/witch/broom/mod.rs').read_text()
            api.require('(BLACK_MANTLE, [a, b, c, d])' in body, handler)
        else:
            api.require(re.search(r'\.skill\)?\s*!=\s*'+symbol+r'\b', body), handler)


def review(rows):
    """按 B 登记号挂回原表，独立保留同名的不同受体、分支和消费点。"""
    callbacks.callback_review(rows)
    negative(rows)
    verify_callback_links(rows)
    verify_calls()
    verify_effects()
    groups = {i: group for ids, group, _ in callbacks.GROUPS for i in ids}
    results = {}
    for kind, batches in [('实改', CHANGED), ('复用', REUSED), ('原路径', EXISTING),
                          ('角色协调', COORDINATED), ('局部证据', UNPROVEN)]:
        for batch, ids in batches.items():
            for i in ids:
                api.require(i not in results, i)
                results[i] = (kind, batch)
    for i, row in enumerate(rows, 1):
        group = groups.get(i, '后期职业')
        if row['参数类型或声明'].startswith('(CNAvenger'):
            status, scope = '阶段外', '后期职业'
        elif row['Rust对照'] == '脚本适配':
            status, scope = '阶段外', '脚本宿主'
        elif i in MISSING:
            status, scope = '缺同版依据', group
        elif i in OUTSIDE:
            status, scope = '阶段外', group
        else:
            api.require(i in results, f'B{i} 未说明本阶段处理方式')
            status, scope = results[i]
        api.require(i not in results or results[i] == (status, scope), i)
        if i in results:
            api.require(row['Rust入口'] and row['Rust复用边界'], i)
        yield row['编号'], status, scope, group, 'index.html#'+row['编号']


def main():
    """从当前源码重建轻量清单。原表及检索页仍是唯一的签名和逐项定位来源。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path)
    args = parser.parse_args()
    with api.TABLE.open(encoding='utf-8-sig') as src:
        rows = [r for r in csv.DictReader(src, delimiter='\t') if r['分类'] == '回调']
    result = list(review(rows))
    print(len(result), collections.Counter(r[1] for r in result))
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open('w', encoding='utf-8', newline='') as out:
            writer = csv.writer(out, delimiter='\t', lineterminator='\n')
            writer.writerow(['编号', '验收范围', '核查项', '成员审查组', '主表定位'])
            writer.writerows(result)


if __name__ == '__main__':
    main()
