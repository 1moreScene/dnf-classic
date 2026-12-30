"""逐项复核男女枪手的原版登记和武器效果列，列出本轮换装动作测试的覆盖范围。"""
from collections import Counter
import csv
from hashlib import sha256
import os
from pathlib import Path
import re
import sys

from item_script_research import decode, registry
from version_manifest import load_sources

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests"))
from reference_pvf import Archive


def cases(job):
    """仅登记换装测试中实际发动的技能或实际生效的被动。动作限制由角色状态判断。"""
    groups = {
        "air_raid": [35],
        "gseries": [80, 81, 96] if job == 5 else [80, 81],
        "other_ground_skills": [3, 4, 7, 14, 10, 26, 60, 62, 28, 29, 43, 46, 50, 59, 63, 83, 1, 2, 31, 38,
                                57, 58, 76, 77, 78] + ([67, 70] if job == 2 else [98]),
        "cast_and_slide": [30, 33, 37],
        "grenade_robot_cross_corona": [27, 48, 56, 79],
        "lift_and_headshot": [5, 11, 20, 47],
        "tread_and_spriggan": [6],
        "napalm_and_photon": [53],
        "profession_cannon": [73],
        "profession_multi": [72],
        "profession_walk": [15],
        "profession_dance": [9],
        "profession_independent": [12, 13, 36, 39, 40, 45, 51, 71, 75, 54 if job == 2 else 97],
    }
    if job == 2:
        groups.update(advanced_shot_peer=[69], profession_desperado=[64])
    else:
        groups.update(profession_twin=[100])
    return {i: "gunner_switch_" + case for case, ids in groups.items() for i in ids}


def read_pair(original, local, path):
    """仅比较实际引用的原文件，允许项目归档中与本次无关的宽屏改动。"""
    data = original.read(path)
    if data != local.read(path):
        raise ValueError(f"资源不一致 {path}")
    return data


def audit(stream):
    """直接遍历两套 LST，对照既有转职清单中的名称和哈希，保留无武器标签及未开放的项目。"""
    source = Path(os.environ.get("CITRIS60") or load_sources()["client"])
    original = Archive.open(source / "Script.pvf")
    local = Archive.open(ROOT / "dnf-client/Script.pvf")
    index = "skill/skilllist.lst"
    read_pair(original, local, index)
    paths = {item["id"]: item["path"] for item in registry(original, index)}
    writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
    writer.writerow(["职业", "编号", "原名", "类型", "weapon effect type", "换装动作测试", "路径", "SHA-256"])
    for job, roster in ((2, "gunner-launcher"), (5, "at_launcher_roster")):
        with (ROOT / f"docs/pvf-script/evidence/{roster}.tsv").open(encoding="utf-8") as file:
            evidence = {int(row["id"]): row for row in csv.DictReader(file, delimiter="\t")}
        read_pair(original, local, paths[job])
        tests = cases(job)
        kinds, effects = Counter(), Counter()
        for item in registry(original, paths[job]):
            number, path = item["id"], item["path"]
            row = evidence.pop(number)
            raw = read_pair(original, local, path)
            if path != row["path"] or sha256(raw).hexdigest() != row["sha256"]:
                raise ValueError(f"登记或原档与证据不一致 {job}/{number}")
            text = decode(raw)[1]
            fields = dict(re.findall(r"\[(type|weapon effect type)\]\s*`\[([^\]]+)\]`", text))
            kind = fields["type"]
            effect = fields.get("weapon effect type", "")
            kinds[kind] += 1
            effects[effect] += 1
            writer.writerow([job, number, row["name"], kind, effect, tests.get(number, ""), path, row["sha256"]])
        if evidence or sum(kinds.values()) != 120:
            raise ValueError(f"未核完职业 {job} 的登记")
        print(job, dict(kinds), dict(effects), len(tests), file=sys.stderr)


if __name__ == "__main__":
    audit(sys.stdout)
