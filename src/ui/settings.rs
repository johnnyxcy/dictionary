use std::path::PathBuf;

use dictionary::api_models::{PROVIDER_DEFAULT, effort_label};
use dictionary::settings::{Appearance, Preferences, Provider, SettingsState};
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Selectable, Sizable, WindowExt,
        button::{Button, ButtonVariant, ButtonVariants},
        input::{Input, InputEvent, InputState},
        select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState},
        switch::Switch,
    },
    prelude::FluentBuilder,
    *,
};

#[derive(Clone)]
pub struct PickerItem<T: Clone + PartialEq> {
    pub value: T,
    pub label: SharedString,
}

impl<T: Clone + PartialEq> SelectItem for PickerItem<T> {
    type Value = T;
    fn title(&self) -> SharedString {
        self.label.clone()
    }
    fn value(&self) -> &T {
        &self.value
    }
}

pub enum SettingsEvent {
    Save(Preferences),
    Refresh,
}

pub struct SettingsView {
    state: SettingsState,
    draft: Preferences,
    baseline: Preferences,
    models: Entity<SelectState<SearchableVec<PickerItem<String>>>>,
    skills: Entity<SelectState<Vec<PickerItem<PathBuf>>>>,
    cli_path: Entity<InputState>,
    provider: Entity<SelectState<Vec<PickerItem<Provider>>>>,
    endpoint: Entity<InputState>,
    api_model: Entity<InputState>,
    model_preset: Entity<SelectState<Vec<PickerItem<String>>>>,
    thinking_picker: Entity<SelectState<Vec<PickerItem<String>>>>,
    api_key: Entity<InputState>,
    saving: bool,
    confirming_discard: bool,
    refreshing: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

impl SettingsView {
    pub fn new(
        state: SettingsState,
        refreshing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let draft = state.preferences.clone().unwrap_or_default();
        let models = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(Vec::<PickerItem<String>>::new()),
                None,
                window,
                cx,
            )
            .searchable(true)
        });
        let skills =
            cx.new(|cx| SelectState::new(Vec::<PickerItem<PathBuf>>::new(), None, window, cx));
        let cli_path = cx.new(|cx| InputState::new(window, cx).placeholder("Automatic discovery"));
        cli_path.update(cx, |input, cx| {
            input.set_value(
                draft
                    .cli_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                window,
                cx,
            )
        });
        let provider = cx.new(|cx| {
            let items = [Provider::OpenAi, Provider::DeepSeek, Provider::Custom]
                .map(|value| PickerItem {
                    value,
                    label: value.label().into(),
                })
                .to_vec();
            SelectState::new(items, None, window, cx)
        });
        let profile = draft.api.profile();
        let endpoint = cx.new(|cx| InputState::new(window, cx).default_value(profile.endpoint));
        let api_model = cx.new(|cx| InputState::new(window, cx).default_value(profile.model));
        let api_key = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .default_value(profile.key.0)
        });
        let model_preset =
            cx.new(|cx| SelectState::new(Vec::<PickerItem<String>>::new(), None, window, cx));
        let thinking_picker =
            cx.new(|cx| SelectState::new(Vec::<PickerItem<String>>::new(), None, window, cx));
        let subscriptions = vec![
            cx.subscribe_in(
                &model_preset,
                window,
                |this: &mut Self, _, event, window, cx| {
                    if let SelectEvent::Confirm(Some(id)) = event {
                        if !id.is_empty() {
                            this.draft.api.profile_mut().model = id.clone();
                            this.api_model
                                .update(cx, |input, cx| input.set_value(id.clone(), window, cx));
                        }
                        this.sync_thinking_picker(window, cx);
                        this.changed(cx);
                    }
                },
            ),
            cx.subscribe_in(
                &thinking_picker,
                window,
                |this: &mut Self, _, event, _, cx| {
                    if let SelectEvent::Confirm(Some(effort)) = event {
                        if this.draft.api.enabled {
                            this.draft.api.profile_mut().set_effort(effort);
                        } else {
                            this.draft.effort = effort.clone();
                        }
                        this.changed(cx);
                    }
                },
            ),
            cx.subscribe_in(
                &provider,
                window,
                |this: &mut Self, _, event, window, cx| {
                    if let SelectEvent::Confirm(Some(provider)) = event {
                        this.draft.api.provider = *provider;
                        this.sync_api_inputs(window, cx);
                        this.changed(cx);
                    }
                },
            ),
            cx.subscribe_in(&endpoint, window, |this: &mut Self, input, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = input.read(cx).value();
                    if this.draft.api.profile().endpoint != value.trim() {
                        this.draft.api.profile_mut().endpoint = value.trim().into();
                        this.changed(cx);
                    }
                }
            }),
            cx.subscribe_in(
                &api_model,
                window,
                |this: &mut Self, input, event, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        let value = input.read(cx).value();
                        if this.draft.api.profile().model != value.trim() {
                            this.draft.api.profile_mut().model = value.trim().into();
                            this.sync_thinking_picker(window, cx);
                            this.changed(cx);
                        }
                    }
                },
            ),
            cx.subscribe_in(&api_key, window, |this: &mut Self, input, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = input.read(cx).value();
                    if this.draft.api.profile().key.0 != value.trim() {
                        this.draft.api.profile_mut().key.0 = value.trim().into();
                        this.changed(cx);
                    }
                }
            }),
            cx.subscribe_in(&cli_path, window, |this: &mut Self, input, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = input.read(cx).value();
                    this.draft.cli_path =
                        (!value.trim().is_empty()).then(|| PathBuf::from(value.trim()));
                    this.changed(cx);
                }
            }),
            cx.subscribe_in(&models, window, |this: &mut Self, _, event, window, cx| {
                if let SelectEvent::Confirm(Some(value)) = event
                    && let Some(model) = this
                        .state
                        .catalog
                        .as_ref()
                        .and_then(|c| c.models.iter().find(|m| m.model == *value))
                {
                    this.draft.select_cli_model(model);
                    this.sync_thinking_picker(window, cx);
                    this.changed(cx);
                }
            }),
            cx.subscribe_in(&skills, window, |this: &mut Self, _, event, _, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.draft.skill_path = value.clone();
                    this.changed(cx);
                }
            }),
        ];
        let mut view = Self {
            state,
            baseline: draft.clone(),
            draft,
            provider,
            endpoint,
            api_model,
            model_preset,
            thinking_picker,
            api_key,
            models,
            skills,
            cli_path,
            saving: false,
            confirming_discard: false,
            refreshing,
            _subscriptions: subscriptions,
        };
        view.sync_api_pickers(window, cx);
        view.sync_pickers(window, cx);
        view
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }

    fn has_unsaved_changes(&self) -> bool {
        self.draft != self.baseline
    }

    fn is_valid(&self) -> bool {
        if self.draft.api.enabled {
            return self.draft.setup(self.state.catalog.as_ref()).is_ok();
        }
        if self.baseline.api.enabled || self.draft.cli_path != self.baseline.cli_path {
            return true;
        }
        if self.state.preferences.is_some() && self.draft.same_generation_settings(&self.baseline) {
            return true;
        }
        self.state
            .catalog
            .as_ref()
            .is_some_and(|catalog| self.draft.setup(catalog).is_ok())
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving || self.confirming_discard || !self.is_valid() {
            return;
        }
        self.saving = true;
        cx.emit(SettingsEvent::Save(self.draft.clone()));
        cx.notify();
    }

    /// Return whether the caller may close Settings immediately.
    pub fn request_cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.saving || self.confirming_discard {
            return false;
        }
        if !self.has_unsaved_changes() {
            return true;
        }

        self.confirming_discard = true;
        let view = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let keep_editing = view.clone();
            let discard = view.clone();
            alert
                .title("Discard changes?")
                .description("Unsaved changes will be discarded.")
                .confirm()
                .cancel_text("Keep editing")
                .ok_text("Discard")
                .ok_variant(ButtonVariant::Danger)
                .on_cancel(move |_, _, cx| {
                    keep_editing
                        .update(cx, |view, cx| {
                            view.confirming_discard = false;
                            cx.notify();
                        })
                        .ok();
                    true
                })
                .on_ok(move |_, window, cx| {
                    discard
                        .update(cx, |view, cx| {
                            view.confirming_discard = false;
                            cx.notify();
                        })
                        .ok();
                    // Settings opens only when no other dialog is present;
                    // close it and this confirmation without an extra auto-close.
                    window.close_all_dialogs(cx);
                    false
                })
        });
        cx.notify();
        false
    }

    fn sync_api_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let profile = self.draft.api.profile();
        self.sync_api_pickers(window, cx);
        self.endpoint.update(cx, |input, cx| {
            input.set_value(profile.endpoint, window, cx)
        });
        self.api_model
            .update(cx, |input, cx| input.set_value(profile.model, window, cx));
        self.api_key
            .update(cx, |input, cx| input.set_value(profile.key.0, window, cx));
    }

    fn sync_api_pickers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let models = self.draft.api.provider.models();
        let model = self.draft.api.profile().model;
        let mut items: Vec<_> = models
            .iter()
            .map(|&(id, _)| PickerItem {
                value: id.to_owned(),
                label: id.into(),
            })
            .collect();
        items.push(PickerItem {
            value: String::new(),
            label: "Enter model ID…".into(),
        });
        let selected = if models.iter().any(|&(id, _)| id == model) {
            model
        } else {
            String::new()
        };
        self.model_preset.update(cx, |state, cx| {
            state.set_items(items, window, cx);
            state.set_selected_value(&selected, window, cx);
        });
        self.sync_thinking_picker(window, cx);
    }

    fn sync_thinking_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let item = |effort: &str| PickerItem {
            value: effort.to_owned(),
            label: effort_label(effort).to_owned().into(),
        };
        let (items, selected) = if self.draft.api.enabled {
            let profile = self.draft.api.profile();
            let efforts = self.draft.api.provider.thinking(&profile.model).efforts();
            let items = std::iter::once(PROVIDER_DEFAULT)
                .chain(efforts.iter().copied())
                .map(item)
                .collect();
            (items, profile.effort().to_owned())
        } else {
            let model = self
                .state
                .catalog
                .as_ref()
                .and_then(|c| c.models.iter().find(|m| m.model == self.draft.model));
            let items = model
                .into_iter()
                .flat_map(|m| &m.efforts)
                .map(|effort| item(effort))
                .collect();
            (items, self.draft.effort.clone())
        };
        self.thinking_picker.update(cx, |state, cx| {
            state.set_items(items, window, cx);
            state.set_selected_value(&selected, window, cx);
        });
    }

    fn sync_pickers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.provider.update(cx, |state, cx| {
            state.set_selected_value(&self.draft.api.provider, window, cx)
        });
        let models: Vec<_> = self
            .state
            .catalog
            .as_ref()
            .map(|c| {
                c.models
                    .iter()
                    .map(|m| PickerItem {
                        value: m.model.clone(),
                        label: m.display_name.clone().into(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.models.update(cx, |state, cx| {
            state.set_items(SearchableVec::new(models), window, cx);
            state.set_selected_value(&self.draft.model, window, cx);
        });
        let mut skills: Vec<_> = self
            .state
            .catalog
            .as_ref()
            .map(|c| {
                c.skills
                    .iter()
                    .map(|s| PickerItem {
                        value: s.path.clone(),
                        label: format!("{} · {}", s.name, s.path.display()).into(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !self.draft.skill_path.as_os_str().is_empty()
            && !skills.iter().any(|s| s.value == self.draft.skill_path)
        {
            skills.push(PickerItem {
                value: self.draft.skill_path.clone(),
                label: format!("dict · {}", self.draft.skill_path.display()).into(),
            });
        }
        self.skills.update(cx, |state, cx| {
            state.set_items(skills, window, cx);
            state.set_selected_value(&self.draft.skill_path, window, cx);
        });
    }

    pub fn update_state(
        &mut self,
        state: SettingsState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(preferences) = &state.preferences {
            if !self.has_unsaved_changes() {
                self.draft = preferences.clone();
                self.sync_api_inputs(window, cx);
                self.cli_path.update(cx, |input, cx| {
                    input.set_value(
                        preferences
                            .cli_path
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        window,
                        cx,
                    )
                });
            }
            self.baseline = preferences.clone();
        }
        self.state = state;
        self.refreshing = false;
        self.sync_thinking_picker(window, cx);
        self.sync_pickers(window, cx);
        cx.notify();
    }

    pub fn set_refreshing(&mut self, cx: &mut Context<Self>) {
        self.refreshing = true;
        cx.notify();
    }

    pub fn finish_save(&mut self, cx: &mut Context<Self>) {
        self.saving = false;
        cx.notify();
    }

    pub fn refresh_failed(&mut self, cx: &mut Context<Self>) {
        self.refreshing = false;
        cx.notify();
    }

    fn browse_skill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose dictionary SKILL.md".into()),
        });
        cx.spawn_in(window, async move |view, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                view.update_in(cx, |this, window, cx| {
                    this.draft.skill_path = path;
                    this.sync_pickers(window, cx);
                    this.changed(cx);
                })
                .ok();
            }
        })
        .detach();
    }

    fn browse_cli(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose the Codex executable".into()),
        });
        cx.spawn_in(window, async move |view, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                view.update_in(cx, |this, window, cx| {
                    this.cli_path.update(cx, |input, cx| {
                        input.set_value(path.to_string_lossy().into_owned(), window, cx)
                    });
                    this.draft.cli_path = Some(path);
                    this.changed(cx);
                })
                .ok();
            }
        })
        .detach();
    }

    pub fn footer(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .justify_end()
            .gap_2()
            .pt_2()
            .child(
                Button::new("cancel-settings")
                    .label("Cancel")
                    .disabled(self.saving)
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.request_cancel(window, cx) {
                            window.close_dialog(cx);
                        }
                    })),
            )
            .child(
                Button::new("save-settings")
                    .primary()
                    .icon(IconName::Check)
                    .label(if self.saving { "Saving…" } else { "Save" })
                    .disabled(!self.is_valid() || self.saving)
                    .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
            )
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let model = self
            .state
            .catalog
            .as_ref()
            .and_then(|c| c.models.iter().find(|m| m.model == self.draft.model));
        let provider = self.draft.api.provider;
        let manual_model = provider == Provider::Custom
            || self
                .model_preset
                .read(cx)
                .selected_value()
                .is_none_or(String::is_empty);
        let api_profile = self.draft.api.profile();
        let has_thinking_picker = !api_profile.model.is_empty()
            && !provider.thinking(&api_profile.model).efforts().is_empty();
        let supports_fast = model.is_some_and(|m| m.supports_fast);
        let catalog_status = self
            .state
            .catalog
            .as_ref()
            .map(|c| {
                format!(
                    "{} · {} · {}",
                    if self.state.cached {
                        "Cached catalog"
                    } else {
                        "Catalog updated"
                    },
                    super::short_date(&c.retrieved_at),
                    c.cli_version
                )
            })
            .unwrap_or_else(|| "Model catalog unavailable".into());
        div().flex().flex_col().gap_4().w_full()
            .child(div().text_sm().text_color(theme.muted_foreground).child("Choose how new entries are generated. Running and saved entries keep their original settings."))
            .child(div().flex().flex_col().gap_2()
                .child(field_label(IconName::Monitor, "Appearance"))
                .child(div().flex().gap_2().children([(Appearance::System, "System"), (Appearance::Light, "Light"), (Appearance::Dark, "Dark")].map(|(appearance, label)| {
                    Button::new(label).label(label).flex_1().selected(self.draft.appearance == appearance).disabled(self.saving)
                        .on_click(cx.listener(move |this, _, _, cx| { this.draft.appearance = appearance; this.changed(cx); }))
                }))))
            .child(div().flex().flex_col().gap_2()
                .child(field_label(IconName::Cpu, "Lookup backend"))
                .child(div().flex().gap_2().children([(false, "Codex CLI"), (true, "OpenAI-compatible API")].map(|(enabled, label)| {
                    Button::new(label).label(label).flex_1().selected(self.draft.api.enabled == enabled).disabled(self.saving)
                        .on_click(cx.listener(move |this, _, window, cx| { this.draft.api.enabled = enabled; this.sync_thinking_picker(window, cx); this.changed(cx); }))
                }))))
            .when(self.draft.api.enabled, |panel| panel
                .child(div().flex().flex_col().gap_2()
                    .child(field_label(IconName::Monitor, "Provider"))
                    .child(Select::new(&self.provider).w_full().accessibility_label("API provider").disabled(self.saving)))
                .child(div().flex().flex_col().gap_2()
                    .child(field_label(IconName::Terminal, "Chat completions endpoint"))
                    .child(Input::new(&self.endpoint).aria_label("Chat completions endpoint").disabled(self.saving || self.draft.api.provider != Provider::Custom)))
                .child(div().flex().flex_col().gap_2()
                    .child(field_label(IconName::Cpu, "Model"))
                    .when(provider != Provider::Custom, |row| row.child(Select::new(&self.model_preset).w_full().accessibility_label("API model").disabled(self.saving)))
                    .when(manual_model, |row| row.child(Input::new(&self.api_model).aria_label("API model ID").disabled(self.saving))))
                .when(has_thinking_picker, |panel| panel.child(div().flex().flex_col().gap_2()
                    .child(field_label(IconName::Sparkles, "Thinking"))
                    .child(Select::new(&self.thinking_picker).w_full().accessibility_label("API thinking effort").disabled(self.saving))))
                .child(div().flex().flex_col().gap_2()
                    .child(field_label(IconName::Terminal, "API key"))
                    .child(Input::new(&self.api_key).aria_label("API key").disabled(self.saving))
                    .child(div().text_xs().text_color(theme.muted_foreground).child("Saved locally for this provider."))))
            .when(!self.draft.api.enabled, |panel| panel
            .child(div().flex().flex_col().gap_2()
                .child(field_label(IconName::Cpu, "Model"))
                .child(div().w_full().h(px(34.)).child(Select::new(&self.models).w_full().placeholder("Choose a model").accessibility_label("Model").disabled(self.saving))))
            .child(div().flex().flex_col().gap_2()
                .child(field_label(IconName::Sparkles, "Thinking"))
                .child(Select::new(&self.thinking_picker).w_full().placeholder("Choose a thinking effort").accessibility_label("CLI thinking effort").disabled(self.saving || model.is_none())))
            .child(div().flex().items_center().justify_between().gap_4()
                .child(div().flex().flex_col().gap_1().flex_1()
                    .child(field_label(IconName::Zap, "Fast mode"))
                    .child(div().text_xs().text_color(theme.muted_foreground).child(if supports_fast {
                        "Faster responses with higher usage. Thinking effort stays the same."
                    } else if self.draft.fast_mode {
                        "Turn off Fast mode to use this model."
                    } else {
                        "This model does not advertise Fast mode."
                    })))
                .child(Switch::new("fast-mode").checked(self.draft.fast_mode).accessibility_label("Fast mode")
                    .disabled(self.saving || (!supports_fast && !self.draft.fast_mode))
                    .on_change(cx.listener(|this, checked, _, cx| { this.draft.fast_mode = *checked; this.changed(cx); })))))
            .child(div().flex().flex_col().gap_2()
                .child(field_label(IconName::BookOpen, "Dictionary skill"))
                .child(div().flex().items_center().gap_2()
                    .child(div().flex_1().min_w_0().h(px(34.)).child(Select::new(&self.skills).w_full().placeholder("Choose a dictionary skill").accessibility_label("Dictionary skill").disabled(self.saving)))
                    .child(Button::new("choose-skill").icon(IconName::FolderOpen).label("Browse…").disabled(self.saving).on_click(cx.listener(|this, _, window, cx| this.browse_skill(window, cx)))))
                .child(div().text_xs().text_color(theme.muted_foreground).child("Each lookup saves a copy of the selected skill for its entry.")))
            .when(!self.draft.api.enabled, |panel| panel.child(div().flex().flex_col().gap_2().pt_3().border_t_1().border_color(theme.border)
                .child(field_label(IconName::Terminal, "CLI location"))
                .child(div().flex().items_center().gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.cli_path).aria_label("CLI executable path").disabled(self.saving)))
                    .child(Button::new("choose-cli").icon(IconName::FolderOpen).label("Browse…").accessibility_label("Browse for CLI executable").disabled(self.saving).on_click(cx.listener(|this, _, window, cx| this.browse_cli(window, cx)))))
                .child(div().text_xs().text_color(theme.muted_foreground).child("Paste the absolute path from command -v codex in Terminal, or leave blank for automatic discovery. Save connects using this location."))
                .child(div().text_xs().text_color(theme.muted_foreground).child("Authentication uses your existing CLI login. If needed, run codex login in Terminal, then Refresh."))
                .child(div().flex().items_center().justify_between().gap_2()
                    .child(div().text_xs().text_color(theme.muted_foreground).child(catalog_status))
                    .child(Button::new("refresh-catalog").small().ghost().icon(IconName::RefreshCw).label(if self.refreshing { "Refreshing…" } else { "Refresh" }).disabled(self.refreshing || self.saving || self.draft.cli_path != self.baseline.cli_path).on_click(cx.listener(|this, _, _, cx| { this.refreshing = true; cx.emit(SettingsEvent::Refresh); cx.notify(); }))))
                .when_some(self.state.catalog.as_ref(), |this, c| this.child(div().text_xs().text_color(theme.muted_foreground).child(format!("CLI: {}", c.executable.display()))))
                .when_some(self.state.diagnostic.clone(), |this, text| this.child(super::message_box(text, theme.danger, theme.border)))))
    }
}

fn field_label(icon: IconName, label: &'static str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .child(Icon::new(icon).small())
        .child(label)
}
