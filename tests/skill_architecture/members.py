"""构建指定源码的探针，用本地 60 版机器码和已有回归用例核对每批行为。"""
import argparse
import os
from pathlib import Path
import subprocess
import sys

import run


def main():
    """各套探针显式传入可执行文件，避免复用其它构建目录下的旧程序。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, default=run.ROOT)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--combat", action="store_true", help="单独运行对象、碰撞与攻击对照")
    group.add_argument("--animation", action="store_true", help="单独运行动画及动画操作对照")
    group.add_argument("--active", action="store_true", help="单独运行活动对象生命和控制端同步对照")
    group.add_argument("--state", action="store_true", help="单独运行状态请求、正文和队列生命周期对照")
    group.add_argument("--timers", action="store_true", help="单独运行活动计时器、自动恢复和 0D 请求对照")
    group.add_argument("--events", action="store_true", help="单独运行动作生命周期和命中通知对照")
    args = parser.parse_args()
    source = args.source.resolve()
    examples = ["skill", "skill_input", "skill_commands", "skill_use", "skill_availability"]
    if args.active:
        examples = ["hp", "hp_request", "mp", "movement_control"]
    if args.animation:
        examples = ["animation", "animation_operations"]
    if args.combat:
        examples = ["critical", "damage", "hit_direction", "relation", "hit_history", "collision", "attack_info"]
    if args.events:
        examples = ["action_lifecycle", "hit_attempt", "hit_dispatch", "hit_receive"]
    probes = examples + (["command"] if "skill_commands" in examples else [])
    if args.timers:
        probes = ["regeneration", "regeneration_runtime"]
        examples = ["regeneration"]
    if args.state:
        probes = ["command"]
        examples = ["state_protocol"]
    flags = [v for s in probes for v in ("--example", s+"_probe")]
    subprocess.run([*run.cargo("build"), "-p", "dnf-game", "--features", "probe", *flags],
                   cwd=source, check=True)
    binary = source/"target/debug/examples"
    suffix = ".exe" if os.name == "nt" else ""
    env = os.environ.copy()
    if args.active:
        subprocess.run([*run.cargo("build"), "--bin", "pvf-tool"], cwd=source, check=True)
        pvf = binary.parent/("pvf-tool"+suffix)
        env["PVF_TOOL"] = str(pvf)
        print("pvf-tool", run.digest(pvf), flush=True)
    if args.events or args.state:
        subprocess.run([*run.cargo("build"), "-p", "dnf-protocol", "--example", "peer_probe"],
                       cwd=source, check=True)
        peer = binary/("peer_probe"+suffix)
        env["PEER_PROBE"] = str(peer)
        print("peer", run.digest(peer), flush=True)
    for name in probes:
        path = binary/(name+"_probe"+suffix)
        print(name, run.digest(path), flush=True)
        env["GAME_"+name.upper()+"_PROBE"] = str(path)
    env["PYTHONPATH"] = os.pathsep.join([str(run.ROOT/"tools"), str(run.ROOT/"tests")])
    suites = ["test_character_"+name+("s" if name == "skill" else "") for name in examples]
    subprocess.run([sys.executable, "-B", "-m", "unittest", "-v", *suites],
                   cwd=run.ROOT, env=env, check=True)


if __name__ == "__main__":
    main()
