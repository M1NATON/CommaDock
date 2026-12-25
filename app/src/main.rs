#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        label::Label,
    },
    *,
};
use prooflet_core::{Direction, EnglishPunctuator, Punctuator, Translator};
use std::{path::PathBuf, time::Duration};
mod appearance;
use gpui_kit::prelude::FluentBuilder;
mod platform;
mod preferences;
mod settings;
mod tray;
mod update;
use preferences::{Preferences, Target};

actions!(
    prooflet,
    [
        CorrectSelection,
        PunctuateSelection,
        TranslateSelection,
        PreviousOperation,
        NextOperation,
        HidePopup,
        QuitProoflet
    ]
);
#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Correct,
    Punctuation,
    Translate,
}
impl Operation {
    const ALL: [Self; 3] = [Self::Correct, Self::Punctuation, Self::Translate];

    fn index(self) -> usize {
        match self {
            Self::Correct => 0,
            Self::Punctuation => 1,
            Self::Translate => 2,
        }
    }

    fn step(self, forward: bool) -> Self {
        let count = Self::ALL.len();
        let offset = if forward { 1 } else { count - 1 };
        Self::ALL[(self.index() + offset) % count]
    }

    fn label(self) -> &'static str {
        match self {
            Self::Correct => "Исправить",
            Self::Punctuation => "Знаки",
            Self::Translate => "Перевести",
        }
    }
    fn id(self) -> &'static str {
        match self {
            Self::Correct => "correct",
            Self::Punctuation => "punct",
            Self::Translate => "translate",
        }
    }
    fn icon(self) -> Icon {
        match self {
            Self::Correct => icon(include_bytes!("../assets/spell-check.svg")),
            Self::Punctuation => icon(include_bytes!("../assets/text-cursor-input.svg")),
            Self::Translate => icon(include_bytes!("../assets/languages.svg")),
        }
    }
    fn tooltip(self) -> &'static str {
        match self {
            Self::Correct => "Орфография и пунктуация · Ctrl+1",
            Self::Punctuation => "Только пунктуация · Ctrl+2",
            Self::Translate => "RU ↔ EN · Ctrl+3",
        }
    }
}
fn icon(bytes: &'static [u8]) -> Icon {
    Icon::default().data(bytes)
}
fn punctuation(models: &std::path::Path, text: &str) -> anyhow::Result<String> {
    let result = match Direction::from_text(text) {
        Direction::RuEn => Punctuator::load(&models.join("rupunct"))?.restore(text)?,
        Direction::EnRu => EnglishPunctuator::load(&models.join("enpunct"))?.restore(text)?,
    };
    anyhow::ensure!(
        prooflet_core::punctuation_preserves_words(text, &result),
        "Пунктуация не должна менять слова"
    );
    Ok(result)
}
fn transform(
    models: &std::path::Path,
    op: Operation,
    source: &str,
    target: Target,
) -> anyhow::Result<String> {
    anyhow::ensure!(
        !source.trim().is_empty() && source.len() <= prooflet_core::MAX_INPUT,
        "Нет подходящего выделения"
    );
    match op {
        Operation::Correct => {
            let corrected = platform::spelling(source)?;
            punctuation(models, &corrected)
        }
        Operation::Punctuation => punctuation(models, source),
        Operation::Translate => {
            let direction = Direction::from_text(source);
            if matches!(
                (target, direction),
                (Target::Russian, Direction::RuEn) | (Target::English, Direction::EnRu)
            ) {
                return Ok(source.to_owned());
            }
            Translator::load(&models.join("translation"), direction)?
        }
        .translate(source),
    }
}

/// One selection, one user command, one result. Text stays in its source app.
/// No editor widgets, persistent history, background polling, or network.
struct Strip {
    capture: Option<platform::Capture>,
    focus: FocusHandle,
    operation_focus: [FocusHandle; 3],
    busy: bool,
    generation: u64,
    notice: Option<SharedString>,
    detail: Option<SharedString>,
    fallback: Option<String>,
    models: PathBuf,
    preview: bool,
    test_hotkey: bool,
    _hotkey_task: Task<()>,
    _activation: Subscription,
}
impl Strip {
    fn new(window: &mut Window, cx: &mut Context<Self>, preview: bool, test_hotkey: bool) -> Self {
        window.set_window_title(if preview {
            "CommaDock · Preview"
        } else {
            "CommaDock"
        });
        preferences::apply(*cx.global::<Preferences>(), window, cx);
        let focus = cx.focus_handle();
        let operation_focus = std::array::from_fn(|_| cx.focus_handle().tab_stop(true));
        if preview {
            operation_focus[Operation::Correct.index()].focus(window, cx);
        } else {
            focus.focus(window, cx);
        }
        let models = models_dir();
        let (tx, rx) = async_channel::bounded(2);
        if preview {
            drop(tx)
        } else {
            platform::hotkeys(tx, test_hotkey, cx.global::<Preferences>().shortcut);
            if !test_hotkey {
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_secs(3));
                    update::auto_check();
                });
            }
        }
        let activation = cx.observe_window_activation(window, |this, window, _| {
            if !this.preview && !this.busy && !window.is_window_active() {
                platform::hide_popup(window);
            }
        });
        let task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(message) = rx.recv().await {
                if this
                    .update_in(cx, |this, window, cx| {
                        let message = match message {
                            platform::Event::Capture(result) => result,
                            platform::Event::Ready => {
                                platform::hide_popup(window);
                                if std::env::args().any(|a| a == "--settings") {
                                    settings::open(cx);
                                }
                                return;
                            }
                            platform::Event::OpenSettings => {
                                if !this.busy {
                                    platform::hide_popup(window);
                                    settings::open(cx);
                                }
                                return;
                            }
                            platform::Event::Exit => {
                                cx.quit();
                                return;
                            }
                            platform::Event::Error(err) => Err(err),
                        };
                        if this.busy {
                            return;
                        }
                        this.generation = this.generation.wrapping_add(1);
                        this.capture = None;
                        this.notice = None;
                        this.detail = None;
                        this.fallback = None;
                        match message {
                            Ok(capture) => {
                                // The hotkey capture is asynchronous: do not activate the popup
                                // after the user has switched to another application.
                                if !platform::popup_id(window)
                                    .ok()
                                    .is_some_and(|id| platform::context_matches(&capture, id))
                                {
                                    platform::hide_popup(window);
                                    cx.notify();
                                    return;
                                }
                                let position = platform::show_popup(window, capture.anchor());
                                if position.is_err() {
                                    window.activate_window();
                                }
                                this.capture = Some(capture);
                                this.focus_operation(Operation::Correct, window, cx);
                            }
                            Err(err) => {
                                this.notice = Some("Выдели текст в другом приложении".into());
                                this.detail = Some(err.into());
                                let _ = platform::show_popup(window, &platform::cursor_anchor());
                                this.focus.focus(window, cx);
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            capture: None,
            focus,
            operation_focus,
            busy: false,
            generation: 0,
            notice: None,
            detail: None,
            fallback: None,
            models,
            preview,
            test_hotkey,
            _hotkey_task: task,
            _activation: activation,
        }
    }
    fn ready(&self) -> bool {
        (self.capture.is_some() || self.preview) && self.notice.is_none() && !self.busy
    }
    fn focused_operation(&self, window: &Window) -> Operation {
        Operation::ALL
            .into_iter()
            .find(|operation| self.operation_focus[operation.index()].is_focused(window))
            .unwrap_or(Operation::Correct)
    }
    fn focus_operation(&self, operation: Operation, window: &mut Window, cx: &mut Context<Self>) {
        self.operation_focus[operation.index()].focus(window, cx);
        cx.notify();
    }
    fn navigate(&self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.ready() {
            self.focus_operation(self.focused_operation(window).step(forward), window, cx);
        } else if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
    }
    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.generation = self.generation.wrapping_add(1);
        self.capture = None;
        self.notice = None;
        self.detail = None;
        self.fallback = None;
        cx.notify();
        if self.preview {
            window.remove_window();
        } else {
            platform::hide_popup(window);
        }
    }
    fn finish_notice(&mut self, text: &'static str, error: Option<String>, cx: &mut Context<Self>) {
        if self.test_hotkey {
            eprintln!("Test state: {} {:?}", text, error);
        }
        self.busy = false;
        self.notice = Some(text.into());
        self.detail = error.map(Into::into);
        cx.notify();
    }
    fn flash_and_hide(&mut self, text: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_notice(text, None, cx);
        let generation = self.generation;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(650))
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.generation == generation && !this.busy {
                    this.dismiss(window, cx);
                }
            });
        })
        .detach();
    }
    fn start(&mut self, op: Operation, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready() {
            return;
        }
        if self.test_hotkey {
            eprintln!(
                "Test operation {} editable={}",
                op.id(),
                self.capture.as_ref().is_some_and(|c| c.editable())
            );
        }
        let capture = self.capture.clone();
        let source = match &capture {
            Some(c) => c.text().to_owned(),
            None if self.preview => "hello how are you today".to_owned(),
            None => return,
        };
        let popup = match platform::popup_id(window) {
            Ok(v) => v,
            Err(e) => {
                self.finish_notice("Не удалось определить окно", Some(e.to_string()), cx);
                return;
            }
        };
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.busy = true;
        // The action buttons disappear during work; keep Escape on the live root.
        self.focus.focus(window, cx);
        self.notice = Some(
            match op {
                Operation::Correct => "Исправляю…",
                Operation::Punctuation => "Расставляю знаки…",
                Operation::Translate => "Перевожу…",
            }
            .into(),
        );
        self.detail = None;
        self.fallback = None;
        cx.notify();
        let models = self.models.clone();
        let original = source.clone();
        let prefs = *cx.global::<Preferences>();
        let job = cx.background_executor().spawn(async move {
            transform(&models, op, &source, prefs.target).map_err(|e| e.to_string())
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            let clipboard_job = this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    this.busy = false;
                    cx.notify();
                    return None;
                }
                let answer = match result {
                    Ok(answer) => answer,
                    Err(err) => {
                        this.finish_notice("Не удалось обработать", Some(err), cx);
                        return None;
                    }
                };
                if answer == original {
                    this.flash_and_hide("Изменений нет", window, cx);
                    return None;
                }
                if let Some(capture) = capture {
                    // Do not write to the clipboard or move focus if the user left the operation.
                    if !platform::context_matches(&capture, popup) {
                        this.fallback = Some(answer);
                        this.finish_notice("Фокус изменился · результат готов", None, cx);
                        platform::hide_popup(window);
                        return None;
                    }
                    if prefs.copy_only || !capture.editable() {
                        cx.write_to_clipboard(ClipboardItem::new_string(answer.clone()));
                        this.fallback = Some(answer);
                        this.finish_notice(
                            "Результат скопирован",
                            if prefs.copy_only {
                                None
                            } else {
                                Some("Исходный текст доступен только для чтения".into())
                            },
                            cx,
                        );
                        return None;
                    }
                    // Explicit toolbar selection authorizes applying to that selection, not another field.
                    cx.write_to_clipboard(ClipboardItem::new_string(answer.clone()));
                    let sequence = platform::clipboard_sequence();
                    this.notice = Some("Заменяю…".into());
                    this.fallback = Some(answer);
                    cx.notify();
                    Some((capture, sequence))
                } else {
                    this.fallback = Some(answer.clone());
                    cx.write_to_clipboard(ClipboardItem::new_string(answer));
                    this.finish_notice("Тестовый результат скопирован", None, cx);
                    None
                }
            });
            let Ok(Some((capture, sequence))) = clipboard_job else {
                return;
            };
            let source_context = capture.clone();
            let job = cx.background_executor().spawn(async move {
                platform::replace_selection(&capture, sequence, popup).map_err(|e| e.to_string())
            });
            let result = job.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(()) => {
                        if this.test_hotkey {
                            eprintln!("Test replacement sent");
                        }
                        this.capture = None;
                        this.notice = None;
                        this.detail = None;
                        this.fallback = None;
                        platform::hide_popup(window);
                    }
                    Err(e) => {
                        this.finish_notice("Не вставлено · скопировано", Some(e), cx);
                        if !platform::context_matches(&source_context, popup) {
                            platform::hide_popup(window);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn button(&self, op: Operation, window: &Window, cx: &mut Context<Self>) -> Button {
        let button = Button::new(op.id())
            .small()
            .tooltip(op.tooltip())
            .accessibility_label(op.label())
            .track_focus(&self.operation_focus[op.index()])
            .disabled(!self.ready());
        let button = if self.focused_operation(window) == op {
            button.primary()
        } else {
            button.ghost()
        };
        let button = match op {
            Operation::Correct => button
                .icon(icon(include_bytes!("../assets/brand.svg")).text_color(cx.theme().ring))
                .label(op.label()),
            Operation::Punctuation => button.label(op.label()),
            Operation::Translate => button.icon(op.icon()).label(op.label()),
        };
        button.on_click(cx.listener(move |this, _, w, cx| this.start(op, w, cx)))
    }
}
impl Render for Strip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.ready();
        div()
            .size_full()
            .flex()
            .items_center()
            .p_1()
            .gap_1()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .track_focus(&self.focus)
            .key_context("Prooflet")
            .on_action(
                cx.listener(|this, _: &PreviousOperation, w, cx| this.navigate(false, w, cx)),
            )
            .on_action(cx.listener(|this, _: &NextOperation, w, cx| this.navigate(true, w, cx)))
            .on_action(cx.listener(|this, _: &CorrectSelection, w, cx| {
                this.start(Operation::Correct, w, cx)
            }))
            .on_action(cx.listener(|this, _: &PunctuateSelection, w, cx| {
                this.start(Operation::Punctuation, w, cx)
            }))
            .on_action(cx.listener(|this, _: &TranslateSelection, w, cx| {
                this.start(Operation::Translate, w, cx)
            }))
            .on_action(cx.listener(|this, _: &HidePopup, w, cx| this.dismiss(w, cx)))
            .on_action(cx.listener(|_, _: &QuitProoflet, _, cx| {
                if !tray::request(tray::EXIT) {
                    cx.quit()
                }
            }))
            .when(ready, |view| {
                view.child(self.button(Operation::Correct, window, cx))
                    .child(self.button(Operation::Punctuation, window, cx))
                    .child(div().mx_1().h_4().w(px(1.)).bg(cx.theme().border))
                    .child(self.button(Operation::Translate, window, cx))
            })
            .when(!ready, |view| {
                view.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_sm()
                        .child(
                            Label::new(self.notice.clone().unwrap_or_else(|| {
                                if self.test_hotkey {
                                    "Выдели текст · Alt+Q".into()
                                } else {
                                    format!(
                                        "Выдели текст · {}",
                                        cx.global::<Preferences>().shortcut.label()
                                    )
                                    .into()
                                }
                            }))
                            .id("strip-status"),
                        )
                        .when(self.busy, |view| {
                            view.child(gpui_kit::component::spinner::Spinner::new().small())
                        }),
                )
            })
            .when(self.detail.is_some(), |view| {
                view.child(
                    Button::new("details")
                        .ghost()
                        .small()
                        .label("?")
                        .tooltip(self.detail.clone().unwrap_or_default()),
                )
            })
            .when(self.fallback.is_some() && !self.busy, |view| {
                view.child(
                    Button::new("copy-fallback")
                        .ghost()
                        .small()
                        .icon(icon(include_bytes!("../assets/copy.svg")))
                        .tooltip("Копировать результат")
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(text) = this.fallback.clone() {
                                cx.write_to_clipboard(ClipboardItem::new_string(text));
                            }
                            this.dismiss(window, cx);
                        })),
                )
            })
            .child(div().flex_1())
            .when(!ready && !self.busy, |view| {
                view.child(
                    Button::new("settings")
                        .ghost()
                        .small()
                        .label("Настройки…")
                        .tooltip("Настройки CommaDock")
                        .on_click(cx.listener(|_, _, _, cx| settings::open(cx))),
                )
            })
            .child(
                Button::new("hide")
                    .ghost()
                    .small()
                    .icon(icon(include_bytes!("../assets/x.svg")))
                    .tooltip("Скрыть · Esc")
                    .on_click(cx.listener(|this, _, w, cx| this.dismiss(w, cx))),
            )
    }
}
fn main() {
    if std::env::args().any(|a| a == "--self-test") {
        if let Err(e) = self_test() {
            eprintln!("{e:#}");
            std::process::exit(1);
        }
        return;
    }
    let preview = std::env::args().any(|a| a == "--preview");
    let test_hotkey = std::env::args().any(|a| a == "--test-hotkey");
    let _instance = if preview || test_hotkey || std::env::args().any(|a| a == "--settings-preview")
    {
        None
    } else {
        match tray::Instance::acquire() {
            Ok(Some(i)) => Some(i),
            Ok(None) => {
                let _ = tray::request(tray::OPEN_SETTINGS);
                return;
            }
            Err(e) => {
                eprintln!("Instance: {e}");
                return;
            }
        }
    };
    application().with_assets(assets::Assets).run(move |cx| {
        init(cx);
        cx.set_global(Preferences::load());
        cx.set_global(settings::SettingsWindow::default());
        if std::env::args().any(|a| a == "--settings-preview") {
            settings::open(cx);
            return;
        }
        cx.bind_keys([
            KeyBinding::new("ctrl-1", CorrectSelection, Some("Prooflet")),
            KeyBinding::new("ctrl-2", PunctuateSelection, Some("Prooflet")),
            KeyBinding::new("ctrl-3", TranslateSelection, Some("Prooflet")),
            KeyBinding::new("left", PreviousOperation, Some("Prooflet")),
            KeyBinding::new("shift-tab", PreviousOperation, Some("Prooflet")),
            KeyBinding::new("right", NextOperation, Some("Prooflet")),
            KeyBinding::new("tab", NextOperation, Some("Prooflet")),
            KeyBinding::new("escape", HidePopup, Some("Prooflet")),
            KeyBinding::new("ctrl-shift-q", QuitProoflet, Some("Prooflet")),
        ]);
        let bounds = Bounds::centered(None, size(px(318.), px(38.)), cx);
        open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                window_min_size: Some(size(px(318.), px(38.))),
                ..Default::default()
            },
            cx,
            move |w, cx| cx.new(|cx| Strip::new(w, cx, preview, test_hotkey)),
        )
        .detach_and_log_err(cx);
    });
}
fn models_dir() -> PathBuf {
    std::env::var_os("PROOFLET_MODELS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::current_exe()
                .unwrap_or_default()
                .parent()
                .unwrap_or(std::path::Path::new("."))
                .join("models")
        })
}
fn self_test() -> anyhow::Result<()> {
    let models = models_dir();
    let p = Punctuator::load(&models.join("rupunct"))?.restore("привет как дела")?;
    anyhow::ensure!(
        p.starts_with("Привет, как дела") && p.ends_with(['?', '!', '.']),
        "Unexpected punctuation: {p}"
    );
    println!("Punctuation: {p}");
    let en =
        EnglishPunctuator::load(&models.join("enpunct"))?.restore("hello how are you today")?;
    println!("English punctuation: {en}");
    anyhow::ensure!(en != "hello how are you today", "EN punctuation unchanged");
    let t = Translator::load(&models.join("translation"), Direction::RuEn)?
        .translate("Доброе утро! Как твои дела?")?;
    anyhow::ensure!(t.contains("Good morning"), "Unexpected RU→EN: {t}");
    println!("RU→EN: {t}");
    let t = Translator::load(&models.join("translation"), Direction::EnRu)?
        .translate("I am working on a new project.")?;
    anyhow::ensure!(t.contains("проект"), "Unexpected EN→RU: {t}");
    println!("EN→RU: {t}");
    let s = platform::spelling("I recieved your mesage.")?;
    anyhow::ensure!(s != "I recieved your mesage.", "No spelling corrections");
    println!("Spelling: {s}");
    let ru = platform::spelling("Я палучил сообшение.")?;
    println!("RU spelling: {ru}");
    anyhow::ensure!(ru != "Я палучил сообшение.", "RU spelling unchanged");
    Ok(())
}

#[cfg(test)]
mod keyboard_tests {
    use super::Operation;

    #[test]
    fn operation_navigation_wraps_both_directions() {
        for (index, operation) in Operation::ALL.into_iter().enumerate() {
            assert!(operation.index() == index);
            assert!(operation.step(true) == Operation::ALL[(index + 1) % 3]);
            assert!(operation.step(false) == Operation::ALL[(index + 2) % 3]);
            assert!(operation.step(true).step(false) == operation);
        }
    }
}
