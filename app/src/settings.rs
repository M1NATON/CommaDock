use crate::preferences::{Appearance, Preferences, Shortcut, Target};
use crate::update::{self, Update};
use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        menu::{DropdownMenu, PopupMenuItem},
        switch::Switch,
    },
    *,
};
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::Command;
#[cfg(windows)]
const AUTOSTART_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const AUTOSTART_VALUE: &str = "CommaDock";

fn autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        Command::new("reg")
            .args(["query", AUTOSTART_KEY, "/v", AUTOSTART_VALUE])
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn set_autostart(enabled: bool) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        let output = if enabled {
            let exe = std::env::current_exe()?;
            let data = format!("\"{}\"", exe.display());
            Command::new("reg")
                .args([
                    "add",
                    AUTOSTART_KEY,
                    "/v",
                    AUTOSTART_VALUE,
                    "/t",
                    "REG_SZ",
                    "/d",
                    &data,
                    "/f",
                ])
                .output()?
        } else {
            let output = Command::new("reg")
                .args(["delete", AUTOSTART_KEY, "/v", AUTOSTART_VALUE, "/f"])
                .output()?;
            if !output.status.success() && !autostart_enabled() {
                return Ok(());
            }
            output
        };
        anyhow::ensure!(
            output.status.success(),
            "Не удалось изменить автозапуск Windows"
        );
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        anyhow::bail!("Автозапуск доступен только в Windows")
    }
}

fn open_notepad(path: &Path) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if !path.exists() {
            std::fs::write(path, b"")?;
        }
        Command::new("notepad.exe").arg(path).spawn()?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        anyhow::bail!("Блокнот доступен только в Windows")
    }
}
#[derive(Default)]
pub struct SettingsWindow {
    handle: Option<AnyWindowHandle>,
    opening: bool,
}
impl Global for SettingsWindow {}
pub fn open(cx: &mut App) {
    if let Some(h) = cx.global::<SettingsWindow>().handle
        && h.update(cx, |_, w, _| w.activate_window()).is_ok()
    {
        return;
    }
    if cx.global::<SettingsWindow>().opening {
        return;
    }
    cx.global_mut::<SettingsWindow>().opening = true;
    let bounds = Bounds::centered(None, size(px(488.), px(640.)), cx);
    let task = open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(488.), px(420.))),
            titlebar: None,
            is_resizable: true,
            show: false,
            focus: false,
            ..Default::default()
        },
        cx,
        |w, cx| cx.new(|cx| SettingsView::new(w, cx)),
    );
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| {
            let s = cx.global_mut::<SettingsWindow>();
            s.opening = false;
            if let Ok((h, _)) = result {
                s.handle = Some(h);
                let _ = h.update(cx, |_, w, _| w.activate_window());
            }
        });
    })
    .detach();
}
struct SettingsView {
    draft: Preferences,
    original: Preferences,
    notice: Option<String>,
    autostart: bool,
    update: UpdateState,
}

#[derive(Default)]
enum UpdateState {
    #[default]
    Idle,
    Checking,
    Available(Update),
    Downloading(Update),
    Installing(Update),
    Ready(PathBuf, Update),
    UpToDate,
    Error(String),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Replace,
    Preview,
    Copy,
}
impl Mode {
    fn of(p: Preferences) -> Self {
        if p.copy_only {
            Self::Copy
        } else if p.preview_changes {
            Self::Preview
        } else {
            Self::Replace
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Replace => "Заменить сразу",
            Self::Preview => "Показывать результат",
            Self::Copy => "Только копировать",
        }
    }
    fn apply(self, p: &mut Preferences) {
        match self {
            Self::Replace => {
                p.copy_only = false;
                p.preview_changes = false;
            }
            Self::Preview => {
                p.copy_only = false;
                p.preview_changes = true;
            }
            Self::Copy => {
                p.copy_only = true;
                p.preview_changes = false;
            }
        }
    }
}
#[derive(Clone, Copy)]
enum Toggle {
    DirectKeys,
    StartupNotice,
    StartHidden,
    Autostart,
}
/// Choices are small, closed sets. The menu exposes only the current value at rest;
/// checked choices and arrow-key navigation are provided by the native GPUI menu.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Hotkey(Shortcut),
    Look(Appearance),
    Language(Target),
    Mode(Mode),
    AutoCheck(bool),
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
            Self::Mode(m) => m.label(),
            Self::AutoCheck(true) => "Проверять автоматически",
            Self::AutoCheck(false) => "Только вручную",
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
            Self::Mode(_) => [Mode::Replace, Mode::Preview, Mode::Copy]
                .map(Self::Mode)
                .to_vec(),
            Self::AutoCheck(_) => vec![Self::AutoCheck(true), Self::AutoCheck(false)],
        }
    }
    fn apply(self, p: &mut Preferences) {
        match self {
            Self::Hotkey(s) => p.shortcut = s,
            Self::Look(a) => p.appearance = a,
            Self::Language(t) => p.target = t,
            Self::Mode(m) => m.apply(p),
            Self::AutoCheck(v) => p.auto_check_updates = v,
        }
    }
}
impl SettingsView {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let _ = crate::platform::disable_transitions(w);
        w.set_window_title("Настройки · CommaDock");
        let p = *cx.global::<Preferences>();
        crate::preferences::apply(p, w, cx);
        Self {
            draft: p,
            original: p,
            notice: None,
            autostart: autostart_enabled(),
            update: UpdateState::Idle,
        }
    }

    fn toggle_row(
        &self,
        id: &'static str,
        title: &'static str,
        sub: &'static str,
        checked: bool,
        toggle: Toggle,
        cx: &mut Context<Self>,
    ) -> Div {
        let switch = Switch::new(id)
            .small()
            .checked(checked)
            .accessibility_label(title)
            .on_change(cx.listener(move |this, value, _, cx| {
                match toggle {
                    Toggle::DirectKeys => this.draft.direct_keys = *value,
                    Toggle::StartupNotice => this.draft.startup_notice = *value,
                    Toggle::StartHidden => this.draft.start_hidden = *value,
                    Toggle::Autostart => {
                        this.notice = Some(match set_autostart(*value) {
                            Ok(()) => {
                                this.autostart = *value;
                                if *value {
                                    "Автозапуск включён"
                                } else {
                                    "Автозапуск выключен"
                                }
                                .into()
                            }
                            Err(e) => {
                                this.autostart = autostart_enabled();
                                format!("Автозапуск не изменён: {e:#}")
                            }
                        });
                        cx.notify();
                        return;
                    }
                }
                this.notice = None;
                cx.notify();
            }));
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
            .child(switch)
    }

    fn list_row(
        &self,
        id: &'static str,
        title: &'static str,
        sub: &'static str,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> Div {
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
            .child(
                Button::new(id)
                    .ghost()
                    .small()
                    .label("Открыть в Блокноте")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.notice = Some(match open_notepad(&path) {
                            Ok(()) => "Список открыт в Блокноте".into(),
                            Err(e) => format!("Не удалось открыть список: {e:#}"),
                        });
                        cx.notify();
                    })),
            )
    }

    fn check_now(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.update,
            UpdateState::Checking | UpdateState::Downloading(_) | UpdateState::Installing(_)
        ) {
            return;
        }
        self.update = UpdateState::Checking;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let job = cx.background_executor().spawn(async {
                update::check(update::Version::current()).map_err(|e| format!("{e:#}"))
            });
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.update = match result {
                    Ok(Some(u)) => UpdateState::Available(u),
                    Ok(None) => UpdateState::UpToDate,
                    Err(e) => UpdateState::Error(e),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn download_now(&mut self, target: Update, cx: &mut Context<Self>) {
        if matches!(
            self.update,
            UpdateState::Downloading(_) | UpdateState::Installing(_)
        ) {
            return;
        }
        let pending = target.clone();
        self.update = UpdateState::Downloading(target.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let job = cx.background_executor().spawn(async move {
                update::download(&target, &update::updates_dir()).map_err(|e| format!("{e:#}"))
            });
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.update = match result {
                    Ok(path) => UpdateState::Ready(path, pending),
                    Err(e) => UpdateState::Error(e),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn install_now(&mut self, path: &Path, target: &Update, cx: &mut Context<Self>) {
        if matches!(self.update, UpdateState::Installing(_)) {
            return;
        }
        if update::installed_dir().is_none() {
            self.update = UpdateState::Error(
                "Автоустановка только для установленной копии: откройте страницу релиза".into(),
            );
            cx.notify();
            return;
        }
        let (path, target) = (path.to_owned(), target.clone());
        self.update = UpdateState::Installing(target.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let job = cx.background_executor().spawn(async move {
                update::launch_installer(&path, &target).map_err(|e| format!("{e:#}"))
            });
            match job.await {
                Ok(()) => {
                    cx.update(|cx| cx.quit());
                }
                Err(e) => {
                    let _ = this.update(cx, |this, cx| {
                        this.update = UpdateState::Error(e);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    fn update_section(&self, cx: &mut Context<Self>) -> Div {
        let current = update::Version::current();
        let (status, action): (String, Option<(&'static str, u8)>) = match &self.update {
            UpdateState::Idle => (
                format!("Установлена версия {current}"),
                Some(("Проверить", 0)),
            ),
            UpdateState::Checking => ("Проверяю обновления…".into(), None),
            UpdateState::UpToDate => (
                format!("Версия {current} — последняя"),
                Some(("Проверить снова", 0)),
            ),
            UpdateState::Available(u) => (
                format!("Доступна версия {} ({})", u.version, u.human_size()),
                Some(("Скачать", 1)),
            ),
            UpdateState::Downloading(u) => (
                format!("Загружаю {} ({})…", u.version, u.human_size()),
                None,
            ),
            UpdateState::Installing(u) => (
                format!("Проверяю и запускаю установщик {}…", u.version),
                None,
            ),
            UpdateState::Ready(_, u) => (
                format!("Версия {} загружена", u.version),
                Some((
                    if update::installed_dir().is_some() {
                        "Установить и перезапустить"
                    } else {
                        "Страница релиза"
                    },
                    if update::installed_dir().is_some() {
                        2
                    } else {
                        3
                    },
                )),
            ),
            UpdateState::Error(e) => (format!("Ошибка: {e}"), Some(("Повторить", 0))),
        };
        let available = match &self.update {
            UpdateState::Available(u) => Some(u.clone()),
            _ => None,
        };
        let ready: Option<(PathBuf, Update)> = match &self.update {
            UpdateState::Ready(p, u) => Some((p.clone(), u.clone())),
            _ => None,
        };
        let ready_for_click = ready.clone();
        let mut row = div()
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
                    .child(div().text_sm().child(status))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Источник: github.com/M1NATON/CommaDock"),
                    ),
            );
        if let Some((label, kind)) = action {
            let button = Button::new("update-action")
                .ghost()
                .small()
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| match kind {
                    0 => this.check_now(cx),
                    1 => {
                        if let Some(u) = available.clone() {
                            this.download_now(u, cx)
                        }
                    }
                    2 => {
                        if let Some((path, u)) = &ready_for_click {
                            let (path, u) = (path.clone(), u.clone());
                            this.install_now(&path, &u, cx)
                        }
                    }
                    _ => {
                        if let Some((_, target)) = &ready_for_click
                            && let Err(e) = update::open_url(&update::release_url(&target.version))
                        {
                            this.update = UpdateState::Error(format!("{e:#}"));
                            cx.notify();
                        }
                    }
                }));
            row = row.child(button);
        }
        row
    }
    fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.draft.save() {
            Ok(()) => {
                let changed = self.draft.shortcut != self.original.shortcut
                    || self.draft.direct_keys != self.original.direct_keys;
                cx.set_global(self.draft);
                crate::preferences::apply(self.draft, w, cx);
                self.original = self.draft;
                self.notice = Some(
                    if changed {
                        "Настройки клавиш применятся после перезапуска"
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
                    .id("settings-content")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .w_full()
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
                                Choice::Mode(Mode::of(self.draft)),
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
                            .child(self.toggle_row(
                                "direct-keys",
                                "Прямые клавиши",
                                "Alt+Shift+1/2/3 — сразу выполнить действие",
                                self.draft.direct_keys,
                                Toggle::DirectKeys,
                                cx,
                            ))
                            .child(self.row(
                                "appearance",
                                "Тема",
                                "Для панели и настроек",
                                Choice::Look(self.draft.appearance),
                                cx,
                            ))
                            .child(self.toggle_row(
                                "startup-notice",
                                "Уведомление при запуске",
                                "Подсказка о горячей клавише в трее",
                                self.draft.startup_notice,
                                Toggle::StartupNotice,
                                cx,
                            ))
                            .child(self.toggle_row(
                                "start-hidden",
                                "Запускать свёрнутым в трей",
                                "Не открывать настройки при запуске",
                                self.draft.start_hidden,
                                Toggle::StartHidden,
                                cx,
                            ))
                            .child(self.toggle_row(
                                "autostart",
                                "Запускать вместе с Windows",
                                "Добавить текущую копию в автозапуск",
                                self.autostart,
                                Toggle::Autostart,
                                cx,
                            ))
                            .child(div().h_3())
                            .child(Self::group("Словарь и исключения", cx))
                            .child(self.list_row(
                                "word-exceptions",
                                "Свой словарь",
                                "По одному слову в строке · не исправлять",
                                crate::preferences::word_exceptions_path(),
                                cx,
                            ))
                            .child(self.list_row(
                                "excluded-apps",
                                "Исключения приложений",
                                "По одному имени .exe в строке · не обрабатывать",
                                crate::preferences::excluded_apps_path(),
                                cx,
                            ))
                            .child(div().h_3())
                            .child(Self::group("Обновления", cx))
                            .child(self.row(
                                "auto-update",
                                "Проверка обновлений",
                                "GitHub Releases · при запуске",
                                Choice::AutoCheck(self.draft.auto_check_updates),
                                cx,
                            ))
                            .child(self.update_section(cx)),
                    ),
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
#[cfg(test)]
mod tests {
    use super::{Mode, Preferences};
    #[test]
    fn three_modes_map_to_preferences() {
        let mut p = Preferences::default();
        assert_eq!(Mode::of(p), Mode::Replace);
        Mode::Preview.apply(&mut p);
        assert!(p.preview_changes && !p.copy_only);
        assert_eq!(Mode::of(p), Mode::Preview);
        Mode::Copy.apply(&mut p);
        assert!(p.copy_only && !p.preview_changes);
        assert_eq!(Mode::of(p), Mode::Copy);
        Mode::Replace.apply(&mut p);
        assert!(!p.copy_only && !p.preview_changes);
        assert_eq!(Mode::of(p), Mode::Replace);
    }
}
