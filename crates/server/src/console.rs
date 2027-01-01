//! 本地频道控制台只读服务进程的标准输入，不在玩家协议中注册管理命令。
use crate::{
    Shared,
    party::{Delivery, SystemTarget},
};
use anyhow::{Context, Result, bail};
use std::{
    io::{self, BufRead, Write},
    sync::Arc,
};

pub const HELP: &str = "--console 启用本地频道命令，每行一条
  power approve <公会名称>
  power ban <角色名>
  power unban <角色名>
  power schedule <频道> <开始 Unix 秒> <结束 Unix 秒>
  power start <频道> <持续分钟>
  power stop <频道>
  power status <频道>
  exp <城镇在线角色名> <经验增量>
  enchanter <离线角色名>
  expert <副职业编号> <离线角色名>
  player <角色名> <正文>
  party <队伍编号> <正文>
  party-of <队员名> <正文>
  channel <正文>（默认频道）
  channel-id <频道编号> <正文>";

/// 只分隔命令与目标，消息内部的空格原样保留。
fn split(input: &str) -> Result<(&str, &str)> {
    let (head, tail) = input
        .split_once(char::is_whitespace)
        .context("缺少参数，请输入 help")?;
    Ok((head, tail.trim_start()))
}

/// 解析本地管理参数，在线状态、队伍关系和消息编码均交由正式频道处理。
fn send(shared: &Shared, line: &str) -> Result<String> {
    let (command, rest) = split(line)?;
    if command == "power" {
        return crate::party::power_war::console(shared, rest.trim());
    }
    if matches!(command, "enchanter" | "expert") {
        let store = shared
            .lane(crate::channel::OPEN[0])
            .store
            .lock()
            .map_err(|_| anyhow::anyhow!("频道状态不可用"))?;
        let (job, name) = if command == "expert" {
            let (kind, name) = split(rest)?;
            (kind.parse()?, name)
        } else {
            (1, rest)
        };
        // 离线角色没有所属在线频道，只借用一次规则和连接池。
        let worker = store.detached();
        drop(store);
        return worker.grant_expert(name.trim_end(), job);
    }
    if command == "exp" {
        let (name, amount) = split(rest)?;
        let amount = amount.trim_end().parse::<u32>().context("经验增量无效")?;
        return crate::experience::request(shared, name, amount);
    }
    let (target, text) = match command {
        "channel" => (SystemTarget::Channel(crate::channel::OPEN[0]), rest),
        "channel-id" => {
            let (id, text) = split(rest)?;
            let number = id.parse()?;
            if !crate::channel::OPEN.contains(&number) {
                bail!("频道未开放");
            }
            (SystemTarget::Channel(number), text)
        }
        "player" | "party" | "party-of" => {
            let (recipient, text) = split(rest)?;
            let target = match command {
                "player" => SystemTarget::Player(recipient),
                "party" => SystemTarget::Party(recipient.parse().context("队伍编号无效")?),
                _ => SystemTarget::PartyOf(recipient),
            };
            (target, text)
        }
        _ => bail!("未知命令，请输入 help"),
    };
    let channel = match &target {
        SystemTarget::Player(name) | SystemTarget::PartyOf(name) => shared.world.locate(name)?,
        SystemTarget::Channel(n) => *n,
        SystemTarget::Party(id) => shared
            .lane(crate::channel::OPEN[0])
            .store
            .lock()
            .map_err(|_| anyhow::anyhow!("频道不可用"))?
            .parties
            .party_channel(*id)?,
    };
    let store = shared
        .lane(channel)
        .store
        .lock()
        .map_err(|_| anyhow::anyhow!("频道状态不可用"))?;
    let Delivery { recipients, queued } = store.parties.send_system_message(target, text)?;
    Ok(format!("queued={queued} recipients={recipients}"))
}

/// 独立读取本地控制台，输入关闭只结束该线程。输出时已释放 Store 和队列锁。
pub(super) fn start(shared: Arc<Shared>) -> Result<()> {
    std::thread::Builder::new()
        .name("channel-console".into())
        .spawn(move || {
            for line in io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                let line = line.trim_start();
                if line.is_empty() {
                    continue;
                }
                let response = if line.trim_end() == "help" {
                    HELP.to_owned()
                } else {
                    match send(&shared, line) {
                        Ok(result) => result,
                        Err(error) => format!("error={error}"),
                    }
                };
                if writeln!(io::stdout(), "{response}").is_err() {
                    break;
                }
            }
        })?;
    Ok(())
}
