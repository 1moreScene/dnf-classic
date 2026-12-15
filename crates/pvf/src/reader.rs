//! 各文本脚本共用的严格顺序读取器；数值、字符串与标签不能相互代替。
use crate::{
    appearance::tokens,
    character::TextValue,
    script::{Token, TokenKind},
};
use anyhow::{Context, Result, ensure};

pub(crate) struct Reader {
    pub values: Vec<Token>,
    pub at: usize,
}
impl Reader {
    /// 解码完整原始正文并保留所有词法位置。
    pub fn new(raw: &[u8]) -> Result<Self> {
        Ok(Self {
            values: tokens(raw)?,
            at: 0,
        })
    }
    /// 检查是否还有尚未消费的声明。
    pub fn more(&self) -> bool {
        self.at < self.values.len()
    }
    /// 查看当前位置，不越过文件末尾。
    pub fn peek(&self) -> Option<&Token> {
        self.values.get(self.at)
    }
    /// 按词法种类消费一个单元，保留脚本行号供错误定位。
    pub fn take(&mut self, kind: TokenKind) -> Result<&str> {
        let value = self
            .values
            .get(self.at)
            .context("unexpected end of script")?;
        ensure!(
            value.kind == kind,
            "line {}: expected {kind:?}, got {}",
            value.line,
            value.value
        );
        self.at += 1;
        Ok(&value.value)
    }
    /// 读取内部使用的 ASCII 小写标签；各脚本入口须另行检查原大小写限制。
    pub fn tag(&mut self) -> Result<String> {
        Ok(self.take(TokenKind::Tag)?.to_ascii_lowercase())
    }
    /// 保留标签原大小写，供使用区分大小写文本比较的原脚本入口消费。
    pub fn exact_tag(&mut self) -> Result<String> {
        Ok(self.take(TokenKind::Tag)?.to_owned())
    }
    /// 读取反引号文本，正文不做大小写或路径改写。
    pub fn string(&mut self) -> Result<String> {
        let value = self.take(TokenKind::Quoted)?;
        Ok(value[1..value.len() - 1].to_owned())
    }
    /// 读取本地文本或语言表引用，未解析的引用保留表号和键，不能当字面文本使用。
    pub fn text(&mut self) -> Result<TextValue> {
        if self.peek().is_some_and(|v| v.kind == TokenKind::Quoted) {
            return Ok(TextValue::Literal {
                text: self.string()?,
            });
        }
        let value = self.take(TokenKind::Atom)?;
        let (table, key) = value
            .strip_prefix('<')
            .and_then(|v| v.strip_suffix('>'))
            .and_then(|v| v.split_once("::"))
            .context("expected localized text reference")?;
        ensure!(!key.is_empty(), "empty localized text key");
        Ok(TextValue::Reference {
            table: table.parse()?,
            key: key.to_owned(),
        })
    }
    /// 复用原整数读取转换，允许原解析器支持的浮点及十六进制单元。
    pub fn integer(&mut self) -> Result<i32> {
        crate::script::integer_value(self.take(TokenKind::Atom)?)
    }
    /// 读取有限的单精度数值，不允许 NaN、无穷或溢出进入角色状态。
    pub fn float(&mut self) -> Result<f32> {
        let atom = self.take(TokenKind::Atom)?;
        let value = if atom.starts_with("0x") || atom.starts_with("0X") {
            crate::script::integer_value(atom)? as f32
        } else {
            atom.parse::<f32>()?
        };
        ensure!(value.is_finite(), "non-finite script number");
        Ok(value)
    }
    /// 对应 899E60：按 10^(位数−1) 缩放，加 0.5 后经 CRT 向零截断，再还原为浮点。
    pub fn rounded_float(&mut self, precision: i32) -> Result<f32> {
        let scale = 10f64.powf(f64::from(precision) - 1.);
        let value = (f64::from(self.float()?) * scale + 0.5).trunc();
        ensure!(
            scale.is_finite() && scale > 0. && (-2147483648.0..2147483648.0).contains(&value),
            "rounded script number outside i32"
        );
        Ok((f64::from(value as i32) / scale) as f32)
    }
    /// 按声明的固定宽度读取整数，不补齐不完整记录。
    pub fn integers<const N: usize>(&mut self) -> Result<[i32; N]> {
        let mut result = [0; N];
        for item in &mut result {
            *item = self.integer()?;
        }
        Ok(result)
    }
}
