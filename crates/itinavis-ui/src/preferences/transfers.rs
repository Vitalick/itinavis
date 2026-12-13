use super::*;
use crate::settings::Collision;

impl Preferences {
    pub(super) fn transfer_page(&self, cx: &Context<Self>) -> Vec<Field> {
        let options = &self.draft.transfer;
        vec![
            self.check("serial", self.draft.serial, |p, v| p.draft.serial = v, cx)
                .hint("pref_queue_hint", cx),
            self.choice(
                "tx_collision",
                [
                    ("tx_ask", Collision::Ask),
                    ("tx_skip", Collision::Skip),
                    ("tx_both", Collision::Both),
                ],
                options.collision,
                |p, v| p.draft.transfer.collision = v,
                cx,
            ),
            self.check(
                "tx_time",
                options.preserve_time,
                |p, v| p.draft.transfer.preserve_time = v,
                cx,
            ),
            self.check(
                "tx_attrs",
                options.preserve_attributes,
                |p, v| p.draft.transfer.preserve_attributes = v,
                cx,
            ),
            self.check(
                "tx_verify",
                options.verify,
                |p, v| p.draft.transfer.verify = v,
                cx,
            ),
            self.check(
                "tx_notice_start",
                options.start_notice,
                |p, v| p.draft.transfer.start_notice = v,
                cx,
            ),
            self.check(
                "tx_notice_finish",
                options.finish_notice,
                |p, v| p.draft.transfer.finish_notice = v,
                cx,
            ),
            self.choice(
                "tx_duration",
                [("tx_3s", 3), ("tx_5s", 5), ("tx_10s", 10), ("tx_sticky", 0)],
                options.seconds,
                |p, v| p.draft.transfer.seconds = v,
                cx,
            ),
            self.check(
                "tx_sound",
                options.sound,
                |p, v| p.draft.transfer.sound = v,
                cx,
            ),
        ]
    }
}
