"""核对单段近战的全局调用位置。具体参数、时序和结果由同输入回放检查。"""
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tools'))
import skill_capabilities
import skill_globals
from skill_sources import mask


def branch(lines, start, end, marker):
    """限定到实际的近战收尾或浮空弹分支，其他技能调用相同全局函数不能代替它们。"""
    first, = (n for n in range(start, end + 1) if re.search(marker, lines[n-1].partition('//')[0]))
    indent = re.match(r'^\s*', lines[first-1])[0]
    last = next(n for n in range(first+1, end+1) if lines[n-1].startswith(indent + '}'))
    return first, last


def main():
    """复用全局清单的登记号与业务调用扫描，按调用函数分组，不把导入和测试算作接入。"""
    _, items = skill_globals.rows()
    names = {row['编号']: row['参考API名'] for row in items}
    found, _ = skill_globals.definitions(items)
    calls = skill_globals.consumers(found)
    source = ROOT / 'crates/game/src'
    files = ['jobs/basic.rs', 'jobs/melee.rs', 'jobs/player.rs']
    files.extend(path.relative_to(source) for path in sorted((source / 'jobs/player').rglob('*.rs'))
                 if not path.name.endswith('_test.rs'))
    for file in files:
        for line in mask((source/file).read_text()).splitlines():
            if re.search(r'HardAttack|SingleKick|FastKnee|Windmill|AirRaid|HARD_ATTACK|SINGLE_KICK|FAST_KNEE', line):
                raise ValueError(f'{file} 仍直接分派职业动作 {line}')

    # 每个分支只检查它负责的字段。共享请求、动作安装和指令更新在真正写入的地方核查。
    checks = [
        ('jobs/basic.rs', 'request_matched_skill', 'A1011'),
        ('jobs/basic.rs', 'begin_extra', 'A1010 A1089'),
        ('character/runtime_resources.rs', 'install_attack_info', 'A1090'),
        ('jobs/melee.rs', 'begin', 'A1096 A1095 A1094'),
        ('jobs/basic.rs', 'set_skill_damage', 'A1083 A1084'),
        ('jobs/swordman/common/hard_attack/mod.rs', 'checkExecutableSkill_HardAttack', 'A1049'),
        ('jobs/swordman/common/hard_attack/mod.rs', 'onSetState_HardAttack', 'A1048'),
        ('jobs/fighter/common/single_kick/mod.rs', 'onSetState_SingleKick', 'A1016 A1026 A1047 A1048 A1097 A1098 A1166'),
        ('jobs/gunner/common/fast_knee/mod.rs', 'onSetState_FastKnee', 'A1010 A1332 A1047 A1172 A1206'),
        ('jobs/gunner/common/fast_knee/mod.rs', 'frame_commands', 'A1010 A1026'),
        ('jobs/gunner/common/mod.rs', 'apply_triple_clutch', 'A1096 A1047'),
        ('jobs/gunner/ranger/sonic/mod.rs', 'contact', 'A1026 A1010 A1049'),
        ('jobs/gunner/ranger/sonic/mod.rs', 'enter', 'A1096 A1048 A1094 A1016 A1166 A1084'),
        ('jobs/gunner/common/shooting/mod.rs', 'enter', 'A1096 A1048'),
        ('character/motion_player.rs', 'seek_frame', 'A1046'),
        ('jobs/gunner/common/shooting/mod.rs', 'install_shot', 'A1096 A1100 A1098 A1097 A1047 A1095 A1094'),
        ('jobs/basic.rs', 'multiply_skill_damage', 'A1086 A1185 A1083'),
        ('skill/commands.rs', 'sync_command_state', 'A1146'),
        ('character/skill_availability.rs', 'set_basic_enabled', 'A1146'),
        ('jobs/player.rs', 'start', 'A1346 A1043 A1071'),
        ('jobs/player/update.rs', 'update', 'A1010 A1012 A1071 A1026 A1011'),
    ]
    for file, symbol, keys in checks:
        path = source/file
        lines = path.read_text().splitlines()
        # 排除只有签名的 trait 方法。与源码索引共用声明定位，函数结束以同级右括号为界。
        start, = (n for n in skill_capabilities.definitions(path)[symbol] if not lines[n-1].endswith(';'))
        indent = re.match(r'^\s*', lines[start-1])[0]
        end = lines.index(indent + '}', start) + 1
        if file.startswith('jobs/') and symbol != 'update':
            body = '\n'.join(line.partition('//')[0] for line in lines[start-1:end])
            if re.search(r'\.skills\s*\.skills\b', body):
                raise ValueError(f'{file} {symbol} 绕过公共技能查询')
        if symbol == 'update':
            start, end = branch(lines, start, end, r'^\s*let state\s*=')
            if not any('self.melee_end(' in line for line in lines[start-1:end]):
                raise ValueError('未找到近战结束检查')
        if symbol == 'install_shot':
            start, end = branch(lines, start, end, r'else if skill\s*==\s*Some\(LIFT_SHOT\)')
        if symbol == 'enter' and file.endswith('/shooting/mod.rs'):
            start, end = branch(lines, start, end, r'\+ if skill\s*==\s*Some\(LIFT_SHOT\)')
        if symbol in ('install_shot', 'onSetState_FastKnee'):
            if not any('apply_triple_clutch(' in line.partition('//')[0] for line in lines[start-1:end]):
                raise ValueError(f'{file} {symbol} 未复用三重控制倍率')
        for key in keys.split():
            name = names[key]
            hits = [n for p, n in calls[name]['业务'] if ROOT/p == path and start <= n <= end]
            if not hits:
                raise ValueError(f'{file} {symbol} 未调用 {key} {name}')
            print(key, name, symbol, file, ','.join(map(str, hits)), sep='\t')


if __name__ == '__main__':
    main()
