//! 公共编辑缓冲：选择、光标、UTF-16 容量、输入法预编辑和剪贴板操作共用一条修改路径。
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EditSkin {
    pub path: String,
    pub frames: [i32; 3],
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum EditRejection {
    TooLong,
    InvalidCharacter,
}

#[derive(Default, Clone, Debug, Serialize)]
pub struct EditBuffer {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
    pub preedit: String,
    pub preedit_cursor: Option<(usize, usize)>,
    pub scroll: usize,
    pub password: bool,
    pub read_only: bool,
    pub max_units: usize,
    #[serde(skip)]
    pub(crate) exact_utf8: bool,
    #[serde(skip)]
    pub(crate) digits_only: bool,
    #[serde(skip)]
    pub(crate) rejection: Option<EditRejection>,
    /// 多行编辑框的实际行距和可见行数，滚动时 scroll 指向首个可见字符。
    #[serde(skip)]
    pub(crate) multiline: Option<(i32, usize)>,
    #[serde(skip)]
    pub(crate) gbk_limit: Option<usize>,
    #[serde(skip)]
    pub(crate) placeholder: Option<String>,
    pub pixel_limit: u32,
    pub color: Option<[u8; 4]>,
}
#[derive(Clone, Copy, Debug)]
pub enum Key {
    Left,
    Right,
    Home,
    End,
    Backspace,
    Delete,
    SelectAll,
    Enter,
    Escape,
}

impl EditBuffer {
    /// 以原编辑器的 UTF-16 容量构建缓冲，Rust 光标仅停在完整字符边界。
    pub fn new(text: String, max_units: usize, pixel_limit: u32) -> Self {
        let mut this = Self {
            max_units,
            pixel_limit,
            ..Default::default()
        };
        this.replace(&text);
        this
    }
    /// 返回已选择字符的半开区间，包含光标反向选择的情况。
    pub fn selection(&self) -> std::ops::Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }
    /// 精确输入框在过滤、截断或修改选区前检查整次提交，拒绝时仅保留错误类型。
    pub(crate) fn check_input(
        &mut self,
        input: &str,
        mut supported: impl FnMut(char) -> bool,
    ) -> bool {
        if self.digits_only && !input.bytes().all(|v| v.is_ascii_digit()) {
            self.preedit.clear();
            self.preedit_cursor = None;
            return false;
        }
        if !self.exact_utf8 {
            return true;
        }
        let issue = if input.len() > self.max_units {
            Some(EditRejection::TooLong)
        } else if input
            .chars()
            .any(|ch| ch.is_control() || (!self.password && !supported(ch)))
        {
            Some(EditRejection::InvalidCharacter)
        } else if self.candidate(input).len() > self.max_units {
            Some(EditRejection::TooLong)
        } else {
            None
        };
        if let Some(issue) = issue {
            self.rejection = Some(issue);
            self.preedit.clear();
            self.preedit_cursor = None;
            return false;
        }
        true
    }
    /// 多行正文允许显式换行，其余编辑框保持原来的控制字符过滤。
    pub(crate) fn newline(&self, c: char) -> bool {
        self.multiline.is_some() && c == '\n'
    }

    /// 以公共字形宽度确定每行起点，绘制和鼠标定位共用字符序号。
    pub(crate) fn line_starts(
        chars: &[char],
        font: &mut crate::font::Font,
        width: i32,
    ) -> anyhow::Result<Vec<usize>> {
        let mut starts = vec![0];
        let mut pen = 0;
        for (i, &ch) in chars.iter().enumerate() {
            if ch == '\n' {
                starts.push(i + 1);
                pen = 0;
                continue;
            }
            let w = font.width(&ch.to_string())?;
            if pen > 0 && pen + w > width {
                starts.push(i);
                pen = 0;
            }
            pen += w;
        }
        Ok(starts)
    }

    /// 取得所选文字；密码框不向剪贴板暴露正文。
    pub fn selected(&self) -> String {
        if self.password {
            return String::new();
        }
        let range = self.selection();
        self.text
            .chars()
            .skip(range.start)
            .take(range.len())
            .collect()
    }
    /// 构造替换选区后的候选正文，不修改当前缓冲，供公共宽度检查使用。
    pub fn candidate(&self, input: &str) -> String {
        let range = self.selection();
        self.text
            .chars()
            .take(range.start)
            .chain(input.chars().filter(|c| !c.is_control()))
            .chain(self.text.chars().skip(range.end))
            .collect()
    }
    /// 插入提交文字并替换选区；只提交完整字符，不在容量边界拆开代理对。
    pub fn insert(&mut self, input: &str) -> bool {
        if self.read_only {
            return false;
        }
        let range = self.selection();
        let prefix: String = self.text.chars().take(range.start).collect();
        let suffix: String = self.text.chars().skip(range.end).collect();
        let available = self
            .max_units
            .saturating_sub(prefix.encode_utf16().count() + suffix.encode_utf16().count());
        let mut inserted = String::new();
        let mut count = 0;
        let mut remaining = self.gbk_limit.map(|limit| {
            limit.saturating_sub(
                encoding_rs::GBK.encode(&prefix).0.len() + encoding_rs::GBK.encode(&suffix).0.len(),
            )
        });
        for ch in input
            .chars()
            .filter(|c| !c.is_control() || self.newline(*c))
        {
            if let Some(left) = &mut remaining {
                let mut buf = [0; 4];
                let (encoded, _, bad) = encoding_rs::GBK.encode(ch.encode_utf8(&mut buf));
                if bad || encoded.len() > *left {
                    break;
                }
                *left -= encoded.len();
            }
            if count + ch.len_utf16() > available {
                break;
            }
            count += ch.len_utf16();
            inserted.push(ch);
        }
        if !input.is_empty() && inserted.is_empty() && self.gbk_limit.is_some() {
            self.preedit.clear();
            self.preedit_cursor = None;
            return false;
        }
        let next = format!("{prefix}{inserted}{suffix}");
        // 整框替换或清空后才解除拒绝，后续零散按键不能把旧前缀变成有效凭据。
        if prefix.is_empty() && suffix.is_empty() {
            self.rejection = None;
        }
        let changed = next != self.text;
        self.cursor = range.start + inserted.chars().count();
        self.anchor = self.cursor;
        self.text = next;
        self.preedit.clear();
        self.preedit_cursor = None;
        changed
    }
    /// 由调用方设置全文，仍遵守同一容量和字符过滤规则。
    pub fn replace(&mut self, text: &str) -> bool {
        self.anchor = 0;
        self.cursor = self.text.chars().count();
        self.insert(text)
    }
    /// 更新输入法预编辑文本和 UTF-8 字节游标区间，不提前修改已提交正文。
    pub fn preedit(&mut self, text: String, cursor: Option<(usize, usize)>) {
        self.preedit_cursor =
            cursor.filter(|(a, b)| text.is_char_boundary(*a) && text.is_char_boundary(*b));
        self.preedit = text;
    }
    /// 处理字符移动、选择和删除；返回正文是否发生变化。
    pub fn key(&mut self, key: Key, shift: bool, control: bool) -> bool {
        let len = self.text.chars().count();
        let old = self.text.clone();
        match key {
            Key::SelectAll => {
                self.anchor = 0;
                self.cursor = len;
            }
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = len,
            Key::Left | Key::Right => {
                let right = matches!(key, Key::Right);
                if !shift && self.anchor != self.cursor {
                    let range = self.selection();
                    self.cursor = if right { range.end } else { range.start };
                } else if control {
                    let chars: Vec<_> = self.text.chars().collect();
                    if right {
                        while self.cursor < len && !chars[self.cursor].is_whitespace() {
                            self.cursor += 1;
                        }
                        while self.cursor < len && chars[self.cursor].is_whitespace() {
                            self.cursor += 1;
                        }
                    } else {
                        while self.cursor > 0 && chars[self.cursor - 1].is_whitespace() {
                            self.cursor -= 1;
                        }
                        while self.cursor > 0 && !chars[self.cursor - 1].is_whitespace() {
                            self.cursor -= 1;
                        }
                    }
                } else {
                    self.cursor = if right {
                        (self.cursor + 1).min(len)
                    } else {
                        self.cursor.saturating_sub(1)
                    };
                }
            }
            Key::Backspace | Key::Delete if !self.read_only => {
                if self.cursor == self.anchor {
                    if matches!(key, Key::Backspace) {
                        self.anchor = self.cursor.saturating_sub(1);
                    } else {
                        self.anchor = (self.cursor + 1).min(len);
                    }
                }
                self.insert("");
            }
            Key::Enter if self.multiline.is_some() => {
                self.insert("\n");
            }
            Key::Escape => {
                self.preedit.clear();
                self.preedit_cursor = None;
            }
            _ => {}
        }
        if !shift && !matches!(key, Key::SelectAll) {
            self.anchor = self.cursor;
        }
        old != self.text
    }
    /// 返回显示正文，密码掩码不影响原始文字和容量计算。
    pub fn display(&self) -> String {
        if self.password {
            "*".repeat(self.text.chars().count())
        } else {
            self.text.clone()
        }
    }
}
