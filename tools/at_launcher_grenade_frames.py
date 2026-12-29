"""检查女枪炮师 45 和 75 的双向手炮回放、首帧物件、命中与退场。"""
import hashlib
import json
from pathlib import Path
import struct
import sys


def verify(folder: Path):
    """从同版原始指令取子弹数量，按物件第一次出现和真实攻击框确定画面阶段。"""
    source = Path(__file__).resolve().parents[1] / "docs/pvf-script/evidence/at_launcher_grenade.json"
    evidence = json.loads(source.read_bytes())
    rows = []
    phases = {}
    for skill in (45, 75):
        for right in (1, 0):
            prefix = f"{skill}-3-0-{right}"
            doc = json.loads((folder / (prefix + ".json")).read_bytes())
            assert (doc["job"], doc["kind"], doc["right"], doc["weapon"], doc["skill"]) == (
                5, 3, right, 32257, skill)
            assert doc["end"] == [0] * 4 and doc["generators_end"] == doc["layers_end"] == 0
            observed = {int(k): len(v) for k, v in doc["objects"].items()}
            count = len(evidence["sub"][f"5_{right}"])
            assert observed == ({48012: 1, 22206: 1} if skill == 45 else {22260: 1, 22261: count})
            identities = [i for ids in doc["objects"].values() for i in ids]
            assert len(identities) == len(set(identities))
            marks = {}
            times = [f["t"] for f in doc["frames"]]
            assert times == sorted(set(times))
            for frame in doc["frames"]:
                t = frame["t"]
                path = folder / f"{prefix}-{t}.png"
                raw = path.read_bytes()
                assert raw[:8] == b"\x89PNG\r\n\x1a\n" and struct.unpack_from(">II", raw, 16) == (854, 480)
                tag = hashlib.sha256(raw).hexdigest()
                stages = list(map(str, frame["objects"]))
                if t == times[0]:
                    stages.append("first")
                if t == doc["focus"]:
                    stages.append("hit")
                if t == times[-1]:
                    stages.append("end")
                for stage in stages:
                    marks.setdefault(stage, (t, path.name, tag))
            order = ["first", *(["48012", "22206"] if skill == 45 else ["22260", "22261"]), "hit", "end"]
            moments = [marks[k][0] for k in order]
            assert moments == sorted(set(moments)) and set(marks) == set(order)
            assert len({v[2] for v in marks.values()}) >= 4
            phases[skill, right] = marks
            rows.append(dict(skill=skill, right=right, objects=observed, frames=len(times), phase=marks))
        for key in phases[skill, 1]:
            assert phases[skill, 1][key][2] != phases[skill, 0][key][2], (skill, key)
    return rows


def verify_touch(folder: Path):
    """核对技能环双向触点的动作阶段、画布大小和攻击关键帧，完整与局部重绘由 Rust 逐像素比较。"""
    result = {}
    for skill, phases in (
        (45, ["ready", "cursor", "warning", "explosion", "end"]),
        (75, ["ready", "draw", "launch", "split", "explosion", "end"]),
    ):
        for direction in ("left", "right"):
            frames = {}
            expected = phases.copy()
            if skill == 75 and direction == "left":
                expected.insert(expected.index("split"), "charging")
            for stage in expected:
                path = folder / "touch" / f"{skill}-{direction}-{stage}.png"
                raw = path.read_bytes()
                assert raw[:8] == b"\x89PNG\r\n\x1a\n" and struct.unpack_from(">II", raw, 16) == (854, 480)
                frames[stage] = hashlib.sha256(raw).hexdigest()
            assert len(set(frames.values())) == len(expected)
            result[f"{skill}-{direction}"] = frames
        for stage in phases[1:-1]:
            assert result[f"{skill}-left"][stage] != result[f"{skill}-right"][stage]
    return result


if __name__ == "__main__":
    check = verify_touch if "--touch" in sys.argv[2:] else verify
    print(json.dumps(check(Path(sys.argv[1])), indent=2))
