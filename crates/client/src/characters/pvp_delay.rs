//! 开发版手动验证。只读观察真实 13 的分派和待发状态，不介入技能判断。
use dnf_game::global::animation::GetAnimationFrameIndex;
use anyhow::{Result, ensure};
use dnf_game::jobs::player::PlayerCharacter;
use dnf_protocol::{nudp::RESEND_MS, peer::HitPacket};
use std::{
    io::BufRead,
    sync::{
        OnceLock,
        atomic::{AtomicU32, Ordering},
    },
};

static DELAY: OnceLock<AtomicU32> = OnceLock::new();

/// 将调试范围限制在一个 NUDP 重发周期内。该范围不参与任何命中判定。
pub(super) fn parse(value: &str) -> Result<u32> {
    let Ok(ms) = value.trim().parse::<u32>() else {
        anyhow::bail!("请输入 0 到 {RESEND_MS} 的整数毫秒数");
    };
    ensure!(ms <= RESEND_MS, "请输入 0 到 {RESEND_MS} 的整数毫秒数");
    Ok(ms)
}

/// 聊天框、启动参数和终端共用本进程的设置，网络线程在下次轮询时读取。
fn set(ms: u32) {
    let delay = DELAY.get_or_init(|| AtomicU32::new(ms));
    delay.store(ms, Ordering::Relaxed);
    eprintln!("[决斗测试] 本机入站延迟 {ms} ms");
}

/// 输入错误时保留原值，避免误将非法参数当成关闭模拟。
pub(crate) fn set_from_text(value: &str) -> bool {
    match parse(value) {
        Ok(ms) => {
            set(ms);
            true
        }
        Err(error) => {
            eprintln!("[决斗测试] {error}");
            false
        }
    }
}

/// 仅显式指定启动参数的交互窗口读取终端，聊天命令不创建后台线程。
pub(super) fn enable(ms: u32, interactive: bool) -> Result<()> {
    set(ms);
    if interactive {
        eprintln!("[决斗测试] 在此终端输入 0 到 {RESEND_MS} 并回车，0 恢复正常网络");
        std::thread::Builder::new()
            .name("pvp-delay".into())
            .spawn(|| {
                for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                    set_from_text(&line);
                }
            })?;
    }
    Ok(())
}

/// 后台网络线程每次轮询取一次，和游戏帧率及动画暂停无关。
pub(super) fn current() -> Option<u32> {
    DELAY.get().map(|value| value.load(Ordering::Relaxed))
}

pub(crate) struct Contact {
    delay: u32,
    skill: i32,
    frame: Option<usize>,
    already_pending: bool,
}

/// 只抽取受击端回传的本体接触。13 无技能号，记录的是派发时的动作。
pub(crate) fn contact(actor: &PlayerCharacter, packet: &HitPacket) -> Option<Contact> {
    let delay = current()?;
    let r = &actor.runtime;
    Some(Contact {
        delay,
        skill: r.action.current_attack_skill,
        frame: r
            .resources
            .current_motion()
            .and_then(|(_, a)| GetAnimationFrameIndex(a)),
        already_pending: requested(actor, packet),
    })
}

/// 通过职业模块核对本次确认的目标，避免把已有的请求重复计作成功。
fn requested(actor: &PlayerCharacter, packet: &HitPacket) -> bool {
    actor.runtime.pending_request().is_some_and(|request| {
        actor.peer_grab_request(request.state.native_code() as u8, &request.arguments)
            == Some(packet.target)
    })
}

impl Contact {
    /// 输出接触回调结果。仅凭回报本身无法判定是哪一击产生接触。
    pub(crate) fn report(self, actor: &PlayerCharacter, packet: &HitPacket) {
        let result = if packet.stuck {
            "STUCK"
        } else if !self.already_pending && requested(actor, packet) {
            "已申请抓取"
        } else {
            "未申请抓取"
        };
        let frame = self.frame.map_or_else(|| "-".into(), |n| n.to_string());
        eprintln!(
            "[决斗测试] 0x13 目标 {}，入站设置 {} ms，当前技能 {}，动作帧 {frame}，{result}",
            packet.target[1], self.delay, self.skill
        );
    }
}
