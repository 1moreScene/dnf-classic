//! 游戏服务的 HTTP 管理接口数据，不注册为玩家协议。
use serde::{Deserialize, Serialize};

pub const PAGE_SIZE: usize = 50;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub page: usize,
    pub account_id: Option<i64>,
    pub kind: Option<String>,
}

#[derive(Serialize)]
pub struct Page<T> {
    pub rows: Vec<T>,
    pub total: usize,
    pub page: usize,
    pub page_size: usize,
}
impl<T> Page<T> {
    /// 管理界面分页只影响查询展示，不改变角色或物品容量。
    pub fn new(rows: Vec<T>, total: usize, page: usize) -> Self {
        Self {
            rows,
            total,
            page,
            page_size: PAGE_SIZE,
        }
    }
}

#[derive(Serialize)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub characters: usize,
}

#[derive(Serialize)]
pub struct Character {
    pub id: i64,
    pub account_id: i64,
    pub account: String,
    pub name: String,
    pub job: u8,
    pub growth: u8,
    pub level: u8,
    pub experience: u32,
    pub skill_points: u16,
    pub online: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Experience {
        amount: u32,
    },
    SkillPoints {
        amount: u16,
    },
    Level {
        level: u8,
    },
    Item {
        id: u32,
        amount: u32,
        #[serde(default)]
        seed: u32,
        #[serde(default)]
        selection: u16,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Award {
    pub character_id: i64,
    pub action: Action,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preview {
    pub id: u32,
    pub character_id: Option<i64>,
    #[serde(default)]
    pub detailed: bool,
    #[serde(default)]
    pub seed: u32,
    #[serde(default)]
    pub selection: u16,
}
