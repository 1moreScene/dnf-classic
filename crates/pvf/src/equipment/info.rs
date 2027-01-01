//! EQU/STK 物品说明共用声明。独立保存条件、套装、附魔等嵌套段，避免混入基础属性。
use super::*;

#[derive(Debug, Serialize)]
pub struct Stackable {
    pub weight: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub booster: Option<Box<BoosterInfo>>,
    pub path: String,
    /// 与 EQU 一样保留原词条引用，目录检索无需逐次重读 STK。
    #[serde(skip)]
    pub name: Option<TextValue>,
    pub icon: Option<Icon>,
    pub field_image: Option<Icon>,
    pub kind: String,
    pub type_parameter: i32,
    /// 8D8347 的六个职业标记及 8D891F、8D9DA5 写入的公共使用条件。
    pub usable_jobs: [bool; JOBS.len()],
    pub minimum_level: i32,
    pub disabled: bool,
    pub stack_limit: Option<i32>,
    pub move_wav: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_wav: Option<String>,
    pub expiration_date: Option<i32>,
    /// [usable period] 相对获得时间的天数，独立于物品的使用效果。
    pub period_days: Option<i32>,
    /// Citris60-Server 的 TryGetCeraVoucherAmount 只认可指定编号的购物券。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cera_voucher: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disguise: Option<DisguiseItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material: Option<Box<MaterialItem>>,
    pub cool_time: StackableCoolTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery: Option<Box<RecoveryItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consumable: Option<Box<Consumable>>,
    #[serde(skip)]
    pub projectile: Option<Box<ThrowItem>>,
}

/// CreatureRules.ReadCreatureFeedRule 的三列依次为持续秒数、技能蓄力时间的百分比修正和回复点数。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreatureFeed {
    pub minimum_level: u8,
    pub seconds: u32,
    pub charge_rate: i32,
    pub restore: u8,
    pub cooldown_ms: u32,
}

impl ItemFields {
    /// 仅解释顶层饲料 STK，改名卡等共用宠物栏的物品不能当作饲料。
    pub fn creature_feed(&self) -> Result<Option<CreatureFeed>> {
        if self.value("[stackable type]") != "[feed]" {
            return Ok(None);
        }
        let field = self.field("[int data]").context("missing creature feed data")?;
        let mut data = field.reader();
        let seconds = u32::try_from(data.integer()?)?;
        let charge_rate = data.integer()?;
        let restore = u8::try_from(data.integer()?)?;
        let minimum_level = u8::try_from(self.number("[creature minimum level]").unwrap_or_default())?;
        let cooldown_ms = u32::try_from(self.number("[cool time]").unwrap_or_default())?;
        ensure!(field.closed && !data.more() && seconds <= 86400 && restore > 0
            && (-100..=1000).contains(&charge_rate) && cooldown_ms <= 86_400_000,
            "invalid creature feed data");
        Ok(Some(CreatureFeed { minimum_level, seconds, charge_rate, restore, cooldown_ms }))
    }
}

/// CNDisguiseStackable 的目标来自 npc.lst 或 monster.lst，时长单位为秒。
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct DisguiseItem {
    pub npc: bool,
    pub target: u16,
    pub seconds: u32,
}

impl DisguiseItem {
    /// 58A242…58A326 分别从整数表取目标、有效时间，从字符串表取对象类型。
    fn read(fields: &ItemFields) -> Result<Option<Self>> {
        if fields.value("[stackable type]") != "[disguise]" {
            return Ok(None);
        }
        let npc = match fields.args("[string data]") {
            [kind] if kind == "npc" => true,
            [kind] if kind == "monster" => false,
            _ => bail!("invalid disguise target type"),
        };
        let mut data = fields.field("[int data]").context("missing disguise data")?.reader();
        let target = u16::try_from(data.integer()?)?;
        let seconds = u32::try_from(data.integer()?)?;
        ensure!(target > 0 && seconds > 0 && !data.more(), "invalid disguise data");
        Ok(Some(Self { npc, target, seconds }))
    }
}

/// 58B66A 和 4E231B 使用的投掷与放置参数。
#[derive(Clone, Debug)]
pub struct ThrowItem {
    pub style:i32,
    pub values:[i32;6],
    pub particle:String,
}
impl ThrowItem{
    /// 仅接受以 OBJ 为产物的六列声明。编号为零的道具没有可创建对象。
    fn read(fields:&ItemFields)->Result<Option<Box<Self>>>{
        let style=match fields.value("[stackable type]"){
            "[throw]"=>1,
            "[set]"=>2,
            _=>return Ok(None),
        };
        let values:[i32;6]=fields.args("[int data]").iter().map(|v|v.parse()).collect::<Result<Vec<_>,_>>()?
            .try_into().map_err(|_|anyhow::anyhow!("invalid throw data"))?;
        // 58B605 为一时改用施放速度，其他原表行均为零，仍取 +4C8(3)。
        ensure!(values[0]>=0 && matches!(values[4], 0 | 1),"invalid throw object");
        let particle=fields.value("[string data]").to_ascii_lowercase().replace('\\',"/");
        Ok(Some(Box::new(Self{style,values,particle})))
    }
}

/// 8D892A..8D89FD 的四个独立声明。条件效果 [cooltime] 不属于物品使用冷却。
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct StackableCoolTime {
    pub duration_ms: i32,
    pub group: Option<i32>,
    pub party: bool,
    pub maintenance: [bool; 3],
}
/// 项目指定取消镶孔生成器的活动截止日，原始 PVF 及通用标签解析保持原样。
pub(super) fn catalog_fields(path: &str, raw: &[u8]) -> Result<ItemFields> {
    let mut fields = ItemFields::parse(raw)?;
    if path.eq_ignore_ascii_case("stackable/event/emblem/emblem_drill.stk") {
        fields.0.retain(|f| f.tag != "[expiration date]");
    }
    Ok(fields)
}

impl Stackable {
    /// 4C742B、4C760D..4C762F。设计图只跳过角色等级限制。
    pub fn meets_level_and_enabled(&self, level: i32) -> bool {
        !self.disabled && (level >= self.minimum_level || self.kind == "[recipe]")
    }

    /// 只读取顶层声明。附魔中的冷却或属性不能覆盖物品自身字段。
    pub fn read(path: String, fields: &ItemFields) -> Result<Self> {
        let declaration = fields
            .field("[stackable type]")
            .context("missing STK type")?;
        let mut ty = declaration.reader();
        let kind = ty.string()?;
        let type_parameter = ty.integer()?;
        ensure!(!ty.more() && !declaration.closed, "invalid STK type");
        let mut cool_time = StackableCoolTime::default();
        let mut image = None;
        let mut field_image = None;
        let mut stack_limit = None;
        let mut move_wav = None;
        let mut use_wav = None;
        let mut expiration_date = None;
        let mut recovery = false;
        let mut usable_jobs = [false; JOBS.len()];
        let mut minimum_level = 0;
        let mut disabled = false;
        let mut weight = 0;
        for field in &fields.0 {
            let mut r = field.reader();
            match field.tag.as_str() {
                "[usable job]" => {
                    ensure!(field.closed && r.more(), "missing usable jobs");
                    while r.more() {
                        let name = job(&mut r, "[all]")?;
                        for (flag, tag) in usable_jobs.iter_mut().zip(JOBS) {
                            *flag |= name == "[all]" || name == tag;
                        }
                    }
                    continue;
                }
                "[minimum level]" => minimum_level = r.integer()?,
                "[disable]" => disabled = true,
                "[weight]" => weight = r.integer()?,
                "[icon]" => image = Some(icon(&mut r)?),
                "[field image]" => field_image = Some(icon(&mut r)?),
                "[move wav]" => move_wav = Some(r.string()?),
                "[use wav]" => use_wav = Some(r.string()?),
                "[stack limit]" => {
                    let limit = r.integer()?;
                    ensure!(limit > 0, "invalid stack limit");
                    stack_limit = Some(limit);
                }
                "[expiration date]" => expiration_date = Some(r.integer()?),
                "[cool time]" => cool_time.duration_ms = r.integer()?,
                "[cooltime group]" => {
                    let group = r.integer()?;
                    cool_time.group = (group != -1).then_some(group);
                }
                "[party cooltime]" => cool_time.party = r.integer()? != 0,
                "[cooltime maintenance]" => {
                    cool_time.maintenance = r.integers::<3>()?.map(|v| v != 0)
                }
                "[hp recovery]" | "[mp recovery]" | "[active status recovery]" | "[except status recovery]" => {
                    recovery = true;
                    continue;
                }
                _ => continue,
            }
            ensure!(
                !r.more() && !field.closed,
                "invalid STK field {}",
                field.tag
            );
        }
        let material = if matches!(
            kind.as_str(),
            "[material]" | "[material expert job]" | "[quest]"
        ) {
            ensure!(image.is_some() && move_wav.is_some(), "incomplete material");
            Some(Box::new(MaterialItem::read(fields)?))
        } else {
            None
        };
        Ok(Self {
            path,
            weight,
            booster: BoosterInfo::read(fields)?.map(Box::new),
            name: fields.field("[name]").and_then(|field| field.text.clone()),
            icon: image,
            field_image,
            kind,
            type_parameter,
            usable_jobs,
            minimum_level,
            disabled,
            stack_limit,
            move_wav,
            use_wav,
            expiration_date,
            period_days: fields.number("[usable period]"),
            cera_voucher: None,
            disguise: DisguiseItem::read(fields)?,
            material,
            cool_time,
            consumable: Consumable::read(fields)?,
            projectile: ThrowItem::read(fields)?,
            recovery: if recovery {
                RecoveryItem::parse(fields)?.map(Box::new)
            } else {
                None
            },
        })
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ItemFields(pub Vec<ItemField>);
#[derive(Clone, Debug, Serialize)]
pub struct ItemField {
    pub tag: String,
    pub spelling: String,
    pub line: usize,
    pub closed: bool,
    pub values: Vec<String>,
    pub value_kinds: Vec<TokenKind>,
    pub text: Option<TextValue>,
    pub children: ItemFields,
}
impl ItemFields {
    /// 8D9AF0..8D9B20 读取礼包预览 IMG 路径与帧号，9EBCD0 在实际悬停时加载。
    pub fn avatar_package_preview(&self) -> Result<Option<Icon>> {
        let Some(field) = self.field("[avatar package preview info]") else {
            return Ok(None);
        };
        let mut r = field.reader();
        let preview = icon(&mut r)?;
        ensure!(!field.closed && !r.more(), "invalid avatar package preview");
        Ok(Some(preview))
    }

    /// 488370 对应窗口 72h 的条件，装备和堆叠物品使用同一判定。
    pub fn loot_choice(&self) -> bool {
        matches!(self.number("[rarity]"), Some(4 | 5)) || self.number("[epic routing]") == Some(1)
    }

    /// 按实际结束标签划分作用域，保留同名段顺序及未投影的全部参数。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        Self::read(Reader::new(raw)?)
    }
    /// 复用已经完成词法解析的正文，避免装备注册时再次解码。
    pub(super) fn read(mut r: Reader) -> Result<Self> {
        let mut fields = Self::default();
        let mut starts: BTreeMap<String, usize> = BTreeMap::new();
        while r.more() {
            let line = r.values[r.at].line;
            let spelling = r.values[r.at].value.clone();
            let tag = r.tag()?;
            if let Some(name) = tag.strip_prefix("[/") {
                let key = format!("[{name}");
                let i = starts
                    .remove(&key)
                    .with_context(|| format!("unexpected {tag}"))?;
                let children = fields.0.split_off(i + 1);
                fields.0[i].children = Self(children);
                fields.0[i].closed = true;
                starts.retain(|_, index| *index < i);
                continue;
            }
            let text = match tag.as_str() {
                "[parameter basic explain]" | "[parameter detail explain]"
                    if r.peek().is_none_or(|t| t.kind == TokenKind::Tag) =>
                {
                    None
                }
                "[name]"
                | "[name2]"
                | "[explain]"
                | "[basic explain]"
                | "[detail explain]"
                | "[parameter basic explain]"
                | "[parameter detail explain]"
                | "[flavor text]"
                | "[set name]"
                | "[fullset basic explain]"
                | "[fullset detail explain]"
                | "[fullset explain]" => Some(r.text()?),
                _ => None,
            };
            let mut values = vec![];
            let mut value_kinds = vec![];
            while let Some(v) = r.peek() {
                if v.kind != TokenKind::Tag {
                    value_kinds.push(v.kind);
                }
                match v.kind {
                    TokenKind::Tag => break,
                    TokenKind::Quoted => values.push(r.string()?),
                    TokenKind::Atom => values.push(r.take(TokenKind::Atom)?.to_owned()),
                }
            }
            starts.insert(tag.clone(), fields.0.len());
            fields.0.push(ItemField {
                tag,
                spelling,
                line,
                closed: false,
                values,
                value_kinds,
                text,
                children: Self::default(),
            });
        }
        fields.compact();
        Ok(fields)
    }

    /// 释放词法及嵌套拆分留下的容量余量，保留每一个字段、参数、顺序和原拼写。
    fn compact(&mut self) {
        for field in &mut self.0 {
            field.values.shrink_to_fit();
            field.value_kinds.shrink_to_fit();
            field.children.compact();
        }
        self.0.shrink_to_fit();
    }
    /// 查第一条同作用域声明。
    pub fn field(&self, tag: &str) -> Option<&ItemField> {
        self.0.iter().find(|f| f.tag == tag)
    }
    /// 取原参数序列，缺失时不生成默认属性。
    pub fn args(&self, tag: &str) -> &[String] {
        self.field(tag).map_or(&[], |f| f.values.as_slice())
    }
    /// 取单值声明的首项。
    pub fn value(&self, tag: &str) -> &str {
        self.args(tag).first().map_or("", String::as_str)
    }
    /// 数字按 PVF 整数转换规则读取。
    pub fn number(&self, tag: &str) -> Option<i32> {
        crate::script::integer_value(self.value(tag)).ok()
    }
}

impl ItemField {
    /// 将保留词法种类的直接参数交给公共顺序读取器；不把字符串数字当成整数。
    pub(super) fn reader(&self) -> Reader {
        Reader {
            at: 0,
            values: self
                .values
                .iter()
                .zip(&self.value_kinds)
                .map(|(value, &kind)| crate::script::Token {
                    kind,
                    line: self.line,
                    utf8_start: 0,
                    utf8_end: 0,
                    value: if kind == TokenKind::Quoted {
                        format!("`{value}`")
                    } else {
                        value.clone()
                    },
                })
                .collect(),
        }
    }
}

impl Catalog {
    /// 用同一编号注册表解析背包、快捷栏、穿戴物以及关联套装和徽章。
    pub fn item_info(&self, archive: &Archive, id: u32) -> Result<ItemFields> {
        if let Some(parameters) = self.0.get(&id).and_then(|e| e.parameters.as_ref())
            && !parameters.fields.0.is_empty()
        {
            return Ok(parameters.fields.clone());
        }
        let path = self
            .0
            .get(&id)
            .map(|e| &e.path)
            .or_else(|| self.1.stackables.get(&id).map(|s| &s.path))
            .with_context(|| format!("unknown item {id}"))?;
        catalog_fields(path, &archive.read(path)?).with_context(|| format!("item {id}: {path}"))
    }
}

#[cfg(test)]
#[path = "info_test.rs"]
mod tests;
