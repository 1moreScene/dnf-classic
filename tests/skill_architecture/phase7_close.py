"""合并后同时运行第七阶段各批独立测试。按同一份测试输入核对旧程序事件，不把中间版当开工版。"""
import sys
from unittest.mock import patch
import phase7
import phase7_audit
import run

EXTRA = dict(phase7_audit.MODULES, routes=phase7.MODULES['gseries'], motion=phase7.MODULES['gseries'],
             device_source=phase7_audit.MODULES['device_hit'])


def old_gate():
    """确认比较所用运动包预筛为开工工作树中的完整表达式。"""
    saved = phase7.BASE.parent / 'original/crates/client/src/dungeon/party.rs'
    text = saved.read_text()
    start = text.index('dnf_game::jobs::player::PlayerCharacter::fighter_following(header.index,')
    item = text[start:text.index('\n        } else {', start)]
    source = (run.ROOT / phase7.TEST / 'motion_test.rs').read_text()
    assert '\n    Ok(\n' + item + '\n    )\n}' in source


def compare(output, references):
    """各批按原试验顺序逐条比较，核对程序及每个探针的完整指纹。"""
    final = phase7.P / output
    stamp = run.compare.read(final / 'identity.json')
    events = run.compare.read(final / 'events.json')
    assert stamp['tag'] == 'after' and stamp['program'] == run.digest(final / 'game-tests')
    assert stamp['sources'] == run.manifest(run.ROOT,phase7.CODE)
    used = set()
    info = {}
    for name, tag in references:
        directory = phase7.P / name
        old = run.compare.read(directory / 'identity.json')
        assert old['program'] == run.digest(directory / 'game-tests') and old['tag'] == tag
        assert old['base'] == stamp['base'] == phase7.DIGEST
        if tag == 'before':
            assert old['sources'] == run.compare.read(phase7.BASE)['sources']
        else:
            assert old['sources'] == run.compare.read(phase7.P / 'merged/final/game.json')['sources']
        assert old['inputs'].items() <= stamp['inputs'].items()
        previous = run.compare.read(directory / 'events.json')
        keys = {line.split()[1] for line in previous}
        assert keys and not (keys & used)
        used.update(keys)
        assert previous == [line for line in events if line.split()[1] in keys],name
        info[name] = dict(tag=tag, lines=len(previous), old=old['program'], new=stamp['program'])
        print(name, tag, len(previous), '一致')
    rest = [line for line in events if line.split()[1] not in used]
    assert len(rest) == 1 and rest[0].startswith('P7 particle ')
    print(rest[0])
    phase7.write(final/'comparison.json',dict(references=info, motion=rest))


if __name__=='__main__':
    old_gate()
    out, audit, claims, routes = sys.argv[1:]
    with patch.dict(phase7.MODULES, EXTRA):
        phase7.probe(out,'after',list(phase7.MODULES))
    compare(out,[('sweep-before','before'), (audit,'before'), (claims,'after'), (routes,'after')])
