//! Job notification policy, independent of the UI and macOS authorization callbacks.

use std::collections::HashSet;

use crate::{model::AttemptStatus, service::Event};

const TAG_PREFIX: &str = "jdict.lookup.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobNotification {
    pub attempt_id: String,
    pub title: &'static str,
    pub body: String,
}

impl JobNotification {
    /// Every saved version has its own stable notification identity.
    pub fn tag(&self) -> String {
        format!("{TAG_PREFIX}{}", self.attempt_id)
    }
}

/// Only our own attempt identifiers can navigate the application on activation.
pub fn attempt_from_tag(tag: &str) -> Option<String> {
    uuid::Uuid::parse_str(tag.strip_prefix(TAG_PREFIX)?)
        .ok()
        .map(|id| id.to_string())
}

#[derive(Default)]
enum Permission {
    #[default]
    Unknown,
    Requesting,
    Allowed,
    Denied,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct NotificationEffects {
    pub request_permission: bool,
    pub deliver: Vec<JobNotification>,
}

#[derive(Default)]
pub struct JobNotifications {
    permission: Permission,
    pending: Vec<JobNotification>,
    finished: HashSet<String>,
}

impl JobNotifications {
    /// Prompt in the context of a real job; opening cached history never prompts or notifies.
    pub fn receive(&mut self, event: &Event) -> NotificationEffects {
        let mut effects = NotificationEffects::default();
        match event {
            Event::Opened { attempt, .. } | Event::Started(attempt)
                if attempt.status.is_active() =>
            {
                // Rechecking after a denial honors a later change in System Settings.
                // macOS remembers the decision and does not repeat the permission prompt.
                if matches!(self.permission, Permission::Unknown | Permission::Denied) {
                    self.permission = Permission::Requesting;
                    effects.request_permission = true;
                }
            }
            Event::Finished {
                attempt,
                save_error,
            } => {
                let (title, detail) = match attempt.status {
                    AttemptStatus::Succeeded => {
                        ("Lookup complete", "Your dictionary entry is ready.")
                    }
                    AttemptStatus::Failed => {
                        ("Lookup failed", "Open JDict for details and to try again.")
                    }
                    AttemptStatus::TimedOut => ("Lookup timed out", "Open JDict to try again."),
                    AttemptStatus::Interrupted => (
                        "Lookup interrupted",
                        "Open JDict for details and to try again.",
                    ),
                    // Cancellation is an explicit user action; queued/running jobs aren't finished.
                    _ => return effects,
                };
                let (title, detail) = if save_error.is_some() {
                    if attempt.status == AttemptStatus::Succeeded {
                        (
                            "Lookup completed, but wasn't saved",
                            "Open JDict to copy the result before closing the app.",
                        )
                    } else {
                        (
                            title,
                            "This attempt wasn't saved. Open JDict to copy any partial output before closing the app.",
                        )
                    }
                } else {
                    (title, detail)
                };
                if !self.finished.insert(attempt.id.clone()) {
                    return effects;
                }
                let notification = JobNotification {
                    attempt_id: attempt.id.clone(),
                    title,
                    body: format!("{}\n{detail}", input_preview(&attempt.input)),
                };
                match self.permission {
                    Permission::Allowed => effects.deliver.push(notification),
                    Permission::Denied => {}
                    Permission::Unknown => {
                        self.pending.push(notification);
                        self.permission = Permission::Requesting;
                        effects.request_permission = true;
                    }
                    Permission::Requesting => self.pending.push(notification),
                }
            }
            _ => {}
        }
        effects
    }

    /// Hold completions until the user answers, so the first job's notification isn't lost.
    pub fn authorization_resolved(&mut self, allowed: bool) -> NotificationEffects {
        if !matches!(self.permission, Permission::Requesting) {
            return NotificationEffects::default();
        }
        self.permission = if allowed {
            Permission::Allowed
        } else {
            Permission::Denied
        };
        let pending = std::mem::take(&mut self.pending);
        NotificationEffects {
            request_permission: false,
            deliver: if allowed { pending } else { Vec::new() },
        }
    }
}

/// Keep banners short and readable without exposing a whole answer or raw process error.
fn input_preview(input: &str) -> String {
    let normalized = input.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = normalized.chars().filter(|c| !c.is_control());
    let mut preview: String = chars.by_ref().take(120).collect();
    if chars.next().is_some() {
        preview.push('…');
    }
    preview
}
