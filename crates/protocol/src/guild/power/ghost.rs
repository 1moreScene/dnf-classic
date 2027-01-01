//! 4B2AD4 的空命令、41D8FA 的应答与 435A96 的广播。158 只询问本人，145 才清掉幽灵。
use crate::Reader;
use anyhow::{Result, ensure};

pub const REVIVAL_ASSAULT_PLAYER: u16 = 158;
pub const REVIVAL_ASSAULT_NOTICE: u16 = 145;
pub const ASSAULT_GHOST: u8 = 5;
pub const REVIVAL_DELAY: u8 = 22;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevivalAssaultReply {
    Ready,
    Denied { code: u8, seconds: u32 },
}

impl RevivalAssaultReply {
    /// 41D8FA 成功分支不读余量，失败一律先读错误码和四字节时间。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut input = Reader::new(body);
        let ok = input.u8()?;
        ensure!(ok <= 1, "无效的突袭复活应答");
        let result = if ok == 0 {
            Self::Denied {
                code: input.u8()?,
                seconds: input.u32()?,
            }
        } else {
            Self::Ready
        };
        input.finish()?;
        Ok(result)
    }

    /// 写回原秒数，不能把客户端内部使用的毫秒计时值装入此处。
    pub fn body(self) -> Vec<u8> {
        match self {
            Self::Ready => vec![1],
            Self::Denied { code, seconds } => {
                let mut body = vec![0, code];
                body.extend(seconds.to_le_bytes());
                body
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 158 的剩余秒数必须完整，成功后不附加角色编号或状态。
    #[test]
    fn assault_ghost_reply() -> Result<()> {
        for (reply, bytes) in [
            (RevivalAssaultReply::Ready, vec![1]),
            (
                RevivalAssaultReply::Denied {
                    code: REVIVAL_DELAY,
                    seconds: 30,
                },
                vec![0, 22, 30, 0, 0, 0],
            ),
        ] {
            assert_eq!(reply.body(), bytes);
            assert_eq!(RevivalAssaultReply::parse(&bytes)?, reply);
        }
        for invalid in [&[0, 22, 30][..], &[1, 0], &[2]] {
            assert!(RevivalAssaultReply::parse(invalid).is_err());
        }
        Ok(())
    }
}
