impl Application {
    /// 按实际交付次序记录操作码。
    fn record_delivery(&mut self, value: &Delivery) {
        self.received.push(match value {
            Delivery::Applied(op) => *op,
            Delivery::Damage(_) => dnf_protocol::peer::HP_DAMAGE,
            Delivery::Creation(_) => dnf_protocol::peer::CREATE_PASSIVE_OBJECT,
            Delivery::Removal(_) => dnf_protocol::peer::DESTROY_OBJECT,
            _ => HIT,
        });
    }
}

impl Application {
    /// 以正式显示顺序留存伤害和受击位置。
    fn record_display(&mut self, report: Report) {
        self.display.push(report);
    }
}
