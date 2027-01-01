//! 地下城 TLK 的对话播放与图片定位。A57ED0 先执行普通命令，再画战场的阶段数字。
use crate::random::{interpolate_curve, interpolate_range};
use anyhow::{Result, ensure};
use dnf_protocol::warroom::{BATTLE_PAUSE, BATTLE_SPAWN, RESULT};
use dnf_pvf::{
    Archive,
    town::dungeon::{Talk, TalkAction, TalkImageKind},
};

/// A578F4 和 A57A02 的头像移动、背景淡入淡出共用 300 毫秒。
const TRANSITION: i32 = 300;

#[derive(Clone, Debug)]
pub struct BattleTalk {
    talks: Vec<Talk>,
}

#[derive(Copy, Clone, Debug)]
pub struct TalkImage<'a> {
    pub path: &'a str,
    pub frame: i32,
    pub alpha: u8,
    location: Location,
}

#[derive(Copy, Clone, Debug)]
enum Location {
    Background,
    Fixed([i32; 2]),
    Face { right: bool, appear: bool, age: i32 },
}

impl TalkImage<'_> {
    /// 仅脚本的背景图层允许界面沿宽屏扩展，头像和消息维持原始尺寸。
    pub fn is_background(&self) -> bool {
        matches!(self.location, Location::Background)
    }

    /// A57810 使用当前帧尺寸贴底，左右头像均用 BC7430 减速，坐标交给界面统一居中。
    pub fn position(&self, width: i32, height: i32) -> [i32; 2] {
        match self.location {
            Location::Background => [0, 397],
            Location::Fixed(pos) => pos,
            Location::Face { right, appear, age } => {
                let (from, to) = if right {
                    (640, 640 - width)
                } else {
                    (-width, 0)
                };
                let (from, to) = if appear { (from, to) } else { (to, from) };
                [
                    interpolate_curve(from as f32, to as f32, age, TRANSITION, true) as i32,
                    480 - height,
                ]
            }
        }
    }
}

impl BattleTalk {
    /// B29B84→A58010 载入战场对话。预先检查按名称启动的四个脚本段。
    pub fn load_war_room(pvf: &Archive) -> Result<Self> {
        let talks = Talk::parse(&pvf.read("dungeon/warroom/warroombattletalk.tlk")?)?;
        for name in [
            "battle start",
            "first battle end",
            "last battle start",
            "result",
        ] {
            ensure!(
                talks.iter().any(|talk| talk.name == name),
                "missing TLK {name}"
            );
        }
        Ok(Self { talks })
    }

    /// B29641、B2881F、B28881 写入对话的阶段号；A576A3 从本次进入对应状态开始计时。
    pub fn war_room(&self, state: u8, wave: u32, last: u32, elapsed_ms: i32) -> Vec<TalkImage<'_>> {
        let (name, number) = match state {
            BATTLE_SPAWN if wave == last => ("last battle start", Some(wave)),
            BATTLE_SPAWN => ("battle start", Some(wave)),
            BATTLE_PAUSE if wave == 1 => ("first battle end", Some(wave)),
            RESULT => ("result", None),
            _ => return Vec::new(),
        };
        let Some(talk) = self.talks.iter().find(|talk| talk.name == name) else {
            return Vec::new();
        };
        Self::images(talk, elapsed_ms, number)
    }

    /// A57CA0、A57D60 依次执行到当前等待点。按 A57590 的编号开关，命令不因指针前进自动隐藏。
    fn images(talk: &Talk, elapsed_ms: i32, mut number: Option<u32>) -> Vec<TalkImage<'_>> {
        let mut layers = Vec::new();
        let mut elapsed = elapsed_ms;
        for (index, command) in talk.commands.iter().enumerate() {
            if elapsed < 0 {
                break;
            }
            // A57E25…A57E3A 在首轮结束的第二段提示前清除数字。
            if talk.name == "first battle end" && index == 9 {
                number = None;
            }
            match &command.action {
                TalkAction::Start => {}
                TalkAction::End => return Vec::new(),
                TalkAction::Wait(ms) => elapsed -= ms,
                TalkAction::Enable { target, enable } => {
                    for (id, visible, _, _) in &mut layers {
                        if *id == *target {
                            *visible = *enable;
                        }
                    }
                }
                TalkAction::Image {
                    path,
                    frame,
                    kind,
                    pass,
                } => {
                    let (alpha, location) = match *kind {
                        TalkImageKind::Face { right, appear } => (
                            255,
                            Location::Face {
                                right,
                                appear,
                                age: elapsed,
                            },
                        ),
                        // A57980 调用 BC7400，保留原插值方向和向零截断。
                        TalkImageKind::Background { appear } => {
                            let (a, b) = if appear { (0., 255.) } else { (255., 0.) };
                            (
                                interpolate_range(a, b, elapsed, TRANSITION) as u8,
                                Location::Background,
                            )
                        }
                        // A577EF 读取 EBB880、EBB888 两个两行坐标表。
                        TalkImageKind::Message { line } => {
                            (255, Location::Fixed([139, [416, 442][line]]))
                        }
                    };
                    let first_line = matches!(kind, TalkImageKind::Message { line: 0 });
                    layers.push((
                        command.id,
                        true,
                        first_line,
                        TalkImage {
                            path,
                            frame: *frame,
                            alpha,
                            location,
                        },
                    ));
                    if !pass {
                        elapsed -= TRANSITION;
                    }
                }
            }
        }
        let mut images = Vec::with_capacity(layers.len() + 2);
        for &(_, visible, _, image) in &layers {
            if visible {
                images.push(image);
            }
        }
        // A57B13…A57BF4 在普通命令全部画完后仅为第一行叠画阶段号，数字帧为数值加二。
        if let Some(wave) = number {
            for (_, visible, first_line, image) in layers {
                if !visible || !first_line {
                    continue;
                }
                for (x, value) in [(43, wave % 10), (31, wave / 10)]
                    .into_iter()
                    .take(if wave < 10 { 1 } else { 2 })
                {
                    images.push(TalkImage {
                        frame: value as i32 + 2,
                        location: Location::Fixed([139 + x, 416]),
                        ..image
                    });
                }
            }
        }
        images
    }
}

/// 实读两份 TLK，核对四个战场入口、两行消息、波数清除时点和动画端点。
#[cfg(test)]
#[test]
fn war_room_battle_talk() -> Result<()> {
    let pvf = crate::test_archive()?;
    let talk = BattleTalk::load_war_room(&pvf)?;
    let chaos = Talk::parse(&pvf.read("dungeon/chaos/chaos_battletalk.tlk")?)?;
    assert_eq!(chaos.len(), 2);
    assert_eq!(talk.talks.len(), 4);
    assert!(Talk::parse(b"[talk name] `a` [commands] 10 `[wait]` 3 [/commands]").is_err());
    let frames = |state, wave, at| {
        talk.war_room(state, wave, 10, at)
            .iter()
            .map(|it| it.frame)
            .collect::<Vec<_>>()
    };
    assert!(frames(BATTLE_SPAWN, 1, -1).is_empty());
    assert_eq!(frames(BATTLE_SPAWN, 1, 199), [1, 0]);
    assert_eq!(frames(BATTLE_SPAWN, 1, 200), [1, 0, 12, 3]);
    assert_eq!(frames(BATTLE_SPAWN, 10, 300), [1, 0, 12, 16, 2, 3]);
    assert_eq!(frames(BATTLE_PAUSE, 1, 2199), [1, 0, 13, 14, 3]);
    assert_eq!(frames(BATTLE_PAUSE, 1, 2200), [1, 0, 15]);
    assert_eq!(frames(BATTLE_PAUSE, 1, 4200), [0, 1]);
    assert!(frames(BATTLE_PAUSE, 1, 4500).is_empty());
    assert!(frames(BATTLE_PAUSE, 2, 0).is_empty());
    assert_eq!(frames(RESULT, 10, 300), [1, 0, 17]);
    assert!(frames(RESULT, 10, 2500).is_empty());
    let mid = talk.war_room(BATTLE_SPAWN, 1, 10, 150);
    assert!(mid[0].is_background());
    assert_eq!(mid[0].alpha, 127);
    assert_eq!(mid[0].position(640, 83), [0, 397]);
    assert!(!mid[1].is_background());
    let full = talk.war_room(BATTLE_SPAWN, 10, 10, 300);
    assert_eq!(full[1].position(103, 124), [0, 356]);
    assert_eq!(full[2].position(0, 0), [139, 416]);
    assert_eq!(full[3].position(0, 0), [139, 442]);
    assert_eq!(full[4].position(0, 0), [182, 416]);
    assert_eq!(full[5].position(0, 0), [170, 416]);
    Ok(())
}
