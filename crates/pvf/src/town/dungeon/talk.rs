//! A58010 读取战场与混沌共用的 TLK。命令及其参数里带方括号的字符串仍然是反引号文本。
use super::Reader;
use anyhow::{Result, bail, ensure};

#[derive(Clone, Debug)]
pub struct Talk {
    pub name: String,
    pub commands: Vec<TalkCommand>,
}

#[derive(Clone, Debug)]
pub struct TalkCommand {
    pub id: i16,
    pub action: TalkAction,
}

#[derive(Clone, Debug)]
pub enum TalkAction {
    Start,
    End,
    Wait(i32),
    Image {
        path: String,
        frame: i32,
        kind: TalkImageKind,
        pass: bool,
    },
    Enable {
        target: i16,
        enable: bool,
    },
}

#[derive(Copy, Clone, Debug)]
pub enum TalkImageKind {
    Face { right: bool, appear: bool },
    Background { appear: bool },
    Message { line: usize },
}

impl Talk {
    /// A580D9…A581C4 按脚本顺序保留所有对话和命令编号，A57640 按名称检索。
    pub fn parse(raw: &[u8]) -> Result<Vec<Self>> {
        let mut r = Reader::new(raw)?;
        let mut talks = Vec::new();
        while r.more() {
            ensure!(r.tag()? == "[talk name]", "expected [talk name]");
            let name = r.string()?;
            ensure!(r.tag()? == "[commands]", "expected [commands]");
            let mut commands = Vec::new();
            while !r.ended("[/commands]")? {
                commands.push(TalkCommand {
                    id: r.integer()?.try_into()?,
                    action: TalkAction::read(&mut r)?,
                });
            }
            ensure!(
                matches!(commands.last().map(|c| &c.action), Some(TalkAction::End)),
                "missing [talk end] in {name}"
            );
            talks.push(Self { name, commands });
        }
        Ok(talks)
    }
}

impl TalkAction {
    /// A581F0 跳转表 1063010 有十二种命令。A582CE…A58390 读取图片、跳过等待标记和消息行。
    fn read(r: &mut Reader) -> Result<Self> {
        let command = r.string()?;
        let kind = match command.as_str() {
            "[talk start]" => return Ok(Self::Start),
            "[talk end]" => return Ok(Self::End),
            "[wait]" => {
                let ms = r.integer()?;
                ensure!(ms >= 0, "negative TLK wait");
                return Ok(Self::Wait(ms));
            }
            "[command disable]" | "[command enable]" => {
                return Ok(Self::Enable {
                    target: r.integer()?.try_into()?,
                    enable: command == "[command enable]",
                });
            }
            "[message show]" => {
                ensure!(r.string()? == "[img]", "expected TLK [img]");
                let line = usize::try_from(r.integer()?)?;
                ensure!(line < 2, "invalid TLK message line");
                TalkImageKind::Message { line }
            }
            "[bg appear]" | "[bg disappear]" => TalkImageKind::Background {
                appear: command == "[bg appear]",
            },
            "[left face appear]"
            | "[left face disappear]"
            | "[right face appear]"
            | "[right face disappear]" => TalkImageKind::Face {
                right: command.starts_with("[right "),
                appear: command.ends_with(" appear]"),
            },
            _ => bail!("unknown TLK command {command}"),
        };
        let frame = r.integer()?;
        let path = r.string()?;
        let pass = matches!(kind, TalkImageKind::Message { .. })
            || match r.string()?.as_str() {
                "[pass next command]" => true,
                "" => false,
                other => bail!("unexpected TLK image option {other}"),
            };
        Ok(Self::Image {
            path,
            frame,
            kind,
            pass,
        })
    }
}
