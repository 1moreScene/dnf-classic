"""检查女枪炮师 39、41、62、71、93 真实回放的左右朝向、全帧尺寸、触点和退场状态。"""
from hashlib import sha256
from pathlib import Path
import json
import struct
import sys


STAGES = {
    39: ('draw', 'charging', 'charged', 'laser', 'recoil'),
    62: ('vision-cast', 'vision', 'vision-end'),
    71: ('ready', 'charge', 'full', 'shoot', 'explosion'),
}


def verify(root: Path) -> int:
    """核对每次正式动作状态采到的画布和已注册的唯一攻击物件。"""
    checked = set()
    images = {}

    def frame(name: str) -> bytes:
        """按 PNG 原始画幅核实 854 × 480，返回确定性编码的整帧摘要。"""
        source = (root / (name + '.png')).read_bytes()
        assert source.startswith(b'\x89PNG\r\n\x1a\n')
        assert struct.unpack_from('>II', source, 16) == (854, 480), name
        checked.add(name)
        return sha256(source).digest()

    for skill, obj in [(39, 22017), (62, None), (71, 22237)]:
        for direction in [0, 1]:
            prefix = f'{skill}-3-0-{direction}'
            r = json.loads((root / (prefix + '.json')).read_text())
            assert [r['job'], r['skill'], r['right'], r['weapon']] == [5, skill, direction, 32257]
            assert r['end'] == [0] * 4 and r['layers_end'] == r['generators_end'] == 0
            frames = r['frames']
            by_time = {f['t']: f for f in frames}
            assert [f['t'] for f in frames] == sorted(by_time)
            assert r['focus'] in by_time and r['settled'] > r['focus']
            if obj:
                assert {int(k): len(v) for k, v in r['objects'].items()} == {obj: 1}
                assert by_time[r['focus']]['objects'] == [obj]
            else:
                assert not r['objects'] and by_time[r['focus']]['state'] == 14
            assert frames[-1]['state'] == 0 and not frames[-1]['objects']
            shots = {t: frame(f"{prefix}-{t}") for t in by_time}
            stages = r['launcher_stages']
            times = [stages[key] for key in STAGES[skill]]
            assert times == sorted(set(times)), (prefix, stages)
            for key in STAGES[skill]:
                images[skill, direction, key] = shots[stages[key]]
            assert len({shots[t] for t in times}) == len(times), (prefix, stages)
            if skill == 39:
                assert by_time[stages['charged']]['layers'] >= 2
                assert by_time[stages['laser']]['objects'] == [obj]
                assert by_time[stages['recoil']]['state'] == 30
            if skill == 71:
                for key in ('charge', 'full', 'shoot', 'explosion'):
                    assert by_time[stages[key]]['objects'] == [obj]
            if skill == 62:
                assert by_time[stages['vision-end']]['state'] == 0
        for key in STAGES[skill]:
            assert images[skill, 0, key] != images[skill, 1, key], (skill, key)
        if obj:
            for mode in ['left-full', 'right-early']:
                phases = [frame(f'touch/{skill}-{mode}-{p}') for p in ['ready', 'charge', 'attack', 'end']]
                assert phases[1] != phases[2] and phases[2] != phases[3]
    open_icon, sealed, reopened = [frame(f'93-panel-{i}') for i in range(3)]
    assert open_icon == reopened and open_icon != sealed
    return len(checked)


if __name__ == '__main__':
    print(verify(Path(sys.argv[1])))
