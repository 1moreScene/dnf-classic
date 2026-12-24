//! AF4320..AFC40C 的分派边界。已识别但缺少消费者的指令必须报错，不能当作未知标签跳过。
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Reader {
    Strict,
    Playback,
}

impl Reader {
    /// AF4DE0、AFA5A0 的比较分别使用栈上的 -68 和 -C0。子操作数不属于这两张主表。
    pub(super) fn ends_group(self, tag: &str, behavior: bool) -> bool {
        self == Self::Playback
            && !if behavior {
                BEHAVIOR.contains(&tag)
            } else {
                TRIGGER.contains(&tag)
            }
    }
    /// AFAAED..AFAE21 在未知 WHICH 参数处直接提交已有指令，不提交本次 WHICH。
    pub(super) fn ends_selection(self, next: Option<&Declaration>) -> bool {
        self == Self::Playback && next.is_none_or(|v| !WHICH.contains(&v.tag.as_str()))
    }
}

const TRIGGER: &[&str] = &[
    "[/CHECKUP]",
    "[/TRIGGER]",
    "[AXIS INDEX]",
    "[CHECK AREA]",
    "[CHECK DISTANCE]",
    "[CHECKED NO]",
    "[CHECKUP]",
    "[DIRECT DO BEHAVIOR]",
    "[DISTANCE]",
    "[DO BEHAVIOR]",
    "[DO PROC BEHAVIOR]",
    "[ENABLE]",
    "[FRAME]",
    "[GET TARGET]",
    "[HP]",
    "[IF]",
    "[IS ABSOLUTE DAMAGE]",
    "[IS AI TARGET]",
    "[IS BACKPOS]",
    "[IS CATEGORY]",
    "[IS DARK DAMAGE]",
    "[IS END MAP]",
    "[IS FIRE DAMAGE]",
    "[IS FRONTPOS]",
    "[IS GRABABLE]",
    "[IS INDEX]",
    "[IS LIGHT DAMAGE]",
    "[IS MAGICAL DAMAGE]",
    "[IS MISSILE DAMAGE]",
    "[IS NAME]",
    "[IS NONE DAMAGE]",
    "[IS OBJECT TYPE]",
    "[IS PHYSICAL DAMAGE]",
    "[IS STUCK]",
    "[IS TEAM]",
    "[IS WATER DAMAGE]",
    "[LIMIT]",
    "[MP]",
    "[NOT STUCK]",
    "[ON ATTACKSUCCESS]",
    "[ON CRETE OBJECT]",
    "[ON DAMAGE]",
    "[ON DESTROY ME]",
    "[ON DESTROY OBJECT]",
    "[ON END ACTION]",
    "[ON MOVE COLLISION]",
    "[ON SET ACTION]",
    "[ON SHAKE INPUT]",
    "[SAVE TARGET OBJECT]",
    "[TRIGGER CHECK]",
    "[TRIGGER]",
    "[WHICH]",
    "[XSPEED]",
    "[YSPEED]",
    "[ZPOS]",
    "[ZSPEED]",
];

const BEHAVIOR: &[&str] = &[
    "[/BEHAVIOR]",
    "[ACTIVE STATUS]",
    "[ADD CATEGORY]",
    "[ADD LAYER]",
    "[ANIMATION OBJECT]",
    "[APPEND HIT]",
    "[APPENDAGE]",
    "[ATTACKRECT]",
    "[CAMOUFLAGE]",
    "[CASTING]",
    "[CHANGE ACTION FILE]",
    "[CHANGE ATTACKINFO]",
    "[CHANGE DIRECTION BY TARGET]",
    "[CHARACTER COOLTIME RESET]",
    "[COLOR CHANGE EFFECT]",
    "[CREATE PASSIVEOBJECT]",
    "[CURSE APPENDAGE]",
    "[DELETE APPENDAGE]",
    "[DESTROY]",
    "[DIM]",
    "[DISEASE APPENDAGE]",
    "[FLASH SCREEN]",
    "[FLIP HOLD ANIMATION]",
    "[HELLOFHEAL APPENDAGE]",
    "[HP APPENDAGE]",
    "[ICE APPENDAGE]",
    "[IS CHANGE TARGET]",
    "[IS DIRECTION TO MOVE]",
    "[MASTER APPENDAGE]",
    "[MIND CONTROL APPENDAGE]",
    "[MUCU LIMIT CONTROL]",
    "[PARTICLE]",
    "[PLAY SOUND]",
    "[PULL APPENDAGE]",
    "[REMOVE CATEGORY]",
    "[REMOVE LAYER]",
    "[RESTORE]",
    "[SAY SPEECH]",
    "[SEND DO BEHAVIOR]",
    "[SEND MESSAGE]",
    "[SET ACTION]",
    "[SET COLOR]",
    "[SET COME IN ACTION]",
    "[SET DAMAGE BOX]",
    "[SET DAMAGE CHECK]",
    "[SET DEFAULT ACTION]",
    "[SET DIRECTION]",
    "[SET FRAME]",
    "[SET GRABABLE]",
    "[SET HOLD DAMAGEANI]",
    "[SET HOLD DOWNANI]",
    "[SET HP]",
    "[SET OUTLINE]",
    "[SET OVERTURN]",
    "[SET PARTY TARGET]",
    "[SET PASSTYPE]",
    "[SET POS FORCE]",
    "[SET RANDOM TARGET]",
    "[SET SPEED CONTROL]",
    "[SET SPEED]",
    "[SET TARGET]",
    "[SET TEAM]",
    "[SET WIDTH]",
    "[SET X SPEED]",
    "[SET Y SPEED]",
    "[SET Z ACCEL]",
    "[SET Z SPEED]",
    "[SHAKE HOLD POS]",
    "[SHAKE INPUT]",
    "[SHAKING]",
    "[SUMMON APC]",
    "[SUMMON MONSTER]",
    "[TELEPORT]",
    "[TRIGGER]",
    "[WIND APPENDAGE]",
];

const WHICH: &[&str] = &[
    "[AI CHARACTER]",
    "[ALL CHARACTER TEAM]",
    "[ALL ENEMY]",
    "[ALL MONSTER TEAM]",
    "[ALL OUR TEAM]",
    "[CHARACTER ATTACKSUCCESS]",
    "[CHARACTER]",
    "[CREATE OBJECT]",
    "[DESTROY OBJECT]",
    "[LAST ATTACKER]",
    "[LAST ATTACKSUCCESS]",
    "[LOAD TARGET]",
    "[ME]",
    "[MONSTER]",
    "[PARTY TARGET]",
    "[PASSIVE]",
    "[SUMMON MASTER]",
    "[TARGET]",
];

/// AF6DE5..AF6FAD 的消息参数。接收方必须持有相应的活动对象和网络对象号。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Attack(i32),
    Move([i32; 4]),
    Etc([i32; 3]),
    Rise,
    Die(i32),
}
impl Message {
    /// AEDDDF 强制把命令三的发送者转换为 CNAIMonster。OBJ 不会发出这种报文。
    pub fn from_passive(&self) -> Option<dnf_protocol::peer::SummonCommand> {
        use dnf_protocol::peer::SummonCommand;
        Some(match *self {
            Self::Attack(n) => SummonCommand::Attack(n),
            Self::Move(v) => SummonCommand::Move(v),
            Self::Rise => SummonCommand::Rise,
            Self::Die(n) => SummonCommand::Die(n),
            Self::Etc(_) => return None,
        })
    }
    /// 按消息种类读取定长载荷，未知命令不能拿编号当作攻击。
    pub(super) fn parse(d: &Declaration) -> Result<Self> {
        Ok(match d.tag.as_str() {
            "[ATTACK_COMMAND]" => Self::Attack(d.integer(0)?),
            "[MOVE_COMMAND]" => Self::Move(d.numbers()?),
            "[ETC_COMMAND]" => Self::Etc(d.numbers()?),
            "[RISE_COMMAND]" => Self::Rise,
            "[DIE_COMMAND]" => Self::Die(d.integer(0)?),
            _ => bail!("unsupported ACT message {}", d.tag),
        })
    }
}

/// AF4320 的外层只分派五种声明。子读取器消耗的标签不能再当成下一组开头。
pub fn playback_document(raw: &[u8]) -> Result<ActionDocument> {
    let fields = dnf_pvf::passive_object::declarations(raw)?;
    let mut doc = ActionDocument::default();
    let mut i = 0;
    while i < fields.len() {
        let d = next(&fields, &mut i)?;
        match d.tag.as_str() {
            "[MOTION]" => {
                // AF4353、AF4CA5 只在 /MOTION 或文件尾退出。外层的裸 BASE ANI 不属于演出。
                while i < fields.len() {
                    let item = next(&fields, &mut i)?;
                    if item.tag == "[/MOTION]" {
                        break;
                    }
                    doc.motion.push(item.clone());
                }
            }
            "[BEHAVIOR]" => {
                // AF595D 和 AF6002 可以越过 /BEHAVIOR 继续找自己的结束符。
                let rest = &fields[i..];
                let (_, consumed) = read_behavior(rest, Reader::Playback)?;
                let body = &rest[..consumed];
                let closed = body
                    .last()
                    .is_some_and(|v| matches!(v.tag.as_str(), "[/BEHAVIOR]" | "[BEHAVIOR]"));
                doc.behaviors
                    .push(body[..consumed - usize::from(closed)].to_vec());
                i += consumed;
            }
            "[TRIGGER]" => {
                let start = i;
                while i < fields.len()
                    && !matches!(
                        fields[i].tag.as_str(),
                        "[/TRIGGER]" | "[BEHAVIOR]" | "[TRIGGER]" | "[MOTION]"
                    )
                {
                    i += 1;
                }
                doc.triggers.push(fields[start..i].to_vec());
            }
            _ => doc.other.push(d.clone()),
        }
    }
    doc.declarations = fields;
    Ok(doc)
}
