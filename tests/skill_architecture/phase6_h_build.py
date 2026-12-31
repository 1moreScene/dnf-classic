"""检查冻结的两棵源码树。只在各自副本中接入 H 的首房、出生抽样和怪物轨迹输入。"""
import argparse
import difflib
import json
import os
from pathlib import Path
import shutil
import subprocess

import phase6_followup as pair
import phase6_h_frozen as frozen
import run

P = pair.P
TRACK = 'tests/skill_architecture/phase6/controlled/trajectory_test.rs'
ARCHIVED_TRACK = 'tests/skill_architecture/phase6/controlled/trajectory.rs'
BUILDER = 'tests/skill_architecture/phase6_h_build.py'
BATTLE = 'crates/game/src/dungeon/battle.rs'
SERVER = 'crates/server/src/dungeon.rs'
CLIENT = 'crates/client/src/dungeon/party.rs'
BINS = ['dnf-server', 'dnf-client']
TAGS = ('before', 'after')


def history(tag):
    """限定原 H 的两份实录，读取前核实会话和登录前的配置。"""
    folder = P / 'live' / ('h-' + tag)
    hashes = run.compare.read(folder / 'hashes.json')
    for name in ('session.json', 'stamp.json'):
        assert run.digest(folder / name) == hashes[name]
    return run.compare.read(folder / 'session.json')


def inputs():
    """源程序、轨迹入口和房间选择依据独立于跑场记录。"""
    return run.manifest(run.ROOT, [TRACK, BUILDER, 'tests/skill_architecture/phase6_h_frozen.py',
        'tests/skill_architecture/phase6_followup.py', 'tests/skill_architecture/run.py', 'Cargo.lock',
        'Cargo.toml', 'rust-toolchain.toml', 'artifacts/skill-architecture/phase6/live/h-*/session.json'])


def entries(root):
    """按 H 的实际地图挑选合法候选，保留原控制端和原对等报文收发。"""
    row = history('before')['frames'][0][1][1]
    start = row['start']['position']
    boss = row['boss']
    index = row['map_index']
    original = {p: (root / p).read_text() for p in [CLIENT, SERVER, BATTLE]}
    result = dict(original)

    def change(path, old, new):
        """严格限定每个替换位置。"""
        assert result[path].count(old) == 1, (path, old)
        result[path] = result[path].replace(old, new)

    server = result[SERVER]
    change(SERVER, server[server.index('let Some(&index) = eligible.indices.choose'):server.index('let info = DungeonInfo {', server.index('let Some(&index) = eligible.indices.choose'))],
           f'''let start = {start};
            let boss = {boss};
            let index = eligible.indices.iter().copied().find(|&i| {{
                let m = &entry.script().mazes[i];
                m.start_map.contains(&start) && m.boss_map.contains(&boss)
            }}).context("missing H maze")?;
            let maze = &entry.script().mazes[index];
            ''')
    change(SERVER, server[server.index('let map_index = *maps\n                .initial_maps'):server.index('.context("missing initial MAP")?;') + len('.context("missing initial MAP")?;')],
           f'''let map_index = {index};
            assert!(maps.initial_maps(&info, maze, start)?.contains(&map_index));''')
    change(SERVER, 'let seed = play::room_random::fresh_seed();',
           'let seed = std::env::var("DNF_H_SEED")?.parse::<u32>()?;')
    change(CLIENT, 'room.spawn(active.actor_id, active.player.runtime.footprint)?',
           '''room.spawn(std::env::var(format!("DNF_H_SPAWN_{}", getJob(&active.player.skill_environment)))?
        .parse::<u16>()?, active.player.runtime.footprint)?''')
    change(BATTLE, 'self.distribute(player, others, now);',
           'if !phase6_replay::prepare(self, player, now)? { self.distribute(player, others, now); }')
    marker = 'if self.dragon_hidden() || self.air_detonated() || self.rx78_detonated() || self.lantern_detonated(){return Ok(())}'
    change(BATTLE, marker, 'phase6_replay::place(self, now)?;\n        ' + marker)
    change(BATTLE, 'if self.hp == 0 || paused {',
           'if self.hp == 0 || paused || phase6_replay::driven(self) {')
    result[BATTLE] += f'\nmod phase6_replay {{\n    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../{TRACK}"));\n}}\n'
    patch = ''.join(''.join(difflib.unified_diff(original[p].splitlines(True), s.splitlines(True), p, p))
                    for p, s in result.items())
    return result, patch


def replay_inputs(folder, expected, current):
    """复核旧轨迹时按原文件名和当时封存的构建脚本计算摘要，保留其余输入的逐项校验。"""
    if ARCHIVED_TRACK not in expected:
        return current
    assert TRACK not in expected
    copies = folder.parent
    builder = copies / Path(BUILDER).name
    if not builder.is_file():
        # 第七阶段复用了第六阶段的同一份构建脚本，程序清单保留了它的摘要。
        builder = pair.P / 'controlled/build-3' / Path(BUILDER).name
    track = copies / Path(ARCHIVED_TRACK).name
    files = current.copy()
    digest = files.pop(TRACK)
    files[ARCHIVED_TRACK] = run.digest(track) if track.is_file() else digest
    files[BUILDER] = run.digest(builder)
    # 阶段七的受控程序还登记了乱射探针驱动。旧版应对照改动挂载点前的封存副本。
    followup = 'tests/skill_architecture/phase7_followup.py'
    if followup in expected:
        files[followup] = run.digest(run.OUTPUT / 'phase9/original' / followup)
    return files


def verify(folder, tag):
    """重建期望副本和差异，避免共享缓存串版。"""
    root, src = frozen.sources(tag)
    record = run.compare.read(folder / 'program.json')
    edit, diff = entries(root)
    assert record['sources'] == src and record['inputs'] == replay_inputs(folder, record['inputs'], inputs())
    track = TRACK
    if ARCHIVED_TRACK in record['inputs']:
        track = ARCHIVED_TRACK
        assert edit[BATTLE].count(TRACK) == diff.count(TRACK) == 1
        edit[BATTLE] = edit[BATTLE].replace(TRACK, track)
        diff = diff.replace(TRACK, track)
    assert (folder / 'inputs.diff').read_text() == diff
    assert record['executables'] == run.manifest(folder, BINS)
    assert run.manifest(folder / 'source', pair.CODE) == {**src, **{k: pair.sha(v) for k,v in edit.items()}}
    assert run.digest(folder / 'source' / track) == record['inputs'][track]
    assert record['compile'] == run.digest(folder / 'compile.log')
    assert record['rustc'] == run.compare.read(P / 'entry/baseline.json')['rustc']
    return record['executables']


def build(folder, tag):
    """同一缓存依次编译两个临时树，保留实际执行文件及注入差异。"""
    root, src = frozen.sources(tag)
    fixed = inputs()
    folder.mkdir()
    home = folder / 'source'
    shutil.copytree(root / 'crates', home / 'crates')
    for name in ('config', 'tools', 'dnf-client', 'raw-exe', 'docs'):
        (home / name).symlink_to(run.ROOT / name, target_is_directory=True)
    for name in ('Cargo.lock', 'Cargo.toml', 'rust-toolchain.toml'):
        assert run.digest(root / name) == fixed[name]
        shutil.copy2(root / name, home / name)
    (home / TRACK).parent.mkdir(parents=True)
    shutil.copy2(run.ROOT / TRACK, home / TRACK)
    assert run.manifest(home, pair.CODE) == src
    edit, diff = entries(root)
    (folder / 'inputs.diff').write_text(diff)
    for path, text in edit.items():
        (home / path).write_text(text)
    cmd = [*run.cargo('build'), '-p', 'dnf-client', '-p', 'dnf-server', '--bins']
    rustc = subprocess.check_output(['rustc', '-Vv'], text=True, cwd=home)
    record = dict(tag=tag, inputs=fixed, sources=src, rustc=rustc, command=cmd,
                  entries=run.manifest(home, edit), patch=run.digest(folder / 'inputs.diff'))
    (folder / 'inputs.json').write_text(json.dumps(record, indent=1))
    target = P / 'target'
    log = run.execute(home, folder, 'compile', cmd, CARGO_TARGET_DIR=str(target), CARGO_INCREMENTAL='0')
    for name in ['game','client','server']:
        assert f'Compiling dnf-{name} ' in log and str(home / 'crates' / name) in log
    for name in BINS:
        shutil.copy2(target / 'debug' / name, folder / name)
    record.update(executables=run.manifest(folder, BINS), compile=run.digest(folder / 'compile.log'))
    (folder / 'program.json').write_text(json.dumps(record, indent=1))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    out = args.output.resolve()
    if not args.check:
        out.mkdir()
        shutil.copy2(__file__, out)
    for version in TAGS:
        if not args.check:
            build(out / version, version)
        print(version, verify(out / version, version), flush=True)
