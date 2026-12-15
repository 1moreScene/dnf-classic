//! EQU/STK 物品说明共用声明。独立保存条件、套装、附魔等嵌套段，避免混入基础属性。
use super::*;

#[derive(Debug, Serialize)]
pub struct Stackable {
    pub path: String,
    pub icon: Option<Icon>,
}
impl Stackable {
    /// 注册时只投影图标；完整说明按当前悬停目标读取。
    pub(super) fn parse(path: String, raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let icon = if let Some(i) = r
            .values
            .iter()
            .position(|v| v.kind == TokenKind::Tag && v.value.eq_ignore_ascii_case("[icon]"))
        {
            r.at = i + 1;
            Some(icon(&mut r)?)
        } else {
            None
        };
        Ok(Self { path, icon })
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
        ItemFields::parse(&archive.read(path)?).with_context(|| format!("item {id}: {path}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 逐项验证本地完整注册表，显式运行，常规单测无需客户端。
    #[test]
    #[ignore]
    fn registered_items() -> Result<()> {
        let raw = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../dnf-client/Script.pvf"
        ))?;
        let archive = Archive::from_bytes(raw, &Default::default())?;
        let catalog = Catalog::load(&archive)?;
        for &id in catalog.0.keys().chain(catalog.1.stackables.keys()) {
            catalog.item_info(&archive, id)?;
        }
        Ok(())
    }
}
