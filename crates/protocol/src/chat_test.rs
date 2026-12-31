use super::*;

/// 与 test_chat_exe 的原指令样本逐项核对，避免依赖真实网络耗时或线程调度。
#[test]
fn chat_rate_boundaries() {
    let start = Instant::now();
    for samples in [
        [
            (0, "甲", true),
            (99, "乙", false),
            (100, "乙", false),
            (200, "乙", true),
            (300, "甲", true),
        ],
        [
            (0, "Ab", true),
            (100, "Ab", false),
            (900, "Ab", false),
            (1000, "Ab", true),
            (1100, "ab", true),
        ],
    ] {
        let mut rate = ChatRate::default();
        for (ms, text, allowed) in samples {
            assert_eq!(
                rate.permit(text, start + Duration::from_millis(ms)),
                allowed,
                "{ms}ms {text}"
            );
        }
    }
    let mut rate = ChatRate::default();
    assert!(rate.permit("123", start));
    assert!(!rate.permit("123", start + Duration::from_millis(999)));
}
