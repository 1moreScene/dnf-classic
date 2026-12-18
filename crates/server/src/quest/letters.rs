//! questsample.qst 的完成时邮件与任务奖励在同一事务内落库。
use super::*;
use dnf_pvf::{character::TextValue, quest::QuestDefinition};

impl Store {
    /// 原脚本省略 sender 时，仅接受同表同组的三个现存词条。
    fn letter_text<'a>(&'a self, field: &'a TextValue) -> Result<&'a str> {
        match field {
            TextValue::Literal { text } => Ok(text),
            TextValue::Reference { table: 11, key } => self
                .quest_letters
                .get(key)
                .map(String::as_str)
                .context("missing quest letter string"),
            _ => anyhow::bail!("unexpected quest letter table"),
        }
    }
    /// 通知 144 每封只能带一个物品。原表未登记的附件保留原声明，禁止向背包发放无定义的物品。
    pub(super) fn post_quest_mail(
        &self,
        db: &Connection,
        id: i64,
        q: &QuestDefinition,
    ) -> Result<()> {
        if q.mail_time != Some(1) {
            return Ok(());
        }
        let title = q.mail_title.as_ref().context("missing mail title")?;
        let contents = q.mail_contents.as_ref().context("missing mail contents")?;
        let sender = if let Some(field) = &q.mail_sender {
            self.letter_text(field)?
        } else {
            let (
                TextValue::Reference { table: 11, key: t },
                TextValue::Reference { table: 11, key: c },
            ) = (title, contents)
            else {
                anyhow::bail!("missing mail sender")
            };
            let group = t
                .strip_prefix("mail_title_")
                .context("unknown mail title")?;
            ensure!(
                c.strip_prefix("mail_contents_") == Some(group),
                "unpaired quest letter"
            );
            self.quest_letters
                .get(&format!("mail_sender_{group}"))
                .context("missing sender string")?
        };
        let text = self.letter_text(contents)?;
        dnf_protocol::name_bytes(sender)?;
        dnf_protocol::mail::content(text)?;
        let title = self.letter_text(title)?;
        let empty = [[0, 0]];
        for &[key, amount] in if q.mail_enclose.is_empty() {
            &empty[..]
        } else {
            &q.mail_enclose[..]
        } {
            let mut item = Item::default();
            if key != 0
                && let Ok(route) =
                    dnf_game::inventory::destination(&self.equipment, &self.archive, key)
            {
                ensure!(route.stackable && amount > 0, "invalid quest attachment");
                item.id = key;
                item.additional = amount;
            }
            crate::mail::post(db, id, sender, text, 0, &item)?;
            db.execute(
                "INSERT INTO quest_letters VALUES(last_insert_rowid(),?1,?2,?3,?4)",
                params![q.id, title, key, amount],
            )?;
        }
        Ok(())
    }
}
