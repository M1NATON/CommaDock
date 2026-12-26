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
mod engine;
use engine::{Engine, Tool};
use gpui_kit::prelude::FluentBuilder;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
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
        OpenTools,
        ConfirmReview,
        HidePopup,
        QuitProoflet
    ]
);
#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Correct,
    Punctuation,
    Translate,
    Tool(Tool),
}
impl Operation {
    const ALL: [Self; 3] = [Self::Correct, Self::Punctuation, Self::Translate];

    fn index(self) -> usize {
        match self {
            Self::Correct => 0,
            Self::Punctuation => 1,
            Self::Translate => 2,
            Self::Tool(_) => unreachable!("tools are outside the primary toolbar"),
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
            Self::Tool(tool) => tool.label(),
        }
    }
    fn id(self) -> &'static str {
        match self {
            Self::Correct => "correct",
            Self::Punctuation => "punct",
            Self::Translate => "translate",
            Self::Tool(tool) => tool.label(),
        }
    }
    fn icon(self) -> Icon {
        match self {
            Self::Correct => icon(include_bytes!("../assets/spell-check.svg")),
            Self::Punctuation => icon(include_bytes!("../assets/text-cursor-input.svg")),
            Self::Translate => icon(include_bytes!("../assets/languages.svg")),
            Self::Tool(_) => icon(include_bytes!("../assets/text-cursor-input.svg")),
        }
    }
    fn tooltip(self) -> &'static str {
        match self {
            Self::Correct => "Орфография и пунктуация · Ctrl+1",
            Self::Punctuation => "Только пунктуация · Ctrl+2",
            Self::Translate => "RU ↔ EN · Ctrl+3",
            Self::Tool(tool) => tool.label(),
        }
    }
}
fn icon(bytes: &'static [u8]) -> Icon {
    Icon::default().data(bytes)
}
struct Undo {
    source: platform::Capture,
    result: Arc<str>,
    sent: std::time::Instant,
}
impl Undo {
    fn matches(&self, selection: &platform::Capture) -> bool {
        undo_allowed(
            self.sent.elapsed(),
            platform::same_field(&self.source, selection),
            selection.editable(),
            selection.text(),
            &self.result,
        )
    }
}
fn undo_allowed(
    age: Duration,
    same_field: bool,
    editable: bool,
    selected: &str,
    result: &str,
) -> bool {
    age < Duration::from_secs(300) && same_field && editable && selected == result
}
fn copy_checked(text: &str, cx: &mut App) -> Option<u32> {
    cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    let seq = platform::clipboard_sequence();
    (seq != 0 && platform::clipboard_matches(text) && platform::clipboard_sequence() == seq)
        .then_some(seq)
}
fn changed_words<'a>(
    source: &'a str,
    result: &'a str,
) -> impl Iterator<Item = std::ops::Range<usize>> + 'a {
    let mut before = source.split_whitespace();
    result.split_whitespace().filter_map(move |word| {
        let previous = before.next();
        (previous != Some(word)).then(|| {
            let start = word.as_ptr() as usize - result.as_ptr() as usize;
            start..start + word.len()
        })
    })
}
const BAR_WIDTH: f32 = 368.;
struct Strip {
    capture: Option<platform::Capture>,
    focus: FocusHandle,
    operation_focus: [FocusHandle; 3],
    busy: bool,
    generation: u64,
    notice: Option<SharedString>,
    detail: Option<SharedString>,
    last: Option<Arc<str>>,
    undo: Option<Undo>,
    show_copy: bool,
    reviewing: bool,
    tools: bool,
    cancelled: Arc<AtomicBool>,
    engine: Engine,
    preview: bool,
    test_hotkey: bool,
    _hotkey_task: Task<()>,
    _activation: Subscription,
}
impl Strip {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        preview: bool,
        test_hotkey: bool,
        rx: async_channel::Receiver<platform::Event>,
    ) -> Self {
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
        let engine = Engine::new(models_dir());
        if !preview && !test_hotkey {
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_secs(3));
                update::cleanup_old_installers();
                update::auto_check();
            });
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
                        let mut direct = None;
                        let message = match message {
                            platform::Event::Capture(result) => result,
                            platform::Event::Direct(result, index) => {
                                direct = Operation::ALL.get(index).copied();
                                result
                            }
                            platform::Event::LastResult | platform::Event::Original => {
                                if this.busy {
                                    return;
                                }
                                let original = matches!(message, platform::Event::Original);
                                let value = if original {
                                    this.undo.as_ref().map(|u| u.source.text())
                                } else {
                                    this.last.as_deref()
                                };
                                let status = match value {
                                    None => "Нет сохранённого текста",
                                    Some(text) if copy_checked(text, cx).is_some() => {
                                        "Текст скопирован"
                                    }
                                    Some(_) => "Не удалось скопировать текст",
                                };
                                tray::queue_notice("CommaDock", status);
                                return;
                            }
                            platform::Event::Ready => {
                                platform::hide_popup(window);
                                let prefs = cx.global::<Preferences>();
                                if prefs.startup_notice && !this.test_hotkey {
                                    tray::queue_notice(
                                        "CommaDock",
                                        &format!(
                                            "Выделите текст и нажмите {}",
                                            prefs.shortcut.label()
                                        ),
                                    );
                                }
                                if std::env::args().any(|a| a == "--settings")
                                    || (!this.test_hotkey && !prefs.start_hidden)
                                {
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
                        this.collapse(window);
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
                                if let Some(op) = direct {
                                    this.start(op, window, cx);
                                }
                            }
                            Err(err) => {
                                if this.test_hotkey {
                                    eprintln!("Capture failed: {err}");
                                }
                                this.notice = Some(match err.as_str() {
                                    "Приложение не предоставляет выделение" => {
                                        "Поле недоступно".into()
                                    }
                                    "Поля паролей не поддерживаются" => {
                                        "Поле пароля".into()
                                    }
                                    "Приложение исключено из обработки" => {
                                        "В исключениях".into()
                                    }
                                    "Нет выделенного текста или фрагмент слишком большой" => {
                                        "Проверь выделение".into()
                                    }
                                    _ => "Ошибка · см. ?".into(),
                                });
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
            last: None,
            undo: None,
            cancelled: Arc::default(),
            tools: false,
            reviewing: false,
            show_copy: false,
            engine,
            preview,
            test_hotkey,
            _hotkey_task: task,
            _activation: activation,
        }
    }
    fn ready(&self) -> bool {
        (self.capture.is_some() || self.preview)
            && self.notice.is_none()
            && !self.busy
            && !self.reviewing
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
        if self.ready() && !self.tools {
            self.focus_operation(self.focused_operation(window).step(forward), window, cx);
        } else if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
    }
    fn collapse(&mut self, window: &mut Window) {
        self.tools = false;
        self.reviewing = false;
        self.show_copy = false;
        window.resize(size(px(BAR_WIDTH), px(38.)));
    }
    fn open_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ready() && !self.tools {
            self.tools = true;
            self.focus.focus(window, cx);
            self.expand(window);
            cx.notify();
        }
    }
    fn expand(&self, window: &mut Window) {
        window.resize(if self.tools {
            size(px(BAR_WIDTH), px(286.))
        } else {
            size(px(540.), px(350.))
        });
        if let Some(capture) = &self.capture {
            let _ = platform::show_popup(window, capture.anchor());
        }
    }
    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.generation = self.generation.wrapping_add(1);
        self.capture = None;
        self.notice = None;
        self.detail = None;
        self.cancelled.store(true, Ordering::Release);
        self.collapse(window);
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
        let source = match &self.capture {
            Some(c) => c.text().to_owned(),
            None if self.preview => "hello how are you today".to_owned(),
            None => return,
        };
        self.collapse(window);
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.busy = true;
        self.focus.focus(window, cx);
        self.notice = Some(
            match op {
                Operation::Correct => "Исправляю…",
                Operation::Punctuation => "Расставляю знаки…",
                Operation::Translate => "Перевожу…",
                Operation::Tool(_) => "Обрабатываю…",
            }
            .into(),
        );
        self.detail = None;
        cx.notify();
        let prefs = *cx.global::<Preferences>();
        let job = self.engine.submit(op, source, prefs.target);
        cx.spawn_in(window, async move |this, cx| {
            let result = job
                .recv()
                .await
                .unwrap_or_else(|_| Err("Движок недоступен".into()));
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                if this.generation != generation {
                    cx.notify();
                    return;
                }
                let answer = match result {
                    Ok(answer) => answer,
                    Err(err) => {
                        this.finish_notice("Не удалось обработать", Some(err), cx);
                        return;
                    }
                };
                if answer == this.source_text() {
                    this.flash_and_hide("Изменений нет", window, cx);
                    return;
                }
                this.last = Some(answer.into());
                if !this.in_context(window) {
                    this.lost_focus(window, cx);
                } else if prefs.preview_changes || this.preview {
                    this.reviewing = true;
                    this.notice = None;
                    this.expand(window);
                    cx.notify();
                } else {
                    this.apply_result(false, window, cx);
                }
            });
        })
        .detach();
    }
    fn source_text(&self) -> &str {
        self.capture
            .as_ref()
            .map_or("hello how are you today", |c| c.text())
    }
    fn in_context(&self, window: &Window) -> bool {
        self.preview
            || self.capture.as_ref().is_some_and(|capture| {
                platform::popup_id(window).is_ok_and(|id| platform::context_matches(capture, id))
            })
    }
    fn lost_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_notice("Фокус изменился", None, cx);
        platform::hide_popup(window);
        tray::queue_notice(
            "Результат готов",
            "Скопируйте последний результат через меню в трее.",
        );
    }
    fn copy_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.collapse(window);
        self.show_copy = true;
        if self
            .last
            .as_deref()
            .and_then(|s| copy_checked(s, cx))
            .is_some()
        {
            self.finish_notice("Результат скопирован", None, cx);
        } else {
            self.finish_notice("Не скопировано · повторить", None, cx);
        }
    }
    fn can_undo(&self) -> bool {
        self.capture
            .as_ref()
            .zip(self.undo.as_ref())
            .is_some_and(|(current, undo)| undo.matches(current))
    }
    fn apply_result(&mut self, undoing: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if !self.in_context(window) {
            self.lost_focus(window, cx);
            return;
        }
        if undoing {
            if !self.can_undo() {
                self.collapse(window);
                self.finish_notice("Выделение изменилось", None, cx);
                return;
            }
            self.last = self.undo.as_ref().map(|u| Arc::from(u.source.text()));
        }
        let Some(answer) = self.last.clone() else {
            return;
        };
        let Some(capture) = self
            .capture
            .clone()
            .filter(|c| c.editable() && !cx.global::<Preferences>().copy_only)
        else {
            self.copy_last(window, cx);
            return;
        };
        self.collapse(window);
        self.show_copy = true;
        let Ok(popup) = platform::popup_id(window) else {
            self.finish_notice("Не удалось определить окно", None, cx);
            return;
        };
        let Some(sequence) = copy_checked(&answer, cx) else {
            self.finish_notice("Не скопировано · повторить", None, cx);
            return;
        };
        self.cancelled = Arc::default();
        let cancelled = self.cancelled.clone();
        self.busy = true;
        self.notice = Some("Заменяю…".into());
        self.focus.focus(window, cx);
        cx.notify();
        let generation = self.generation;
        let job = cx.background_executor().spawn(async move {
            platform::replace_selection(&capture, sequence, popup, &answer, &cancelled)
                .map_err(|e| e.to_string())
        });
        cx.spawn_in(window, async move |this, cx| {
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
                        this.undo = if undoing {
                            None
                        } else {
                            this.capture
                                .take()
                                .zip(this.last.clone())
                                .map(|(source, result)| Undo {
                                    source,
                                    result,
                                    sent: std::time::Instant::now(),
                                })
                        };
                        this.dismiss(window, cx);
                    }
                    Err(e) => {
                        let status = if this
                            .last
                            .as_deref()
                            .is_some_and(platform::clipboard_matches)
                        {
                            "Не вставлено · скопировано"
                        } else {
                            "Буфер изменился"
                        };
                        this.finish_notice(status, Some(e), cx);
                        if !this.in_context(window) {
                            platform::hide_popup(window);
                            tray::queue_notice("CommaDock", status);
                        }
                    }
                }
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
            Operation::Tool(_) => unreachable!("tools use a separate menu"),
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
            .on_action(cx.listener(|this, _: &OpenTools, w, cx| this.open_tools(w, cx)))
            .on_action(cx.listener(|this, _: &ConfirmReview, w, cx| {
                if this.reviewing && this.focus.is_focused(w) {
                    this.apply_result(false, w, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &HidePopup, w, cx| this.dismiss(w, cx)))
            .on_action(cx.listener(|_, _: &QuitProoflet, _, cx| {
                if !tray::request(tray::EXIT) {
                    cx.quit()
                }
            }))
            .when(self.tools, |view| {
                view.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_2()
                        .w_full()
                        .children(Tool::ALL.into_iter().map(|tool| {
                            Button::new(tool.label())
                                .ghost()
                                .label(tool.label())
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.start(Operation::Tool(tool), w, cx)
                                }))
                        }))
                        .child(
                            Button::new("restore-original")
                                .label("Отменить замену")
                                .disabled(!self.can_undo() || cx.global::<Preferences>().copy_only)
                                .tooltip("Выделите результат в исходном поле в течение пяти минут")
                                .on_click(
                                    cx.listener(|this, _, w, cx| this.apply_result(true, w, cx)),
                                ),
                        )
                        .child(
                            Button::new("back")
                                .ghost()
                                .label("Назад")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.collapse(w);
                                    this.focus_operation(Operation::Correct, w, cx);
                                })),
                        ),
                )
            })
            .when(self.reviewing, |view| {
                let editable = self.capture.as_ref().is_some_and(|c| c.editable());
                let result = self.last.as_deref().unwrap_or_default();
                let style = HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    background_color: Some(cx.theme().ring.opacity(0.15)),
                    ..Default::default()
                };
                let highlighted = StyledText::new(result.to_owned()).with_highlights(
                    changed_words(self.source_text(), result).map(|range| (range, style)),
                );
                view.child(
                    div()
                        .flex()
                        .flex_col()
                        .size_full()
                        .gap_2()
                        .p_3()
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child("Исходный текст"),
                        )
                        .child(
                            div()
                                .id("original")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .child(self.source_text().to_owned()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child("Результат"),
                        )
                        .child(
                            div()
                                .id("result")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .child(highlighted),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .when(editable, |row| {
                                    row.child(
                                        Button::new("apply").primary().label("Заменить").on_click(
                                            cx.listener(|this, _, w, cx| {
                                                this.apply_result(false, w, cx)
                                            }),
                                        ),
                                    )
                                })
                                .child(
                                    Button::new("review-copy").label("Копировать").on_click(
                                        cx.listener(|this, _, w, cx| this.copy_last(w, cx)),
                                    ),
                                )
                                .child(
                                    Button::new("cancel")
                                        .ghost()
                                        .label("Отмена · Esc")
                                        .on_click(
                                            cx.listener(|this, _, w, cx| this.dismiss(w, cx)),
                                        ),
                                ),
                        ),
                )
            })
            .when(ready && !self.tools, |view| {
                view.child(self.button(Operation::Correct, window, cx))
                    .child(self.button(Operation::Punctuation, window, cx))
                    .child(div().mx_1().h_4().w(px(1.)).bg(cx.theme().border))
                    .child(self.button(Operation::Translate, window, cx))
                    .child(
                        Button::new("tools")
                            .small()
                            .ghost()
                            .label("…")
                            .tooltip("Инструменты и отмена · Ctrl+4")
                            .accessibility_label("Инструменты и отмена")
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.open_tools(w, cx);
                            })),
                    )
            })
            .when(!ready && !self.reviewing, |view| {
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
            .when(self.show_copy && !self.busy, |view| {
                view.child(
                    Button::new("copy-fallback")
                        .ghost()
                        .small()
                        .icon(icon(include_bytes!("../assets/copy.svg")))
                        .tooltip("Копировать результат")
                        .on_click(cx.listener(|this, _, window, cx| this.copy_last(window, cx))),
                )
            })
            .when(ready && !self.tools, |view| view.child(div().flex_1()))
            .when(!ready && !self.busy && !self.reviewing, |view| {
                view.child(
                    Button::new("settings")
                        .ghost()
                        .small()
                        .label("Настройки…")
                        .tooltip("Настройки CommaDock")
                        .on_click(cx.listener(|_, _, _, cx| settings::open(cx))),
                )
            })
            .when(!self.tools && !self.reviewing, |view| {
                view.child(
                    Button::new("hide")
                        .ghost()
                        .small()
                        .icon(icon(include_bytes!("../assets/x.svg")))
                        .tooltip("Скрыть · Esc")
                        .on_click(cx.listener(|this, _, w, cx| this.dismiss(w, cx))),
                )
            })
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
    let settings_preview = std::env::args().any(|a| a == "--settings-preview");
    let _instance = if preview || test_hotkey || settings_preview {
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
    let prefs = Preferences::load();
    let (tx, rx) = async_channel::bounded(2);
    if preview || settings_preview {
        drop(tx);
    } else {
        platform::hotkeys(tx, test_hotkey, prefs);
    }
    application().with_assets(assets::Assets).run(move |cx| {
        init(cx);
        cx.set_global(prefs);
        cx.set_global(settings::SettingsWindow::default());
        if settings_preview {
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
            KeyBinding::new("ctrl-4", OpenTools, Some("Prooflet")),
            KeyBinding::new("enter", ConfirmReview, Some("Prooflet")),
            KeyBinding::new("escape", HidePopup, Some("Prooflet")),
        ]);
        if prefs.shortcut != preferences::Shortcut::CtrlShiftQ {
            cx.bind_keys([KeyBinding::new(
                "ctrl-shift-q",
                QuitProoflet,
                Some("Prooflet"),
            )]);
        }
        let bounds = Bounds::centered(None, size(px(BAR_WIDTH), px(38.)), cx);
        open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                kind: WindowKind::PopUp,
                show: preview,
                focus: preview,
                is_resizable: false,
                is_minimizable: false,
                window_min_size: Some(size(px(BAR_WIDTH), px(38.))),
                ..Default::default()
            },
            cx,
            move |w, cx| cx.new(|cx| Strip::new(w, cx, preview, test_hotkey, rx)),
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
    let mut spelling = engine::Spelling::default();
    let s = spelling.correct(&models, "I recieved your mesage.", &[])?;
    anyhow::ensure!(
        s == "I received your message.",
        "Unexpected EN spelling: {s}"
    );
    println!("Spelling: {s}");
    let ru = spelling.correct(&models, "Я палучил сообшение.", &[])?;
    println!("RU spelling: {ru}");
    anyhow::ensure!(ru == "Я получил сообщение.", "Unexpected RU spelling: {ru}");
    Ok(())
}

#[cfg(test)]
mod keyboard_tests {
    use super::Operation;

    #[test]
    fn review_highlights_utf8_word_positions() {
        let result = "Да, да\nда!";
        let changes: Vec<_> = super::changed_words("да да да", result)
            .map(|r| &result[r])
            .collect();
        assert_eq!(changes, ["Да,", "да!"]);
    }

    #[test]
    fn undo_requires_fresh_exact_editable_selection() {
        use std::time::Duration;
        let allowed = |seconds, same, editable, text| {
            super::undo_allowed(Duration::from_secs(seconds), same, editable, text, "Текст.")
        };
        assert!(allowed(299, true, true, "Текст."));
        assert!(!allowed(300, true, true, "Текст."));
        assert!(!allowed(1, false, true, "Текст."));
        assert!(!allowed(1, true, false, "Текст."));
        assert!(!allowed(1, true, true, "Текст"));
    }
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
