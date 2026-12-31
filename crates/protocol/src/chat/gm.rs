//! Citris60-Server 的 NormalizeGmCommandText、ParseGmCommand 和玩家快捷命令。
//! 聊天两端按同一文法校验。账号、角色、地图和可用技能由频道独立核对。

/// GmHandlers.cs 的清房回执。仅频道发出的零类型、零 UID 系统通知可触发控制端清理。
pub const ROOM_CLEARED: &str = "Current room monsters cleared.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command<'a> {
    Level(u8),
    Step(bool),
    Career(u8, u8),
    Reset,
    Skill(u8, u8),
    Currency(u16, u32),
    Cera(u32),
    Rank(u8),
    Item(u32, u32),
    Avatar(u32, u16, u8),
    Fatigue(Option<u16>, bool),
    BlackDiamond(u16),
    Expert(u32),
    CreatureExp(u32),
    CreatureFill(u8),
    Evolve,
    Guild(bool),
    Move(u8, u8),
    Quest(u16, u16),
    AdminTitle,
    PrepareQuests,
    CompleteQuests,
    Upgrade(Effect),
    Kill,
    Revive,
    Score { style: bool, value: u8 },
    Kick(&'a str),
}

/// 强化与增幅待生效标志分别存储，拒绝的操作不消耗标志。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Reinforce,
    Amplify,
    Fail,
    Random,
}

/// 参考服的十进制参数不接受符号、空串、非 ASCII 数字或整数溢出。
fn number<T: std::str::FromStr>(text: &str) -> Option<T> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// GrantGmCurrency、GrantGmCera、物品数量和经验增量均使用正的有符号整型范围。
fn amount(text: &str) -> Option<u32> {
    number(text).filter(|n| (1..=i32::MAX as u32).contains(n))
}

/// 只返回有执行端的完整命令。未识别的命令不转为普通发言。
pub fn parse(text: &str) -> Option<Command<'_>> {
    use Command::*;
    let tail = text
        .strip_prefix("//")
        .or_else(|| text.strip_prefix("/gm "))
        .or_else(|| text.strip_prefix("!gm "))?;
    let words = tail.split_ascii_whitespace().collect::<Vec<_>>();
    Some(match words.as_slice() {
        ["level" | "levelto", n] if *n != "up" && *n != "down" => {
            Level(number(n).filter(|n| (1..=60).contains(n))?)
        }
        ["up"] | ["level", "up"] => Step(true),
        ["down"] | ["level", "down"] => Step(false),
        ["job", g] | ["grow", g] | ["grow", _, g] => Career(number(g).filter(|n| *n <= 4)?, 0),
        ["career", g, a] => Career(
            number(g).filter(|n| *n <= 4)?,
            number(a).filter(|n| *n <= 2)?,
        ),
        ["reset" | "clear"] | ["clear", "skill" | "[all]"] => Reset,
        ["skill", id, lv] | ["add", "skill", id, lv] => {
            Skill(number(id).filter(|n| *n < crate::skill::GUILD_SKILL_FIRST)?, number(lv)?)
        }
        ["gold", n] => Currency(0, amount(n)?),
        ["coin", n] => Currency(1, amount(n)?),
        ["pvp", n] => Currency(2, amount(n)?),
        ["cera", n] => Cera(amount(n)?),
        ["pvprank", n] => Rank(number(n).filter(|n| *n <= 34)?),
        ["item", id, rest @ ..] | ["add", "item", id, rest @ ..] if rest.len() <= 1 => Item(
            number(id).filter(|n| *n > 2)?,
            amount(rest.first().copied().unwrap_or("1"))?,
        ),
        ["avatar", id, rest @ ..] | ["add", "avatar", id, rest @ ..] if rest.len() <= 2 => Avatar(
            number(id).filter(|n| *n > 2)?,
            u16::from(number::<u8>(rest.first().copied().unwrap_or("0"))?),
            number(rest.get(1).copied().unwrap_or("0")).filter(|n| *n < 255)?,
        ),
        ["fatigue" | "stamina"] => Fatigue(None, true),
        ["fatigue" | "stamina", n] => Fatigue(Some(number(n)?), true),
        ["pl", n] => Fatigue(Some(number(n)?), false),
        ["premium", "blackdiamond", days] => {
            BlackDiamond(number(days).filter(|n| (1..=3650).contains(n))?)
        }
        ["expert", "exp", n] => Expert(amount(n)?),
        ["creature", "exp", n] => CreatureExp(amount(n)?),
        ["creature", "fill", n] => CreatureFill(number(n).filter(|n| *n <= 100)?),
        ["creature", "evo" | "evolution"] => Evolve,
        ["guild", "level", "up"] => Guild(true),
        ["guild", "level", "down"] => Guild(false),
        ["move", town, area] | ["move", "area", town, area] => Move(number(town)?, number(area)?),
        ["quest" | "questclear", "all"] => CompleteQuests,
        ["quest" | "questclear", id, rest @ ..] if rest.len() <= 1 => Quest(
            number(id).filter(|n| (1..u16::MAX).contains(n))?,
            number(rest.first().copied().unwrap_or("0"))?,
        ),
        ["hirokun"] => AdminTitle,
        ["mscp"] => PrepareQuests,
        ["upgrade", "success"] | ["next", "reinforce"] => Upgrade(Effect::Reinforce),
        ["upgrade", "fail"] => Upgrade(Effect::Fail),
        ["upgrade", "random"] => Upgrade(Effect::Random),
        ["next", "amplify"] => Upgrade(Effect::Amplify),
        ["killall" | "allkill"] | ["kill", "monster"] => Kill,
        ["revive"] => Revive,
        ["style" | "tech" | "technic", rest @ ..] if rest.len() <= 1 => Score {
            style: words[0] == "style",
            value: number(rest.first().copied().unwrap_or("70")).filter(|n| *n <= 70)?,
        },
        ["踢出", name] => Kick(name),
        _ => return None,
    })
}
