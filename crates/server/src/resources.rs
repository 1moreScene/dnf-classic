//! 频道的归档、频道名称和任务信件必须取自同一套资源。
use anyhow::{Context, Result};
use dnf_pvf::Archive;
use std::{borrow::Cow, fs, path::PathBuf};

pub enum Resources {
    Files(PathBuf),
    #[cfg(feature = "packaged")]
    Embedded,
}

/// 启动时读取单行入场提示并按系统消息协议校验，独立分发时可使用构建所带的同一份文案。
pub(super) fn welcome_body() -> Result<Vec<u8>> {
    let path = if cfg!(feature = "packaged") {
        std::env::current_exe()?.with_file_name("config/welcome.str")
    } else {
        PathBuf::from("config/welcome.str")
    };
    let text = match fs::read_to_string(&path) {
        Ok(text) => Cow::Owned(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Cow::Borrowed(include_str!("../../../config/welcome.str"))
        }
        Err(e) => return Err(e).with_context(|| path.display().to_string()),
    };
    dnf_protocol::chat::Chat::system_body(text.trim_end_matches(['\r', '\n']))
        .with_context(|| path.display().to_string())
}

impl Resources {
    /// 发布包默认读取自身，显式传入 --pvf 时仍使用外部归档和相邻词条。
    pub fn default_source() -> Self {
        #[cfg(feature = "packaged")]
        return Self::Embedded;
        #[cfg(not(feature = "packaged"))]
        Self::Files("dnf-client/Script.pvf".into())
    }

    /// 复用 PVF 读取器，离线检查和正常启动走同一条加载路径。
    pub fn archive(&self) -> Result<Archive> {
        match self {
            Self::Files(path) => Archive::from_bytes(fs::read(path)?, &Default::default()),
            #[cfg(feature = "packaged")]
            Self::Embedded => Archive::from_static(
                include_bytes!("../../../dnf-client/Script.pvf"),
                &Default::default(),
            ),
        }
    }

    /// 读取频道名所在的 etc.txt。
    pub fn channel_text(&self) -> Result<Cow<'static, [u8]>> {
        Ok(match self {
            Self::Files(path) => fs::read(path.with_file_name("Strings").join("etc.txt"))?.into(),
            #[cfg(feature = "packaged")]
            Self::Embedded => Cow::Borrowed(include_bytes!("../../../dnf-client/Strings/etc.txt")),
        })
    }

    /// BuildHellEntryMessages 的 STK 名称沿用与客户端同一份 stackable.txt。
    pub fn stackable_text(&self) -> Result<Cow<'static, [u8]>> {
        Ok(match self {
            Self::Files(path) => fs::read(path.with_file_name("Strings").join("stackable.txt"))?.into(),
            #[cfg(feature = "packaged")]
            Self::Embedded => Cow::Borrowed(include_bytes!("../../../dnf-client/Strings/stackable.txt")),
        })
    }

    /// 读取任务信件所在的 quest.txt。
    pub fn quest_text(&self) -> Result<Cow<'static, [u8]>> {
        Ok(match self {
            Self::Files(path) => fs::read(path.with_file_name("Strings").join("quest.txt"))?.into(),
            #[cfg(feature = "packaged")]
            Self::Embedded => Cow::Borrowed(include_bytes!("../../../dnf-client/Strings/quest.txt")),
        })
    }
}
