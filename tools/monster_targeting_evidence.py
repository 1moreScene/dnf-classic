"""保存固定 EXE 旧式选敌计分的原指令样本，标明属性及极值生产者的验证边界。"""
import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_targeting_exe import scores, extrema, cadence, winners, target_sends, target_receives


def collect():
    """每个原函数输出记录摘要；分数回归不代替候选过滤、极值选择及条件通知的接入。"""
    entries = (0x502080, 0x50EAE0, 0x506BC0, 0x506D90, 0x50C140, 0x4BF9A0,
               0x500DD0, 0x7DC0A0, 0x4C3820, 0x501600, 0x500840, 0x51F090,
               0x4FFC00, 0x494520, 0x505D10, 0x7AB440, 0x7AE9D0, 0x578D60)
    paths = [ROOT / f'artifacts/noirpera/native/c/{entry:08x}.c' for entry in entries]
    return dict(exe_sha256=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                scope='完整执行502080计分、506BC0/506D90/50C140极值、501820时钟、50EAE0选择及500840发送、943037接收分支；各批显式替换外部属性、世界查询或计分/序列化边界，不能等同完整原客户端世界实测',
                functions={f'{entry:X}': hashlib.sha256(path.read_bytes()).hexdigest()
                           for entry, path in zip(entries, paths, strict=True)},
                original_scores=scores(), original_extrema=extrema(), original_cadence=cadence(),
                original_winners=winners(), original_target_sends=target_sends(),
                original_target_receives=target_receives())


def main():
    """生成公共机制证据文件，不改固定映像、游戏资源或原生条件值。"""
    result = collect()
    target = ROOT / 'docs/pvf-script/evidence/monster-targeting.json'
    target.write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n')
    print(len(result['original_scores']), '组原选敌计分，', len(result['original_extrema']),
          '组原极值生产，', len(result['original_cadence']), '组原重选时钟')


if __name__ == '__main__':
    main()
