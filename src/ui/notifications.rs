//! Desktop adapter: authorize asynchronously, then use GPUI's native notification center.

use dictionary::{
    notifications::{JobNotifications, NotificationEffects},
    service::Event,
};
use gpui_kit::{Context, SystemNotification, Task};

#[derive(Default)]
pub struct SystemNotifications {
    state: JobNotifications,
    authorization: Option<Task<()>>,
}

impl SystemNotifications {
    pub fn receive(&mut self, event: &Event, cx: &mut Context<Self>) {
        let effects = self.state.receive(event);
        self.apply(effects, cx);
    }

    fn apply(&mut self, effects: NotificationEffects, cx: &mut Context<Self>) {
        for notification in effects.deliver {
            cx.show_system_notification(SystemNotification {
                tag: notification.tag().into(),
                title: notification.title.into(),
                body: notification.body.into(),
                actions: Vec::new(),
            });
        }
        if effects.request_permission {
            self.authorization = Some(cx.spawn(async move |this, cx| {
                let allowed = request_authorization().await;
                this.update(cx, |this, cx| {
                    let effects = this.state.authorization_resolved(allowed);
                    this.apply(effects, cx);
                })
                .ok();
            }));
        }
    }
}

#[cfg(target_os = "macos")]
async fn request_authorization() -> bool {
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_foundation::{NSBundle, NSError};
    use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};

    // The native framework throws outside a real app bundle (e.g. `cargo run`).
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return false;
    }
    let (sender, receiver) = async_channel::bounded(1);
    let completion = RcBlock::new(move |allowed: Bool, error: *mut NSError| {
        let _ = sender.try_send(allowed.as_bool() && error.is_null());
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &completion,
        );
    receiver.recv().await.unwrap_or(false)
}

#[cfg(not(target_os = "macos"))]
async fn request_authorization() -> bool {
    true
}
