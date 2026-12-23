use crate::preferences::{Appearance, Preferences, Shortcut, Target};
use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        menu::{DropdownMenu, PopupMenuItem},
    },
    *,
};
#[derive(Default)]
pub struct SettingsWindow {
    handle: Option<AnyWindowHandle>,
    opening: bool,
}
impl Global for SettingsWindow {}
pub fn open(cx: &mut App) {
    if let Some(h) = cx.global::<SettingsWindow>().handle {
        if h.update(cx, |_, w, _| w.activate_window()).is_ok() {
            return;
        }
    }
    if cx.global::<SettingsWindow>().opening {
        return;
    }
    cx.global_mut::<SettingsWindow>().opening = true;
    let bounds = Bounds::centered(None, size(px(488.), px(382.)), cx);
    let task = open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(488.), px(382.))),
            titlebar: None,
            is_resizable: false,
            ..Default::default()
        },
        cx,
        |w, cx| cx.new(|cx| SettingsView::new(w, cx)),
    );
    cx.spawn(async move |cx| {
        let result = task.await;
        let _ = cx.update(|cx| {
            let s = cx.global_mut::<SettingsWindow>();
            s.opening = false;
            if let Ok((h, _)) = result {
                s.handle = Some(h);
            }
        });
    })
    .detach();
}
struct SettingsView {
    draft: Preferences,
    original: Preferences,
    notice: Option<String>,
}
/// Choices are small, closed sets. The menu exposes only the current value at rest;
/// checked choices and arrow-key navigation are provided by the native GPUI menu.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Hotkey(Shortcut),
    Look(Appearance),
    Language(Target),
    Copy(bool),
}
impl Choice {
    fn label(self) -> &'static str {
        match self {
            Self::Hotkey(s) => s.label(),
            Self::Look(Appearance::System) => "Как в Windows",
            Self::Look(Appearance::Light) => "Светлая",
            Self::Look(Appearance::Dark) => "Тёмная",
            Self::Language(Target::Auto) => "Авто · RU ↔ EN",
            Self::Language(Target::English) => "На английский",
            Self::Language(Target::Russian) => "На русский",
            Self::Copy(false) => "Заменить выделение",
            Self::Copy(true) => "Скопировать",
        }
    }
    fn options(self) -> Vec<Self> {
        match self {
            Self::Hotkey(_) => Shortcut::ALL.map(Self::Hotkey).to_vec(),
            Self::Look(_) => [Appearance::System, Appearance::Light, Appearance::Dark]
                .map(Self::Look)
                .to_vec(),
            Self::Language(_) => [Target::Auto, Target::Russian, Target::English]
                .map(Self::Language)
                .to_vec(),
            Self::Copy(_) => vec![Self::Copy(false), Self::Copy(true)],
        }
    }
    fn apply(self, p: &mut Preferences) {
        match self {
            Self::Hotkey(s) => p.shortcut = s,
            Self::Look(a) => p.appearance = a,
            Self::Language(t) => p.target = t,
            Self::Copy(v) => p.copy_only = v,
        }
    }
}
impl SettingsView {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        w.set_window_title("Настройки · CommaDock");
        let p = *cx.global::<Preferences>();
        crate::preferences::apply(p, w, cx);
        Self {
            draft: p,
            original: p,
            notice: None,
        }
    }
    fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.draft.save() {
            Ok(()) => {
                let changed = self.draft.shortcut != self.original.shortcut;
                cx.set_global(self.draft);
                crate::preferences::apply(self.draft, w, cx);
                self.original = self.draft;
                self.notice = Some(
                    if changed {
                        "Клавиша изменится после перезапуска"
                    } else {
                        "Изменения сохранены"
                    }
                    .into(),
                )
            }
            Err(e) => self.notice = Some(format!("Не удалось сохранить: {e}")),
        }
        cx.notify();
    }
    fn group(title: &'static str, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .gap_3()
            .items_center()
            .h_6()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().muted_foreground)
                    .child(title),
            )
            .child(div().flex_1().h(px(1.)).bg(cx.theme().border))
    }
    fn row(
        &self,
        id: &'static str,
        title: &'static str,
        sub: &'static str,
        value: Choice,
        cx: &mut Context<Self>,
    ) -> Div {
        let view = cx.weak_entity();
        let menu = Button::new(id)
            .ghost()
            .small()
            .label(value.label())
            .dropdown_caret(true)
            .accessibility_label(format!("{title}: {}", value.label()))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                for option in value.options() {
                    let view = view.clone();
                    menu = menu.item(
                        PopupMenuItem::new(option.label())
                            .checked(option == value)
                            .on_click(move |_, _, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    option.apply(&mut this.draft);
                                    this.notice = None;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });
        div()
            .flex()
            .items_center()
            .justify_between()
            .h_12()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(div().text_sm().child(title))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(sub),
                    ),
            )
            .child(menu)
    }
}
impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dirty = self.draft != self.original;
        let status = self.notice.clone().unwrap_or_else(|| {
            if dirty {
                "Есть несохранённые изменения".into()
            } else {
                "Обработка на устройстве".into()
            }
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .font_family("Segoe UI")
            .text_color(cx.theme().foreground)
            .bg(cx.theme().background)
            .child(
                div()
                    .h_12()
                    .flex()
                    .px_4()
                    .gap_3()
                    .items_center()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .flex()
                            .gap_2()
                            .items_center()
                            .window_control_area(WindowControlArea::Drag)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .text_color(cx.theme().ring)
                                    .child(
                                        crate::icon(include_bytes!("../assets/brand.svg")).size_6(),
                                    ),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("CommaDock"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("/"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Настройки"),
                            ),
                    )
                    .child(
                        Button::new("settings-close")
                            .ghost()
                            .small()
                            .icon(crate::icon(include_bytes!("../assets/x.svg")))
                            .tooltip("Закрыть настройки")
                            .on_click(cx.listener(|_, _, w, _| w.remove_window())),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .px_5()
                    .py_3()
                    .child(Self::group("Работа с текстом", cx))
                    .child(self.row(
                        "target",
                        "Направление перевода",
                        "Для выделенного фрагмента",
                        Choice::Language(self.draft.target),
                        cx,
                    ))
                    .child(self.row(
                        "mode",
                        "После обработки",
                        "Что сделать с результатом",
                        Choice::Copy(self.draft.copy_only),
                        cx,
                    ))
                    .child(div().h_3())
                    .child(Self::group("Приложение", cx))
                    .child(self.row(
                        "shortcut",
                        "Вызов панели",
                        "Новая клавиша — после перезапуска",
                        Choice::Hotkey(self.draft.shortcut),
                        cx,
                    ))
                    .child(self.row(
                        "appearance",
                        "Тема",
                        "Для панели и настроек",
                        Choice::Look(self.draft.appearance),
                        cx,
                    )),
            )
            .child(
                div()
                    .h_12()
                    .flex()
                    .px_5()
                    .gap_2()
                    .items_center()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().muted)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                crate::icon(include_bytes!("../assets/shield-check.svg")).size_4(),
                            )
                            .child(status),
                    )
                    .children(dirty.then(|| {
                        Button::new("settings-revert")
                            .ghost()
                            .small()
                            .label("Отменить")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.draft = this.original;
                                this.notice = None;
                                cx.notify()
                            }))
                    }))
                    .children(dirty.then(|| {
                        Button::new("settings-save")
                            .primary()
                            .small()
                            .label("Сохранить")
                            .on_click(cx.listener(|this, _, w, cx| this.save(w, cx)))
                    })),
            )
    }
}
