"""在独立源码副本测量角色结构和同一 PVF 的六职业实例，只执行一个库测试。"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
OUT = ROOT / "artifacts/skill-architecture/phase11"
sys.path.insert(0, str(ROOT / "tests/skill_architecture"))
import run
from phase11 import BASELINE as BEFORE, FILES, LINKS

TEST = "jobs::player::phase11_layout::measure_players"
PROBE = r"""

#[cfg(test)]
mod phase11_layout {
    use super::PlayerCharacter;
    use crate::jobs::{fighter::Fighter, gunner::{self, Gunner}, mage::native::Mage, priest, swordman::Swordman};
    use std::{
        alloc::{GlobalAlloc, Layout, System},
        hint::black_box,
        mem::size_of,
        sync::atomic::{AtomicIsize, AtomicUsize, Ordering::Relaxed},
    };

    struct Probe;
    #[global_allocator]
    static ALLOCATOR: Probe = Probe;
    static LIVE: AtomicIsize = AtomicIsize::new(0);
    static REQUESTS: AtomicUsize = AtomicUsize::new(0);

    /// 单进程只执行此测试。记录 Rust 向系统申请的字节数，不包含分配器自身的额外开销。
    fn record(p: *mut u8, delta: isize) -> *mut u8 {
        if !p.is_null() {
            LIVE.fetch_add(delta, Relaxed);
            REQUESTS.fetch_add(1, Relaxed);
        }
        p
    }

    // 每次系统分配仅转交一次，成功才计入。计数只做原子运算，避免分配器内部再分配。
    unsafe impl GlobalAlloc for Probe {
        /// 一般分配沿用原布局。
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            record(unsafe { System.alloc(layout) }, layout.size() as isize)
        }

        /// 清零分配也按实际请求大小统计。
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            record(unsafe { System.alloc_zeroed(layout) }, layout.size() as isize)
        }

        /// 释放时扣除对应请求的全部大小。
        unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
            unsafe { System.dealloc(p, layout) };
            LIVE.fetch_sub(layout.size() as isize, Relaxed);
        }

        /// 调整大小按一次请求计数，失败时原指针仍有效。
        unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            record(unsafe { System.realloc(p, layout, size) }, size as isize - layout.size() as isize)
        }
    }

    /// 六职业共用等级、初始职业、武器列、坐标、初始时刻和空输入，只保留客户端实际装入的初始技能。
    fn sample(a: &dnf_pvf::Archive, job: u8) -> anyhow::Result<serde_json::Value> {
        let start = LIVE.load(Relaxed);
        let requests = REQUESTS.load(Relaxed);
        let mut actor = PlayerCharacter::load_job(a, job, [300., 300., 0.], 0, 0, 60, 0)?;
        let loaded = LIVE.load(Relaxed);
        let loaded_requests = REQUESTS.load(Relaxed);
        actor.update(0, &Default::default(), None)?;
        let ready = LIVE.load(Relaxed);
        let ready_requests = REQUESTS.load(Relaxed);
        actor.update(16, &Default::default(), None)?;
        black_box(&actor);
        let idle = LIVE.load(Relaxed);
        let idle_requests = REQUESTS.load(Relaxed);
        let skills = actor.runtime.skills.skills.len();
        let layers = actor.effects.animations.len();
        let state = actor.runtime.action.state;
        drop(actor);
        let released = LIVE.load(Relaxed);
        assert_eq!(state, crate::character::state::CharacterState::Standing);
        Ok(serde_json::json!({
            "job": job,
            "skills": skills,
            "layers": layers,
            "load_live_bytes": loaded - start,
            "load_requests": loaded_requests - requests,
            "first_frame_net_bytes": ready - loaded,
            "first_frame_requests": ready_requests - loaded_requests,
            "idle_frame_net_bytes": idle - ready,
            "idle_frame_requests": idle_requests - ready_requests,
            "live_bytes": idle - start,
            "bytes_released_by_drop": idle - released,
            "retained_after_drop_bytes": released - start,
            "inline_plus_released_bytes": size_of::<PlayerCharacter>() as isize + idle - released
        }))
    }

    /// 同一归档先让各职业完成一次冷启动，再各取两次独立的完整构造与销毁观测，保留每次原值。
    #[test]
    fn measure_players() -> anyhow::Result<()> {
        let a = crate::test_archive()?;
        let sizes = serde_json::json!({
            "PlayerCharacter": size_of::<PlayerCharacter>(),
            "Mage": size_of::<Mage>(),
            "Fighter": size_of::<Fighter>(),
            "Gunner": size_of::<Gunner>(),
            "GunnerActions": size_of::<gunner::Actions>(),
            "PriestActions": size_of::<priest::Actions>(),
            "Swordman": size_of::<Swordman>()
        });
        for job in 0..=5 {
            drop(sample(&a, job)?);
        }
        let mut samples = Vec::with_capacity(12);
        for _ in 0..2 {
            for job in 0..=5 {
                samples.push(sample(&a, job)?);
            }
        }
        let data = serde_json::json!({"size_of": sizes, "samples": samples});
        println!("PHASE11_LAYOUT={data}");
        Ok(())
    }
}
"""


def snapshot(folder, version):
    """旧版只导出指定提交，新版复制当前工作树，资源和依赖缓存指向同一目录。"""
    if version == "before":
        run.archive_sources(folder, BEFORE, FILES, LINKS)
    else:
        for name in FILES:
            src = ROOT / name
            if src.is_dir():
                shutil.copytree(src, folder / name, symlinks=True)
            else:
                shutil.copy2(src, folder / name)
        for name in LINKS:
            (folder / name).symlink_to(ROOT / name, target_is_directory=True)
    source = folder / "crates/game/src/jobs/player.rs"
    assert source.is_file() and source.resolve().is_relative_to(folder.resolve())
    hashes = run.manifest(folder, ("crates/**/*.rs", "crates/**/Cargo.toml", "Cargo.lock", "Cargo.toml"))
    with source.open("a", encoding="utf-8") as stream:
        stream.write(PROBE)
    return hashlib.sha256(json.dumps(hashes, sort_keys=True).encode()).hexdigest()


def compare(before, after):
    """比较相同工具链、探针与资源的两次测量，合并角色本体和销毁时实际释放的堆空间。"""
    old, new = (json.loads(p.read_text()) for p in (before, after))
    assert old["revision"] == BEFORE and old["version"] == "before" and new["version"] == "after"
    for key in ("rustc", "probe_sha256", "pvf_sha256", "level", "grow_type", "weapon_kind", "clocks_ms"):
        assert old[key] == new[key], key
    for report in (old, new):
        assert [row["job"] for row in report["samples"]] == list(range(6)) * 2
        assert report["samples"][:6] == report["samples"][6:]
    print("PlayerCharacter", old["size_of"]["PlayerCharacter"], new["size_of"]["PlayerCharacter"])
    print("职业号 旧总字节 新总字节 节省字节 旧空闲分配 新空闲分配")
    for a, b in zip(old["samples"][:6], new["samples"][:6], strict=True):
        assert (a["job"], a["skills"], a["layers"]) == (b["job"], b["skills"], b["layers"])
        assert a["retained_after_drop_bytes"] == b["retained_after_drop_bytes"] == 0
        total = "inline_plus_released_bytes"
        print(a["job"], a[total], b[total], a[total] - b[total], a["idle_frame_requests"], b["idle_frame_requests"])
        assert b[total] < a[total], b["job"]
        assert b["idle_frame_requests"] == 0 and b["idle_frame_net_bytes"] == 0, b["job"]


def main():
    """单版输出 JSON，或对照同一环境中已经完成的两份采样。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", choices=["before", "after", "compare"])
    parser.add_argument("reports", type=Path, nargs="*")
    args = parser.parse_args()
    if args.version == "compare":
        if len(args.reports) != 2:
            parser.error("compare 需要旧版和新版的两份 JSON")
        return compare(*args.reports)
    if args.reports:
        parser.error("单版采样不接受已有报告")
    version = args.version
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="layout-", dir=OUT) as tmp:
        folder = Path(tmp)
        identity = snapshot(folder, version)
        cmd = [*run.cargo("test"), "-p", "dnf-game", "--lib", "--",
               "--test-threads=1", "--nocapture", "--exact", TEST]
        env = dict(os.environ, RUST_MIN_STACK=str(32 << 20), CARGO_NET_OFFLINE="true",
                   CARGO_TARGET_DIR=str(ROOT / "target"), DNF_TEST_PYTHON=sys.executable)
        pvf = run.digest(ROOT / "dnf-client/Script.pvf")
        print(version, " ".join(cmd), file=sys.stderr, flush=True)
        result = subprocess.run(cmd, cwd=folder, text=True, env=env, stdout=subprocess.PIPE)
        if result.returncode or "1 passed; 0 failed" not in result.stdout:
            raise RuntimeError(result.stdout[-3000:])
        payload, = re.findall(r"PHASE11_LAYOUT=(\{.*\})", result.stdout)
        report = json.loads(payload)
        assert [r["job"] for r in report["samples"]] == list(range(6)) * 2
        assert pvf == run.digest(ROOT / "dnf-client/Script.pvf")
        report.update(version=version, revision=BEFORE if version == "before" else None,
                      pvf_sha256=pvf, sources_sha256=identity, probe_sha256=hashlib.sha256(PROBE.encode()).hexdigest(),
                      rustc=subprocess.check_output(["rustc", "-Vv"], cwd=folder, text=True),
                      clocks_ms=[0, 16], level=60, grow_type=0, weapon_kind=0,
                      repeated_samples_equal=report["samples"][:6] == report["samples"][6:])
        print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
