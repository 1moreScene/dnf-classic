//! 436EF2 的 GAME_OPTION 和两个独立、无应答的账号保存命令。
use crate::{Frame, Reader};
use anyhow::{Result, ensure};
use serde::{Serialize, Serializer};

pub const GAME_OPTION: u16 = 187;
pub const SAVE_GAME_OPTION_1: u16 = 210;
pub const SAVE_GAME_OPTION_2: u16 = 211;
pub const NOT_USE: u16 = 134;
pub const KEY_COUNT: usize = 65;
pub const GAME_BYTES: usize = 84;
pub const KEY_BYTES: usize = KEY_COUNT * 2;

/// B2C6F0 的字段次序，未由本窗口编辑的值也原样保存。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct GameSettings(pub [u32; 21]);

impl Default for GameSettings {
    /// 参照 WorldAndPvpPackets.DefaultGameSettings，项目默认勾选关闭垂直同步。
    fn default() -> Self {
        Self([
            1, 0, 1, 3, 100, 100, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 0, 1, 0, 1, 0,
        ])
    }
}

impl GameSettings {
    /// 账号配置 24 的 SKILL_CUTSCENE 对应游戏设置内偏移 34h。
    pub const SKILL_CUTSCENE: usize = 13;

    // 账号配置 26（SHOW ALL QUEST）对应 84 字节游戏设置内偏移 44h。
    const SHOW_ALL_QUEST: usize = 17;

    /// 98153A 和 981775 读取委托列表勾选值，与头顶任务标志共用。
    pub fn show_all_quests(&self) -> bool {
        self.0[Self::SHOW_ALL_QUEST] != 0
    }

    /// NPC 窗口修改该项后沿用 SAVE_GAME_OPTION_1 和 DNF.cfg 账号段保存。
    pub fn set_show_all_quests(&mut self, checked: bool) {
        self.0[Self::SHOW_ALL_QUEST] = u32::from(checked);
    }

    /// 配置表以关闭标记保存，勾选时不等待显示器刷新。
    pub const VERTICAL_SYNCHRONIZATION_OFF: usize = 19;

    /// 统一窗口调度和设置页的反向开关含义。
    pub fn vertical_sync_enabled(&self) -> bool {
        self.0[Self::VERTICAL_SYNCHRONIZATION_OFF] == 0
    }

    /// 按配置上下界表分别验证开关、画质、音量、显示模式和录像格式。保留第十六项。
    pub fn decode(raw: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(raw);
        let mut values = [0; 21];
        for (i, value) in values.iter_mut().enumerate() {
            *value = reader.u32()?;
            let limit = match i {
                3 => 3,
                4 | 5 => 100,
                15 | 18 => 2,
                16 => u32::MAX,
                20 => 10,
                _ => 1,
            };
            ensure!(*value <= limit, "invalid game setting {i}");
        }
        reader.finish()?;
        Ok(Self(values))
    }
    /// GAME_OPTION 的首段，同时是命令 210 的完整明文。
    pub fn command(self) -> Vec<u8> {
        let mut body = (GAME_BYTES as u32).to_le_bytes().to_vec();
        body.extend(self.0.into_iter().flat_map(u32::to_le_bytes));
        body
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyMap(pub [u16; KEY_COUNT]);

impl Serialize for KeyMap {
    /// 离屏回放输出全部六十五个设置，保持内部键编号。
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.as_slice().serialize(serializer)
    }
}

impl Default for KeyMap {
    /// 44F4xx 和参考服的前 65 项。项目上排 QWERTY 优先，说明使用 F6/F7，界面隐藏与显示使用句点。
    fn default() -> Self {
        let mut map = Self([
            2, 0, 3, 1, 78, 57, 80, 13, 76, 67, 65, 63, 69, 71, 75, 74, 68, 79, 72, 77, 55, 73, 58,
            60, 61, 62, 81, 82, 83, 84, 85, 86, 46, 47, 48, 49, 50, 51, 4, 31, 59, 87, 134, 108,
            52, 53, 54, 45, 26, 70, 104, 105, 66, 27, 106, 134, 134, 29, 56, 134, 134, 22, 64, 134,
            134,
        ]);
        for (i, key) in [71, 77, 59, 72, 74, 79].into_iter().enumerate() {
            map.bind(26 + i, key);
        }
        map.bind(18, 86);
        map.bind(39, 28);
        map
    }
}

impl KeyMap {
    /// B47D50 的非交换分支，清除相同按键原先的占用。
    pub fn bind(&mut self, action: usize, key: u16) {
        if key != NOT_USE
            && let Some(old) = self.action(key)
        {
            self.0[old] = NOT_USE;
        }
        self.0[action] = key;
    }
    /// 查找物理键对应的设置项，未分配标记永远不是一个输入。
    pub fn action(&self, key: u16) -> Option<usize> {
        if key == NOT_USE {
            return None;
        }
        self.0.iter().position(|&v| v == key)
    }
    /// 只读取 Citris2009 的六十五项，拒绝超出按键名称表的编号。
    pub fn decode(raw: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(raw);
        let mut keys = [NOT_USE; KEY_COUNT];
        for key in &mut keys {
            *key = reader.u16()?;
            ensure!(*key <= NOT_USE, "invalid keyboard index");
        }
        reader.finish()?;
        Ok(Self(keys))
    }
    /// GAME_OPTION 的第二段，同时是命令 211 的完整明文。
    pub fn command(self) -> Vec<u8> {
        let mut body = (KEY_BYTES as u32).to_le_bytes().to_vec();
        body.extend(self.0.into_iter().flat_map(u16::to_le_bytes));
        body
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct GameOptions {
    pub game: GameSettings,
    pub keys: KeyMap,
}

impl GameOptions {
    /// 两段长度均验证成功后才交给客户端应用。
    pub fn decode(body: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(body);
        ensure!(reader.u32()? as usize == GAME_BYTES, "game option length");
        let game = GameSettings::decode(reader.take(GAME_BYTES)?)?;
        ensure!(reader.u32()? as usize == KEY_BYTES, "key map length");
        let keys = KeyMap::decode(reader.take(KEY_BYTES)?)?;
        reader.finish()?;
        Ok(Self { game, keys })
    }
    /// 角色列表之后下发账号设置，不混入角色级 SKILL_INFO。
    pub fn notification(self) -> Frame {
        let mut body = self.game.command();
        body.extend(self.keys.command());
        Frame {
            kind: 0,
            opcode: GAME_OPTION,
            body,
        }
    }
}
