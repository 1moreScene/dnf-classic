impl Combat {
    /// 单人拾取和无选择的金币回放共用正式结算入口。
    fn pickup(
        &mut self,
        uid: u16,
        position: [u8; 2],
        actor: u16,
        store: &crate::db::Connection,
        seats: [Option<(u16, i64)>; 4],
        updates: &mut Vec<(u16, Frame)>,
    ) -> Result<Result<Frame, u8>> {
        self.distribute(uid, position, actor, store, &Default::default(), seats, updates, None, false)
    }
}
