"""将怪物及 APC 的审计标签交给客户端离线混音，独立核查各组的可用叶子。"""
from collections import Counter, defaultdict
from pathlib import Path
import argparse
import json
import re
import subprocess

from audit_monster_audio import ROOT, OUT, records, join, table


def probe(mixer):
    """允许在没有音频设备或窗口的环境中复用预编译入口。"""
    return [mixer] if mixer else [
        'cargo', 'run', '--locked', '--offline', '-q', '-p', 'dnf-client', '--example', 'monster_audio_probe', '--']


def balloons(mixer):
    """逐行重查正文并调用宽屏气泡绘制。此处不经过战斗发言的触发条件。"""
    rows = [('怪物', r['词条'], r['正文'], r['登记ID'], r['脚本'], r['行']) for r in records('script-speech.tsv')]
    rows.extend(('APC', r['reference'], r['text'], r['id'], r['file'], r['line']) for r in records('apc/speech.tsv'))
    result = subprocess.run([*probe(mixer), '--balloons'], text=True, cwd=ROOT, check=True,
                            input=json.dumps([r[:3] for r in rows]), stdout=subprocess.PIPE)
    states = result.stdout.splitlines()
    if len(states) != len(rows) or set(states) - {'已绘制', '未绘制', '无正文'}:
        raise ValueError('气泡结果缺失或格式异常')
    table('balloons.tsv', '类型 词条 正文 登记ID 脚本 行 结果',
          ((*r, state) for r, state in zip(rows, states)))
    print(Counter((r[0], state) for r, state in zip(rows, states)))


def actions(binary):
    """对比静态提取的 ACT 声音标签与游戏 Motion 读取器实际登记的集合。"""
    claims = records('script-sounds.tsv')
    paths = sorted({r['脚本'] for r in claims if r['脚本'].endswith('.act')})
    command = [binary] if binary else [
        'cargo', 'run', '--locked', '--offline', '-q', '-p', 'dnf-game', '--example', 'monster_action_resources', '--']
    result = subprocess.run([*command, ROOT/'dnf-client/Script.pvf'], cwd=ROOT, check=True, text=True,
                            input=json.dumps(paths), stdout=subprocess.PIPE)
    read = set(json.loads(result.stdout)['sounds'])
    missing = {r['声音'] for r in claims if '项目' in r['分支状态']}
    act = {r['声音'] for r in claims if r['脚本'].endswith('.act')}
    report = dict(checked_act=len(paths), rust_tags=len(read), declared=len(act),
                  missing_roots=len(act & missing), seen_by_rust=len(act & read),
                  ignored=sorted(act-read), non_act=sorted(missing-act))
    (OUT/'action-check.json').write_text(json.dumps(report, indent=2, ensure_ascii=False)+'\n')
    print(report)


def gaps(branches, rejected):
    """汇总已核对来源，保留原版构造与同分支发言，排除仅由虚表扫描得到的候选。"""
    owners = defaultdict(set)
    origins = defaultdict(set)
    columns = {'项目缺声音声明': '脚本', '项目缺构造声音': '原生构造',
               '项目缺同分支声音': '原生发言同分支', '项目缺ANI声音': 'ANI 帧声'}
    for row in records('monsters.tsv'):
        for field, source in columns.items():
            for tag in filter(None, row[field].split(',')):
                owners[tag].add(int(row['ID']))
                origins[tag].add(source)
    for row in records('callers.tsv'):
        tag = row['声音标签']
        # 字面量和虚表交集并不证明每个派生类都触发该调用，不能据此扩大已证实的编号集合。
        if tag in owners and row['虚表关联ID']:
            origins[tag].add('项目代码与虚表候选同名')
    samples = defaultdict(set)
    for row in branches:
        if row['根标签'] in owners and '项目' in row['分支状态'] and not row['挂载包']:
            samples[row['根标签']].add(row['声音文件'])
    table('monster-gaps.tsv', '声音标签 登记ID 来源 缺少挂载的声音文件 混音报错', (
        (tag, join(owners[tag]), join(origins[tag]), join(samples[tag]), '是' if tag in rejected else '否')
        for tag in sorted(owners)))
    return dict(ids=len(set().union(*owners.values())), tags=len(owners), samples=len(set().union(*samples.values())),
                rejected=len(rejected.intersection(owners)))


def check_groups(command, branches, mixed):
    """保留首次抽样，另查有可用叶却首次无声的组，避免把随机空选判为资源缺失。"""
    usable = {row['根标签'] for row in branches if row['分支状态'] == '完整'}
    retry = [name for name, state, _ in mixed if name in usable and state == '窗口内无信号']
    counts = Counter()
    trials = 32
    if retry:
        names = retry * trials
        result = subprocess.run(command, text=True, input=''.join(name+'\n' for name in names),
                                stdout=subprocess.PIPE, cwd=ROOT, check=True)
        probes = [line.split('\t') for line in result.stdout.splitlines()]
        if [row[0] for row in probes] != names or any(row[1] == '错误' for row in probes):
            raise ValueError('组抽样顺序异常或播放失败')
        counts.update(name for name, state, _ in probes if state == '有信号')
    table('mix-groups.tsv', '根标签 追加抽取次数 有信号次数', ((name, trials, counts[name]) for name in retry))
    successful = {name for name, state, _ in mixed if state == '有信号'} | counts.keys()
    return dict(usable_roots=len(usable), retried_groups=len(retry), no_signal=sorted(usable - successful))


def check(mixer):
    """完整样本独立请求，随机声组另查根标签，不能把一次抽中当作所有分支通过。"""
    branches = records('audio-branches.tsv')
    labels, leaves, roots = defaultdict(set), set(), set()
    for row in branches:
        name = row['根标签']
        roots.add(name)
        labels[name].update(row['来源'].split(','))
        if row['分支状态'] == '完整':
            leaves.add(row['路径'].split(' → ')[-1])
    names = sorted(roots | leaves)
    command = probe(mixer)
    result = subprocess.run(command, text=True, input=''.join(n + '\n' for n in names),
                            stdout=subprocess.PIPE, cwd=ROOT, check=True)
    mixed = [line.split('\t') for line in result.stdout.splitlines()]
    if [r[0] for r in mixed] != names or any(len(row) != 3 for row in mixed):
        raise ValueError('混音结果缺失或顺序异常')
    table('mix.tsv', '声音标签 入口来源 独立样本 混音结果 首个非零采样帧或错误',
          ((n, join(labels[n]), '是' if n in leaves else '', state, detail) for n, state, detail in mixed))
    rejected = {n for n, state, _ in mixed if state == '错误'}
    project = {r['根标签'] for r in branches if '项目' in r['分支状态']}
    # 代码中的同名字符串只定位候选，重跑后需人工复核这些位置是否确有声音提交。
    sites = defaultdict(list)
    battle = ROOT / 'crates/game/src/dungeon'
    for path in sorted(battle.rglob('*.rs')):
        if ('tests' in path.parts or path.name.endswith('test.rs')
                or path == battle / 'battle/ai_sound/constructor.rs'):
            continue
        for i, line in enumerate(path.read_text().splitlines(), 1):
            for tag in re.findall(r'"([^"]+)"', line.partition('//')[0]):
                if tag in project:
                    sites[tag].append(f'{path.relative_to(ROOT)}:{i}')
    table('callers.tsv', '声音标签 代码位置 虚表关联ID 引用地址', (
        (tag, join(sites[tag]), join(int(n) for r in records('callbacks.tsv')
          if r['声音标签'] == tag for n in r['登记ID'].split(',')),
         join(r['引用地址'] for r in records('callbacks.tsv') if r['声音标签'] == tag))
        for tag in sorted(sites)))
    report = dict(total=len(names), roots=len(roots), leaves=len(leaves), monster_gaps=gaps(branches, rejected),
                  group_check=check_groups(command, branches, mixed),
                  results=Counter(row[1] for row in mixed),
                  leaf_exceptions=[row for row in mixed if row[0] in leaves and row[1] != '有信号'],
                  rejected_project=len(rejected & project), expected_project=len(project),
                  rejected_other=sorted(rejected-project), project_unexpected=sorted(project-rejected))
    (OUT / 'mix.json').write_text(json.dumps(report, indent=2, ensure_ascii=False)+'\n')
    print(report)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--mixer', type=Path, help='已编译的 monster_audio_probe 路径')
    parser.add_argument('--actions', type=Path, help='已编译的 monster_action_resources 路径')
    args = parser.parse_args()
    actions(args.actions)
    check(args.mixer)
    balloons(args.mixer)
