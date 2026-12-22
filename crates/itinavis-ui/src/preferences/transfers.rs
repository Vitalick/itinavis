use super::*;
use crate::settings::Collision;

impl Preferences {
    pub(super) fn transfer_page(&self, cx: &Context<Self>) -> Vec<Field> {
        let options = &self.draft.transfer;
        vec![
            self.check(
                "transfer.delete.confirm_permanent",
                options.confirm_permanent_delete,
                |p, v| p.draft.transfer.confirm_permanent_delete = v,
                cx,
            ),
            self.check(
                "transfer.serial",
                self.draft.serial,
                |p, v| p.draft.serial = v,
                cx,
            )
            .hint("settings.queue_hint", cx),
            self.choice(
                "transfer.speed.title",
                [
                    ("transfer.speed.unlimited", 0),
                    ("transfer.speed.kib_128", 128),
                    ("transfer.speed.mib_1", 1024),
                    ("transfer.speed.mib_10", 10240),
                ],
                options.rate_kib,
                |p, v| p.draft.transfer.rate_kib = v,
                cx,
            )
            .hint("transfer.speed.hint", cx),
            self.choice(
                "transfer.conflict.collision",
                [
                    ("transfer.conflict.ask", Collision::Ask),
                    ("transfer.conflict.skip", Collision::Skip),
                    ("transfer.conflict.both", Collision::Both),
                ],
                options.collision,
                |p, v| p.draft.transfer.collision = v,
                cx,
            ),
            self.check(
                "transfer.copy.time",
                options.preserve_time,
                |p, v| p.draft.transfer.preserve_time = v,
                cx,
            ),
            self.check(
                "transfer.copy.attrs",
                options.preserve_attributes,
                |p, v| p.draft.transfer.preserve_attributes = v,
                cx,
            ),
            self.check(
                "transfer.copy.verify",
                options.verify,
                |p, v| p.draft.transfer.verify = v,
                cx,
            ),
            self.check(
                "transfer.notice.start",
                options.start_notice,
                |p, v| p.draft.transfer.start_notice = v,
                cx,
            ),
            self.check(
                "transfer.notice.finish",
                options.finish_notice,
                |p, v| p.draft.transfer.finish_notice = v,
                cx,
            ),
            self.choice(
                "transfer.notice.duration",
                [
                    ("transfer.notice.short", 3),
                    ("transfer.notice.medium", 5),
                    ("transfer.notice.long", 10),
                    ("transfer.notice.sticky", 0),
                ],
                options.seconds,
                |p, v| p.draft.transfer.seconds = v,
                cx,
            ),
            self.check(
                "transfer.sound.connected",
                options.sound_connected,
                |p, v| p.draft.transfer.sound_connected = v,
                cx,
            ),
            self.check(
                "transfer.sound.disconnect",
                options.sound_disconnect,
                |p, v| p.draft.transfer.sound_disconnect = v,
                cx,
            ),
            self.check(
                "transfer.sound.sync",
                options.sound_sync,
                |p, v| p.draft.transfer.sound_sync = v,
                cx,
            ),
            self.check(
                "transfer.sound.success",
                options.sound,
                |p, v| p.draft.transfer.sound = v,
                cx,
            ),
            self.check(
                "transfer.sound.error",
                options.sound_error,
                |p, v| p.draft.transfer.sound_error = v,
                cx,
            ),
        ]
    }
}
