use dictionary::{
    model::{Attempt, AttemptStatus, Setup},
    notifications::{JobNotifications, NotificationEffects, attempt_from_tag},
    service::Event,
};

fn attempt(input: &str, status: AttemptStatus) -> Attempt {
    let mut attempt = Attempt::new(
        input.into(),
        Setup {
            executable: "/unused-cli".into(),
            cli_version: "fixture".into(),
            model: "fixture-model".into(),
            effort: "low".into(),
            service_tier: None,
            skill_path: "/unused-skill".into(),
            skill_name: "dict".into(),
        },
        "fixture-hash".into(),
    );
    attempt.status = status;
    attempt
}

fn finished(attempt: &Attempt) -> Event {
    Event::Finished {
        attempt: Box::new(attempt.clone()),
        save_error: None,
    }
}

fn authorized() -> JobNotifications {
    let mut state = JobNotifications::default();
    let started = attempt("authorize", AttemptStatus::Running);
    assert!(
        state
            .receive(&Event::Started(Box::new(started)))
            .request_permission
    );
    assert!(state.authorization_resolved(true).deliver.is_empty());
    state
}

#[test]
fn concurrent_completions_wait_for_permission_and_are_delivered_once_in_order() {
    let mut state = JobNotifications::default();
    let first = attempt("first", AttemptStatus::Succeeded);
    let second = attempt("second", AttemptStatus::Failed);
    // A very fast job can finish before the UI has observed Started.
    let effects = state.receive(&finished(&first));
    assert!(effects.request_permission);
    assert!(effects.deliver.is_empty());
    assert_eq!(
        state.receive(&finished(&first)),
        NotificationEffects::default()
    );
    assert_eq!(
        state.receive(&finished(&second)),
        NotificationEffects::default()
    );
    let ready = state.authorization_resolved(true);
    assert_eq!(
        ready
            .deliver
            .iter()
            .map(|n| &n.attempt_id)
            .collect::<Vec<_>>(),
        vec![&first.id, &second.id]
    );
    assert_eq!(
        state.authorization_resolved(true),
        NotificationEffects::default()
    );
    assert_eq!(
        state.receive(&finished(&first)),
        NotificationEffects::default()
    );
    let regenerated = attempt("first", AttemptStatus::Succeeded);
    assert_eq!(state.receive(&finished(&regenerated)).deliver.len(), 1);
}

#[test]
fn denied_permission_drops_results_and_a_new_job_rechecks_system_settings() {
    let mut state = JobNotifications::default();
    let old = attempt("old", AttemptStatus::Succeeded);
    assert!(state.receive(&finished(&old)).request_permission);
    assert!(state.authorization_resolved(false).deliver.is_empty());
    assert!(
        state
            .receive(&finished(&attempt("also denied", AttemptStatus::Failed)))
            .deliver
            .is_empty()
    );
    let next = attempt("next", AttemptStatus::Running);
    assert!(
        state
            .receive(&Event::Started(Box::new(next.clone())))
            .request_permission
    );
    assert!(
        !state
            .receive(&Event::Opened {
                request_id: 1,
                attempt: Box::new(next.clone())
            })
            .request_permission
    );
    assert!(
        state.authorization_resolved(true).deliver.is_empty(),
        "denied results must not replay after enabling notifications"
    );
    let mut next = next;
    next.status = AttemptStatus::Succeeded;
    assert_eq!(state.receive(&finished(&next)).deliver.len(), 1);
    assert!(state.receive(&finished(&old)).deliver.is_empty());
}

#[test]
fn cached_and_recovered_history_never_prompt_or_notify() {
    let mut state = JobNotifications::default();
    for status in [
        AttemptStatus::Succeeded,
        AttemptStatus::Failed,
        AttemptStatus::Interrupted,
    ] {
        assert_eq!(
            state.receive(&Event::Opened {
                request_id: 1,
                attempt: Box::new(attempt("saved", status))
            }),
            NotificationEffects::default()
        );
    }
    assert_eq!(
        state.receive(&Event::History(Vec::new())),
        NotificationEffects::default()
    );
    assert_eq!(
        state.receive(&finished(&attempt("stopped", AttemptStatus::Cancelled))),
        NotificationEffects::default()
    );
    let queued = attempt("new job", AttemptStatus::Pending);
    assert!(
        state
            .receive(&Event::Opened {
                request_id: 2,
                attempt: Box::new(queued)
            })
            .request_permission
    );
}

#[test]
fn terminal_outcomes_are_distinct_and_cancellation_is_quiet() {
    let mut state = authorized();
    for (status, title) in [
        (AttemptStatus::Succeeded, "Lookup complete"),
        (AttemptStatus::Failed, "Lookup failed"),
        (AttemptStatus::TimedOut, "Lookup timed out"),
        (AttemptStatus::Interrupted, "Lookup interrupted"),
    ] {
        let attempt = attempt("meaning", status);
        let effects = state.receive(&finished(&attempt));
        assert!(!effects.request_permission);
        assert_eq!(effects.deliver.len(), 1);
        assert_eq!(effects.deliver[0].title, title);
    }
    for status in [
        AttemptStatus::Cancelled,
        AttemptStatus::Pending,
        AttemptStatus::Running,
    ] {
        assert_eq!(
            state.receive(&finished(&attempt("quiet", status))),
            NotificationEffects::default()
        );
    }
}

#[test]
fn save_failures_warn_that_the_result_needs_copying() {
    let mut state = authorized();
    for (status, title, guidance) in [
        (
            AttemptStatus::Succeeded,
            "Lookup completed, but wasn't saved",
            "copy the result before closing",
        ),
        (
            AttemptStatus::Failed,
            "Lookup failed",
            "copy any partial output before closing",
        ),
        (
            AttemptStatus::TimedOut,
            "Lookup timed out",
            "copy any partial output before closing",
        ),
        (
            AttemptStatus::Interrupted,
            "Lookup interrupted",
            "copy any partial output before closing",
        ),
    ] {
        let mut attempt = attempt("unsaved", status);
        attempt.answer = "Output retained only in memory".into();
        let effects = state.receive(&Event::Finished {
            attempt: Box::new(attempt),
            save_error: Some("disk full".into()),
        });
        assert_eq!(effects.deliver.len(), 1);
        let notification = &effects.deliver[0];
        assert_eq!(notification.title, title);
        assert!(notification.body.contains(guidance));
        assert!(!notification.body.contains("disk full"));
        assert!(!notification.body.contains("Output retained only in memory"));
    }
}

#[test]
fn banners_bound_multiline_unicode_input_and_use_exact_attempt_click_targets() {
    let mut state = authorized();
    let first = attempt(
        &format!("你好\n\t世界 {}", "译".repeat(200)),
        AttemptStatus::Succeeded,
    );
    let second = attempt("same lookup, another version", AttemptStatus::Succeeded);
    let a = state.receive(&finished(&first)).deliver.remove(0);
    let b = state.receive(&finished(&second)).deliver.remove(0);
    let preview = a.body.lines().next().unwrap();
    assert!(preview.starts_with("你好 世界 "));
    assert_eq!(preview.chars().count(), 121);
    assert!(preview.ends_with('…'));
    assert_ne!(a.tag(), b.tag());
    assert_eq!(attempt_from_tag(&a.tag()), Some(first.id));
    assert_eq!(attempt_from_tag(&b.tag()), Some(second.id));
    assert_eq!(attempt_from_tag("other.application.notification"), None);
    assert_eq!(attempt_from_tag("jdict.lookup.not-an-attempt"), None);
}
