//! Native Windows access is explicit and limited to the hotkey target.
#[cfg(not(windows))]
use anyhow::{Result, bail};
#[cfg(windows)]
mod win {
    use anyhow::{Context, Result, ensure};
    use windows::{
        Win32::{
            Foundation::{CloseHandle, HGLOBAL, HWND, POINT, RECT, S_OK},
            Globalization::{
                CORRECTIVE_ACTION_GET_SUGGESTIONS, CORRECTIVE_ACTION_REPLACE, ISpellCheckerFactory,
                SpellCheckerFactory,
            },
            Graphics::Gdi::{
                GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
            },
            System::{
                Com::{
                    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                    CoTaskMemFree, CoUninitialize, SAFEARRAY,
                },
                DataExchange::{
                    CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
                },
                Memory::{GlobalLock, GlobalSize, GlobalUnlock},
                Ole::{
                    CF_UNICODETEXT, SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound,
                    SafeArrayGetUBound, SafeArrayUnaccessData,
                },
                Threading::{
                    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                    QueryFullProcessImageNameW,
                },
                Variant::{VT_BOOL, VariantClear},
            },
            UI::{
                Accessibility::{
                    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern,
                    IUIAutomationValuePattern, TreeScope_Children, UIA_DocumentControlTypeId,
                    UIA_EditControlTypeId, UIA_IsReadOnlyAttributeId, UIA_TextPatternId,
                    UIA_ValuePatternId,
                },
                Input::KeyboardAndMouse::{
                    GetAsyncKeyState, GetLastInputInfo, INPUT, INPUT_0, INPUT_KEYBOARD,
                    KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, LASTINPUTINFO, MOD_ALT,
                    MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, SendInput, UnregisterHotKey,
                    VIRTUAL_KEY, VK_CONTROL, VK_LEFT, VK_LWIN, VK_MENU, VK_RETURN, VK_RIGHT,
                    VK_RWIN, VK_SHIFT, VK_TAB, VK_V,
                },
                WindowsAndMessaging::{
                    GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowRect,
                    GetWindowThreadProcessId, IsIconic, MSG, SW_HIDE, SW_SHOW, SWP_NOACTIVATE,
                    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos,
                    ShowWindow, WM_HOTKEY,
                },
            },
        },
        core::{PCWSTR, PWSTR},
    };
    struct Com;
    impl Com {
        fn init() -> Result<Self> {
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            }
            Ok(Self)
        }
    }
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    #[cfg(test)]
    fn utf16_offset(text: &str, byte: usize) -> usize {
        text[..byte].encode_utf16().count()
    }
    fn protected_utf16(text: &str) -> Vec<(usize, usize)> {
        let (mut byte, mut units) = (0, 0);
        prooflet_core::protected_ranges(text)
            .into_iter()
            .map(|r| {
                let a = units + text[byte..r.start].encode_utf16().count();
                units = a + text[r.clone()].encode_utf16().count();
                byte = r.end;
                (a, units)
            })
            .collect()
    }
    fn is_protected_utf16(a: usize, b: usize, protected: &[(usize, usize)]) -> bool {
        protected.iter().any(|&(p, q)| a < q && p < b)
    }
    fn is_exception(word: &str, exceptions: &[String]) -> bool {
        let lower = word.to_lowercase();
        exceptions.iter().any(|e| e == &lower)
    }
    pub fn spelling(text: &str) -> Result<String> {
        ensure!(
            text.len() <= prooflet_core::MAX_INPUT && !text.contains('\0'),
            "Недопустимый размер текста"
        );
        let protected = protected_utf16(text);
        let exceptions: Vec<String> = crate::preferences::word_exceptions()
            .into_iter()
            .map(|w| w.trim().to_lowercase())
            .filter(|w| !w.is_empty())
            .collect();
        let _com = Com::init()?;
        let lang = match prooflet_core::Direction::from_text(text) {
            prooflet_core::Direction::RuEn => "ru-RU",
            _ => "en-US",
        };
        unsafe {
            let factory: ISpellCheckerFactory =
                CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)?;
            let tag = wide(lang);
            let checker = factory
                .CreateSpellChecker(PCWSTR(tag.as_ptr()))
                .context("Словарь Windows не установлен")?;
            let chars = wide(text);
            let errors = checker.Check(PCWSTR(chars.as_ptr()))?;
            let mut edits = Vec::new();
            // Offsets reported by Windows are UTF-16 code units, not UTF-8 bytes.
            loop {
                let mut e = None;
                if errors.Next(&mut e) != S_OK {
                    break;
                }
                let Some(e) = e else {
                    break;
                };
                let a = e.StartIndex()? as usize;
                let b = a.saturating_add(e.Length()? as usize);
                if a >= b || b >= chars.len() {
                    continue;
                }
                let word = String::from_utf16(&chars[a..b])?;
                if word.chars().any(|c| !c.is_alphabetic())
                    || is_protected_utf16(a, b, &protected)
                    || is_exception(&word, &exceptions)
                {
                    continue;
                }
                let action = e.CorrectiveAction()?;
                let mut ptr = PWSTR::null();
                if action == CORRECTIVE_ACTION_REPLACE {
                    ptr = e.Replacement()?;
                } else if action == CORRECTIVE_ACTION_GET_SUGGESTIONS {
                    let w = wide(&word);
                    let list = checker.Suggest(PCWSTR(w.as_ptr()))?;
                    let mut fetched = 0;
                    let mut values = [PWSTR::null()];
                    if list.Next(&mut values, Some(&mut fetched)) == S_OK && fetched == 1 {
                        ptr = values[0];
                    }
                }
                if !ptr.is_null() {
                    let answer = ptr.to_string();
                    CoTaskMemFree(Some(ptr.0.cast()));
                    let answer = answer?;
                    if answer != word && prooflet_core::safe_spelling_suggestion(&word, &answer) {
                        edits.push((a, b, answer.encode_utf16().collect::<Vec<_>>()));
                    }
                }
            }
            edits.sort_by_key(|e| e.0);
            let mut last = 0;
            for (a, b, _) in &edits {
                ensure!(*a >= last, "Пересекающиеся исправления");
                last = *b;
            }
            let mut output = chars[..chars.len() - 1].to_vec();
            for (a, b, t) in edits.into_iter().rev() {
                output.splice(a..b, t);
            }
            Ok(String::from_utf16(&output)?)
        }
    }
    #[derive(Clone, Debug)]
    pub(crate) struct Anchor {
        x: i32,
        bottom: i32,
        top: i32,
    }
    #[derive(Clone)]
    pub(crate) struct Capture {
        text: String,
        anchor: Anchor,
        hwnd: isize,
        pid: i32,
        field_id: Vec<i32>,
        editable: bool,
    }
    impl Capture {
        pub(crate) fn text(&self) -> &str {
            &self.text
        }
        pub(crate) fn editable(&self) -> bool {
            self.editable
        }
        pub(crate) fn anchor(&self) -> &Anchor {
            &self.anchor
        }
    }
    pub(crate) fn cursor_anchor() -> Anchor {
        unsafe {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            Anchor {
                x: p.x,
                bottom: p.y,
                top: p.y,
            }
        }
    }
    // UIA allocates these SAFEARRAYs; copy bounded numeric arrays before releasing them.
    unsafe fn array<T: Copy>(raw: *mut SAFEARRAY, limit: usize) -> Result<Vec<T>> {
        unsafe {
            ensure!(!raw.is_null(), "Пустое выделение");
            let answer = (|| -> Result<Vec<T>> {
                ensure!(
                    (*raw).cDims == 1 && (*raw).cbElements as usize == std::mem::size_of::<T>(),
                    "Неверный тип массива UIA"
                );
                let lo = SafeArrayGetLBound(raw, 1)?;
                let hi = SafeArrayGetUBound(raw, 1)?;
                let count = hi.saturating_sub(lo).saturating_add(1) as usize;
                ensure!(count <= limit, "Недопустимый размер выделения");
                if count == 0 {
                    return Ok(Vec::new());
                }
                let mut data = std::ptr::null_mut();
                SafeArrayAccessData(raw, &mut data)?;
                let v = if data.is_null() {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(data.cast::<T>(), count).to_vec()
                };
                SafeArrayUnaccessData(raw)?;
                Ok(v)
            })();
            let _ = SafeArrayDestroy(raw);
            answer
        }
    }
    /// Extract selection from one concrete element. Never read a password or
    /// another process, and do not infer editability from mere selection.
    unsafe fn capture_element(
        field: &IUIAutomationElement,
        hwnd: HWND,
        pid: i32,
    ) -> Result<Capture> {
        unsafe {
            ensure!(
                field.CurrentProcessId()? == pid,
                "Выделение в другом процессе"
            );
            ensure!(
                !field.CurrentIsPassword()?.as_bool(),
                "Поля паролей не поддерживаются"
            );
            let field_id = array::<i32>(field.GetRuntimeId()?, 128)?;
            ensure!(!field_id.is_empty(), "Не удалось установить identity поля");
            let pattern: IUIAutomationTextPattern = field
                .GetCurrentPatternAs(UIA_TextPatternId)
                .context("Приложение не предоставляет выделение")?;
            let selection = pattern.GetSelection()?;
            ensure!(selection.Length()? == 1, "Выдели один фрагмент");
            let range = selection.GetElement(0)?;
            let mut readonly_attr = None;
            let mut readonly_value = None;
            if let Ok(mut value) = range.GetAttributeValue(UIA_IsReadOnlyAttributeId) {
                let a = &*value.Anonymous.Anonymous;
                if a.vt == VT_BOOL {
                    readonly_attr = Some(a.Anonymous.boolVal.0 != 0);
                }
                let _ = VariantClear(&mut value);
            }
            if let Ok(v) =
                field.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                && let Ok(ro) = v.CurrentIsReadOnly()
            {
                readonly_value = Some(ro.as_bool());
            }
            let editable = !matches!(readonly_attr, Some(true))
                && !matches!(readonly_value, Some(true))
                && (matches!(readonly_attr, Some(false)) || matches!(readonly_value, Some(false)))
                && field.CurrentIsEnabled()?.as_bool();
            let text = range
                .GetText(prooflet_core::MAX_INPUT as i32 + 1)?
                .to_string();
            ensure!(
                !text.trim().is_empty() && text.len() <= prooflet_core::MAX_INPUT,
                "Нет выделенного текста или фрагмент слишком большой"
            );
            let mut anchor = cursor_anchor();
            if let Ok(raw) = range.GetBoundingRectangles()
                && let Ok(rects) = array::<f64>(raw, 4096)
            {
                for r in rects.as_chunks::<4>().0.iter().rev() {
                    if r.iter().all(|n| n.is_finite() && n.abs() < 100_000.0)
                        && r[2] > 0.0
                        && r[3] > 0.0
                    {
                        anchor = Anchor {
                            x: r[0].round() as i32,
                            top: r[1].round() as i32,
                            bottom: (r[1] + r[3]).round() as i32,
                        };
                        break;
                    }
                }
            }
            Ok(Capture {
                text,
                anchor,
                hwnd: hwnd.0 as isize,
                pid,
                field_id,
                editable,
            })
        }
    }

    /// Some providers (notably Qt) put keyboard focus on an outer Edit
    /// wrapper but expose TextPattern only on its inner Edit child.
    /// Search only the focused editable subtree, bounded to two levels and
    /// 32 elements, with an unambiguous single selected range. Never walk
    /// the whole window or examine sibling controls.
    unsafe fn child_selection(
        automation: &IUIAutomation,
        focus: &IUIAutomationElement,
        hwnd: HWND,
        pid: i32,
    ) -> Result<Capture> {
        unsafe {
            let kind = focus.CurrentControlType()?;
            ensure!(
                kind == UIA_EditControlTypeId || kind == UIA_DocumentControlTypeId,
                "Выдели текст в редактируемом поле"
            );
            let condition = automation.CreateTrueCondition()?;
            let mut frontier = vec![focus.clone()];
            let mut inspected = 0;
            let mut found = None;
            for _ in 0..2 {
                let mut next = Vec::new();
                for parent in frontier {
                    let children = parent.FindAll(TreeScope_Children, &condition)?;
                    let n = children.Length()?;
                    ensure!(
                        n >= 0 && inspected + n <= 32,
                        "Слишком сложная структура поля"
                    );
                    inspected += n;
                    for i in 0..n {
                        let child = children.GetElement(i)?;
                        // Closed on any unknown protection or identity.
                        if child.CurrentProcessId().ok() != Some(pid)
                            || child.CurrentIsPassword().ok().is_none_or(|v| v.as_bool())
                        {
                            continue;
                        }
                        let ty = child.CurrentControlType()?;
                        if (ty == UIA_EditControlTypeId || ty == UIA_DocumentControlTypeId)
                            && let Ok(capture) = capture_element(&child, hwnd, pid)
                        {
                            ensure!(found.is_none(), "Неоднозначное выделение");
                            found = Some(capture);
                        }
                        next.push(child);
                    }
                }
                frontier = next;
            }
            found.context("Приложение не предоставляет выделение в поле")
        }
    }

    fn process_name(pid: u32) -> Option<String> {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = CloseHandle(handle);
            ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
        }
    }
    // RichEdit counts a paragraph break as one UTF-16 unit, WM_GETTEXT returns CRLF.
    fn edit_slice(text: &[u16], start: u32, end: u32, rich: bool) -> Result<String> {
        let mut start = start as usize;
        let mut end = end as usize;
        if rich {
            let mut i = 0;
            while i < end && i + 1 < text.len() {
                if text[i] == 13 && text[i + 1] == 10 {
                    if i < start {
                        start += 1;
                    }
                    end += 1;
                }
                i += 1;
            }
        }
        let slice = text.get(start..end).context("Выделение изменилось")?;
        let value = String::from_utf16(slice)?;
        ensure!(
            !value.trim().is_empty() && value.len() <= prooflet_core::MAX_INPUT,
            "Нет текста или превышен лимит"
        );
        Ok(value)
    }

    unsafe fn edit_selection(
        field: &IUIAutomationElement,
        hwnd: HWND,
        pid: i32,
    ) -> Result<Capture> {
        use windows::Win32::{
            Foundation::{LPARAM, WPARAM},
            UI::WindowsAndMessaging::{
                ES_PASSWORD, ES_READONLY, GUITHREADINFO, GWL_STYLE, GetClassNameW,
                GetGUIThreadInfo, GetWindowLongW, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
                WM_GETTEXT, WM_GETTEXTLENGTH,
            },
        };
        const EM_GETSEL: u32 = 0xb0;
        const EM_GETPASSWORDCHAR: u32 = 0xd2;
        unsafe {
            let edit = field.CurrentNativeWindowHandle()?;
            let mut owner = 0;
            let thread = GetWindowThreadProcessId(edit, Some(&mut owner));
            ensure!(thread != 0 && owner == pid as u32, "Поле другого процесса");
            let mut info = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            GetGUIThreadInfo(thread, &mut info)?;
            ensure!(
                info.hwndFocus == edit && info.hwndActive == hwnd,
                "Поле не в фокусе"
            );
            let mut class = [0; 64];
            let n = GetClassNameW(edit, &mut class) as usize;
            let class = String::from_utf16(&class[..n])?.to_ascii_lowercase();
            let class = class
                .strip_prefix("windowsforms10.")
                .unwrap_or(&class)
                .split('.')
                .next()
                .unwrap_or_default();
            let rich = matches!(class, "richedit20w" | "richedit50w" | "richeditd2dpt");
            ensure!(rich || class == "edit", "Неподдерживаемое поле");
            let send = |msg, w, l| -> Result<usize> {
                let mut result = 0;
                ensure!(
                    SendMessageTimeoutW(
                        edit,
                        msg,
                        WPARAM(w),
                        LPARAM(l),
                        SMTO_ABORTIFHUNG,
                        150,
                        Some(&mut result)
                    )
                    .0 != 0,
                    "Поле не отвечает"
                );
                Ok(result)
            };
            let style = GetWindowLongW(edit, GWL_STYLE);
            ensure!(
                style != 0
                    && style & ES_PASSWORD == 0
                    && send(EM_GETPASSWORDCHAR, 0, 0)? == 0
                    && !field.CurrentIsPassword()?.as_bool(),
                "Защищённое поле"
            );
            let selection = || -> Result<(u32, u32)> {
                let (mut a, mut b) = (0u32, 0u32);
                send(EM_GETSEL, (&raw mut a) as usize, (&raw mut b) as isize)?;
                ensure!(
                    a < b && b - a <= prooflet_core::MAX_INPUT as u32,
                    "Нет выделения или превышен лимит"
                );
                Ok((a, b))
            };
            let (a, b) = selection()?;
            let len = send(WM_GETTEXTLENGTH, 0, 0)?;
            ensure!(len <= 1_048_576, "Документ слишком большой");
            let mut buf = vec![0u16; len + 1];
            let count = send(WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize)?;
            ensure!(
                count <= len && selection()? == (a, b),
                "Выделение изменилось"
            );
            let field_id = array::<i32>(field.GetRuntimeId()?, 128)?;
            ensure!(!field_id.is_empty(), "Не определено поле");
            Ok(Capture {
                text: edit_slice(&buf[..count], a, b, rich)?,
                anchor: cursor_anchor(),
                hwnd: hwnd.0 as isize,
                pid,
                field_id,
                editable: style & ES_READONLY == 0 && field.CurrentIsEnabled()?.as_bool(),
            })
        }
    }

    unsafe fn selected() -> Result<Capture> {
        unsafe {
            let hwnd = GetForegroundWindow();
            ensure!(!hwnd.0.is_null(), "Не найдено активное окно");
            // Exclusions are checked before any UI Automation read of the selection.
            let excluded = crate::preferences::excluded_apps()?;
            if !excluded.is_empty() {
                let mut fg_pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut fg_pid));
                let path =
                    process_name(fg_pid).context("Не удалось проверить исключения приложений")?;
                {
                    let name = std::path::Path::new(&path)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_lowercase())
                        .unwrap_or_default();
                    ensure!(
                        !excluded
                            .iter()
                            .any(|e| e.trim().eq_ignore_ascii_case(&name)),
                        "Приложение исключено из обработки"
                    );
                }
            }
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let focused = automation.GetFocusedElement()?;
            ensure!(
                !focused.CurrentIsPassword()?.as_bool(),
                "Поля паролей не поддерживаются"
            );
            let pid = focused.CurrentProcessId()?;
            ensure!(
                pid != std::process::id() as i32,
                "Выдели текст в другом приложении"
            );
            let mut hwnd_pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut hwnd_pid));
            ensure!(
                hwnd_pid == pid as u32,
                "Выделение не относится к активному окну"
            );
            let focus_id = array::<i32>(focused.GetRuntimeId()?, 128)?;
            let capture = match capture_element(&focused, hwnd, pid) {
                Ok(c) => c,
                Err(primary) => child_selection(&automation, &focused, hwnd, pid)
                    .or_else(|_| edit_selection(&focused, hwnd, pid))
                    .map_err(|_| primary)?,
            };
            // The provider may have switched focus while resolving the subtree.
            ensure!(GetForegroundWindow() == hwnd, "Активное окно изменилось");
            ensure!(
                !focus_id.is_empty()
                    && array::<i32>(automation.GetFocusedElement()?.GetRuntimeId()?, 128)?
                        == focus_id,
                "Активное поле изменилось"
            );
            Ok(capture)
        }
    }

    fn own_hwnd(window: &gpui_kit::Window) -> Result<HWND> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let raw = HasWindowHandle::window_handle(window)
            .map_err(|e| anyhow::anyhow!("HWND: {e:?}"))?
            .as_raw();
        let RawWindowHandle::Win32(raw) = raw else {
            anyhow::bail!("Не Win32 окно")
        };
        let hwnd = HWND(raw.hwnd.get() as *mut std::ffi::c_void);
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        ensure!(pid == std::process::id(), "Чужое окно");
        Ok(hwnd)
    }
    pub(crate) fn disable_transitions(window: &gpui_kit::Window) -> Result<()> {
        use windows::Win32::Graphics::Dwm::{
            DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute,
        };
        let disabled = 1i32;
        unsafe {
            DwmSetWindowAttribute(
                own_hwnd(window)?,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                (&raw const disabled).cast(),
                std::mem::size_of_val(&disabled) as u32,
            )?;
        }
        Ok(())
    }
    pub(crate) fn popup_id(window: &gpui_kit::Window) -> Result<isize> {
        Ok(own_hwnd(window)?.0 as isize)
    }
    fn position(work: RECT, rect: RECT, a: &Anchor) -> (i32, i32) {
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        let pad = 8;
        let x =
            a.x.clamp(work.left + pad, (work.right - w - pad).max(work.left + pad));
        let below = a.bottom + pad;
        let above = a.top - h - pad;
        let y = if below + h + pad <= work.bottom {
            below
        } else if above >= work.top + pad {
            above
        } else {
            below
        };
        (
            x,
            y.clamp(work.top + pad, (work.bottom - h - pad).max(work.top + pad)),
        )
    }
    pub(crate) fn show_popup(window: &gpui_kit::Window, anchor: &Anchor) -> Result<()> {
        unsafe {
            let hwnd = own_hwnd(window)?;
            let monitor = MonitorFromPoint(
                POINT {
                    x: anchor.x,
                    y: anchor.bottom,
                },
                MONITOR_DEFAULTTONEAREST,
            );
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            ensure!(
                GetMonitorInfoW(monitor, &mut info).as_bool(),
                "Не определён монитор"
            );
            for _ in 0..2 {
                let mut rect = RECT::default();
                GetWindowRect(hwnd, &mut rect)?;
                let (x, y) = position(info.rcWork, rect, anchor);
                SetWindowPos(
                    hwnd,
                    None,
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
                )?;
            }
            let _ = ShowWindow(hwnd, SW_SHOW);
            // A user-triggered hotkey is the only activation path; Windows may still deny foreground focus.
            let _ = SetForegroundWindow(hwnd);
            Ok(())
        }
    }
    pub(crate) fn hide_popup(window: &gpui_kit::Window) {
        if let Ok(hwnd) = own_hwnd(window) {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
    pub(crate) fn context_matches(capture: &Capture, popup: isize) -> bool {
        let foreground = unsafe { GetForegroundWindow() };
        foreground.0 as isize == popup || foreground.0 as isize == capture.hwnd
    }
    pub(crate) fn clipboard_sequence() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }
    /// Reads the current CF_UNICODETEXT clipboard and compares it exactly.
    pub(crate) fn clipboard_matches(expected: &str) -> bool {
        unsafe {
            let mut opened = false;
            for _ in 0..5 {
                if OpenClipboard(None).is_ok() {
                    opened = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            if !opened {
                return false;
            }
            let result = (|| -> Result<bool> {
                let handle = GetClipboardData(CF_UNICODETEXT.0 as u32)?;
                let global = HGLOBAL(handle.0);
                let size = GlobalSize(global);
                ensure!(
                    (2..=4 * 1024 * 1024).contains(&size),
                    "Неверный размер буфера"
                );
                let ptr = GlobalLock(global) as *const u16;
                ensure!(!ptr.is_null(), "Буфер обмена недоступен");
                let units = std::slice::from_raw_parts(ptr, size / 2);
                let matches = units
                    .iter()
                    .position(|&c| c == 0)
                    .is_some_and(|end| units[..end].iter().copied().eq(expected.encode_utf16()));
                let _ = GlobalUnlock(global);
                Ok(matches)
            })();
            let _ = CloseClipboard();
            result.unwrap_or(false)
        }
    }
    pub(crate) fn same_field(a: &Capture, b: &Capture) -> bool {
        a.hwnd == b.hwnd && a.pid == b.pid && a.field_id == b.field_id
    }
    /// User-triggered paste only, with foreground, process, runtime-id, selected
    /// text and clipboard sequence checked again before sending Ctrl+V.
    pub(crate) fn replace_selection(
        capture: &Capture,
        clipboard_seq: u32,
        popup: isize,
        expected: &str,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<()> {
        use std::sync::atomic::Ordering;
        let stopped = || cancelled.load(Ordering::Acquire);
        ensure!(!stopped(), "Замена отменена");
        let _com = Com::init()?;
        unsafe {
            let original = HWND(capture.hwnd as *mut std::ffi::c_void);
            ensure!(
                capture.editable,
                "Выделение не подтверждено как редактируемое"
            );
            let activating_keys = [
                VK_CONTROL,
                VK_MENU,
                VK_SHIFT,
                VK_LWIN,
                VK_RWIN,
                VK_RETURN,
                VK_TAB,
                VK_LEFT,
                VK_RIGHT,
                VIRTUAL_KEY(0x31),
                VIRTUAL_KEY(0x32),
                VIRTUAL_KEY(0x33),
            ];
            // With keyboard activation, especially Enter, never restore the
            // source while the triggering key is held: it could submit a chat.
            for _ in 0..15 {
                ensure!(!stopped(), "Замена отменена");
                ensure!(
                    context_matches(capture, popup),
                    "Фокус перешёл в другое приложение"
                );
                if activating_keys
                    .iter()
                    .all(|k| GetAsyncKeyState(k.0 as i32) >= 0)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            ensure!(!stopped(), "Замена отменена");
            ensure!(
                activating_keys
                    .iter()
                    .all(|k| GetAsyncKeyState(k.0 as i32) >= 0),
                "Отпусти клавиши; результат скопирован"
            );
            ensure!(
                context_matches(capture, popup),
                "Фокус перешёл в другое приложение"
            );
            let mut pid = 0;
            GetWindowThreadProcessId(original, Some(&mut pid));
            ensure!(pid == capture.pid as u32, "Исходное окно закрыто");
            ensure!(!IsIconic(original).as_bool(), "Исходное окно свёрнуто");
            let last_input = || -> Result<u32> {
                let mut info = LASTINPUTINFO {
                    cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
                    dwTime: 0,
                };
                ensure!(
                    GetLastInputInfo(&mut info).as_bool(),
                    "Не удалось проверить ввод"
                );
                Ok(info.dwTime)
            };
            let input_stamp = last_input()?;
            if GetForegroundWindow() != original {
                ensure!(
                    SetForegroundWindow(original).as_bool(),
                    "Не удалось вернуть фокус"
                );
                // Cross-thread activation may briefly transition through the desktop.
                // Never send input unless the exact target is foreground; do not
                // switch again. Any user activity during transition cancels paste.
                for _ in 0..15 {
                    ensure!(!stopped(), "Замена отменена");
                    ensure!(
                        last_input()? == input_stamp,
                        "Пользователь изменил фокус или ввод"
                    );
                    if GetForegroundWindow() == original {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
            ensure!(
                GetForegroundWindow() == original,
                "Фокус изменился; вставь Ctrl+V вручную"
            );
            let mut verified = false;
            // UI Automation providers may briefly report a stale focused
            // element right after foreground activation. Bounded recheck only
            // while our exact source is foreground, never switch again.
            for attempt in 0..5 {
                ensure!(!stopped(), "Замена отменена");
                ensure!(
                    last_input()? == input_stamp,
                    "Ввод изменился; ничего не вставлено"
                );
                ensure!(
                    GetForegroundWindow() == original,
                    "Фокус изменился; ничего не вставлено"
                );
                ensure!(
                    GetClipboardSequenceNumber() == clipboard_seq,
                    "Буфер обмена изменился"
                );
                if let Ok(fresh) = selected()
                    && same_field(capture, &fresh)
                    && fresh.text == capture.text
                    && fresh.editable
                    && clipboard_matches(expected)
                {
                    verified = true;
                    break;
                }
                if attempt < 4 {
                    std::thread::sleep(std::time::Duration::from_millis(20))
                }
            }
            ensure!(
                verified,
                "Исходное выделение изменилось; ничего не вставлено"
            );
            ensure!(
                GetForegroundWindow() == original
                    && GetClipboardSequenceNumber() == clipboard_seq
                    && clipboard_matches(expected),
                "Фокус или буфер обмена изменился; ничего не вставлено"
            );
            ensure!(!stopped(), "Замена отменена");
            ensure!(
                activating_keys
                    .iter()
                    .all(|k| GetAsyncKeyState(k.0 as i32) >= 0),
                "Клавиши снова нажаты; ничего не вставлено"
            );
            let key = |vk, up| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: if up {
                            KEYEVENTF_KEYUP
                        } else {
                            KEYBD_EVENT_FLAGS(0)
                        },
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            };
            let mut checked = false;
            for attempt in 0..3 {
                ensure!(!stopped(), "Замена отменена");
                ensure!(GetForegroundWindow() == original, "Фокус изменился");
                ensure!(
                    last_input()? == input_stamp,
                    "Ввод изменился; ничего не вставлено"
                );
                ensure!(
                    GetClipboardSequenceNumber() == clipboard_seq && clipboard_matches(expected),
                    "Буфер обмена изменился; ничего не вставлено"
                );
                if let Ok(fresh) = selected()
                    && same_field(capture, &fresh)
                    && fresh.text == capture.text
                    && fresh.editable
                {
                    checked = true;
                    break;
                }
                if attempt < 2 {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
            ensure!(
                checked,
                "Исходное выделение изменилось; ничего не вставлено"
            );
            let sent = SendInput(
                &[
                    key(VK_CONTROL, false),
                    key(VK_V, false),
                    key(VK_V, true),
                    key(VK_CONTROL, true),
                ],
                std::mem::size_of::<INPUT>() as i32,
            );
            if sent != 4 && sent > 0 {
                let _ = SendInput(
                    &[key(VK_V, true), key(VK_CONTROL, true)],
                    std::mem::size_of::<INPUT>() as i32,
                );
            }
            ensure!(sent == 4, "Windows не приняла команду вставки");
            Ok(())
        }
    }
    pub enum Event {
        Capture(Result<Capture, String>),
        Direct(Result<Capture, String>, usize),
        LastResult,
        Original,
        Ready,
        OpenSettings,
        Exit,
        Error(String),
    }
    pub fn hotkeys(
        tx: async_channel::Sender<Event>,
        test: bool,
        prefs: crate::preferences::Preferences,
    ) {
        use crate::preferences::Shortcut;
        use windows::Win32::UI::{
            Input::KeyboardAndMouse::MOD_CONTROL,
            WindowsAndMessaging::{
                DispatchMessageW, TranslateMessage, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP,
            },
        };
        std::thread::spawn(move || {
            let _com = match Com::init() {
                Ok(v) => v,
                Err(e) => {
                    let _ = tx.send_blocking(Event::Error(e.to_string()));
                    return;
                }
            };
            unsafe {
                let shortcut = if test { Shortcut::AltQ } else { prefs.shortcut };
                let modifiers = match shortcut {
                    Shortcut::AltQ => MOD_ALT,
                    Shortcut::CtrlAltQ => MOD_CONTROL | MOD_ALT,
                    Shortcut::AltShiftQ => MOD_ALT | MOD_SHIFT,
                    Shortcut::CtrlShiftQ => MOD_CONTROL | MOD_SHIFT,
                } | MOD_NOREPEAT;
                let registered = match RegisterHotKey(None, 1, modifiers, b'Q' as u32) {
                    Ok(()) => true,
                    Err(e) => {
                        let _ = tx.send_blocking(Event::Error(format!(
                            "{} занята: {e}",
                            shortcut.label()
                        )));
                        false
                    }
                };
                let mut conflicts = Vec::new();
                let mut direct = [false; 3];
                if !test && prefs.direct_keys {
                    for (index, key) in (b'1'..=b'3').enumerate() {
                        match RegisterHotKey(
                            None,
                            (index + 2) as i32,
                            MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                            key as u32,
                        ) {
                            Ok(()) => direct[index] = true,
                            Err(e) => {
                                conflicts.push(format!("Alt+Shift+{} занята: {e}", index + 1));
                            }
                        }
                    }
                }
                let tray = if test {
                    None
                } else {
                    match crate::tray::Tray::create(shortcut) {
                        Ok(t) => {
                            eprintln!("CommaDock tray registered");
                            if registered {
                                let _ = tx.send_blocking(Event::Ready);
                            }
                            if !conflicts.is_empty() {
                                crate::tray::queue_notice(
                                    "Конфликт горячих клавиш",
                                    &conflicts.join("\n"),
                                );
                            }
                            Some(t)
                        }
                        Err(e) => {
                            let _ = tx.send_blocking(Event::Error(e.to_string()));
                            None
                        }
                    }
                };
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    match msg.message {
                        WM_HOTKEY if msg.wParam.0 == 1 && registered => {
                            if tx
                                .send_blocking(Event::Capture(
                                    selected().map_err(|e| e.to_string()),
                                ))
                                .is_err()
                            {
                                break;
                            }
                        }
                        WM_HOTKEY
                            if (2..=4).contains(&msg.wParam.0) && direct[msg.wParam.0 - 2] =>
                        {
                            let index = msg.wParam.0 - 2;
                            if tx
                                .send_blocking(Event::Direct(
                                    selected().map_err(|e| e.to_string()),
                                    index,
                                ))
                                .is_err()
                            {
                                break;
                            }
                        }
                        crate::tray::CALLBACK | crate::tray::FORWARD => {
                            if let Some(tray) = &tray {
                                match msg.lParam.0 as u32 {
                                    WM_LBUTTONDBLCLK | WM_LBUTTONUP => {
                                        let _ = tx.send_blocking(Event::OpenSettings);
                                    }
                                    WM_RBUTTONUP => match tray.menu() {
                                        Some(crate::tray::MenuCommand::Settings) => {
                                            let _ = tx.send_blocking(Event::OpenSettings);
                                        }
                                        Some(crate::tray::MenuCommand::LastResult) => {
                                            let _ = tx.send_blocking(Event::LastResult);
                                        }
                                        Some(crate::tray::MenuCommand::Original) => {
                                            let _ = tx.send_blocking(Event::Original);
                                        }
                                        Some(crate::tray::MenuCommand::CheckUpdate) => {
                                            // Network work never runs on the hotkey thread.
                                            std::thread::spawn(crate::update::manual_check);
                                        }
                                        Some(crate::tray::MenuCommand::Exit) => break,
                                        None => {}
                                    },
                                    _ => {}
                                }
                            }
                        }
                        crate::tray::OPEN_SETTINGS => {
                            let _ = tx.send_blocking(Event::OpenSettings);
                        }
                        crate::tray::NOTIFY => {
                            if let Some(tray) = &tray
                                && let Some((title, text)) = crate::tray::take_notice()
                            {
                                tray.notify(&title, &text);
                            }
                        }
                        crate::tray::EXIT => break,
                        crate::tray::RESTORE => {
                            if let Some(t) = &tray {
                                let _ = t.add();
                            }
                        }
                        _ => {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                }
                if registered {
                    let _ = UnregisterHotKey(None, 1);
                }
                for (index, active) in direct.into_iter().enumerate() {
                    if active {
                        let _ = UnregisterHotKey(None, (index + 2) as i32);
                    }
                }
                drop(tray);
                let _ = tx.send_blocking(Event::Exit);
            }
        });
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
            RECT {
                left: l,
                top: t,
                right: r,
                bottom: b,
            }
        }
        #[test]
        fn popup_below_selection() {
            assert_eq!(
                position(
                    rect(0, 0, 1920, 1080),
                    rect(0, 0, 456, 348),
                    &Anchor {
                        x: 180,
                        bottom: 112,
                        top: 85
                    }
                ),
                (180, 120)
            );
        }
        #[test]
        fn popup_flips_and_clamps() {
            assert_eq!(
                position(
                    rect(0, 0, 1920, 1080),
                    rect(0, 0, 456, 348),
                    &Anchor {
                        x: 1890,
                        bottom: 1060,
                        top: 1038
                    }
                ),
                (1456, 682)
            );
        }
        #[test]
        fn negative_monitor() {
            assert_eq!(
                position(
                    rect(-1280, 0, 0, 1000),
                    rect(0, 0, 456, 348),
                    &Anchor {
                        x: -20,
                        bottom: 100,
                        top: 80
                    }
                ),
                (-464, 108)
            );
        }
        #[test]
        fn edit_selection_uses_utf16_and_native_line_endings() {
            let text: Vec<_> = "А🚀\r\nБ\r\nВ".encode_utf16().collect();
            assert_eq!(edit_slice(&text, 4, 7, true).unwrap(), "Б\r\nВ");
            assert_eq!(edit_slice(&text, 5, 9, false).unwrap(), "Б\r\nВ");
            assert!(edit_slice(&text, 2, 3, false).is_err());
            assert!(edit_slice(&text, 0, 99, true).is_err());
            assert!(edit_slice(&text, 0, 0, false).is_err());
        }
        fn capture(hwnd: isize, pid: i32, field_id: Vec<i32>) -> Capture {
            Capture {
                text: "selected".into(),
                anchor: Anchor {
                    x: 0,
                    bottom: 0,
                    top: 0,
                },
                hwnd,
                pid,
                field_id,
                editable: true,
            }
        }
        #[test]
        fn same_field_requires_window_process_and_runtime_id() {
            let base = capture(10, 20, vec![7, 8]);
            assert!(same_field(&base, &capture(10, 20, vec![7, 8])));
            assert!(!same_field(&base, &capture(11, 20, vec![7, 8])));
            assert!(!same_field(&base, &capture(10, 21, vec![7, 8])));
            assert!(!same_field(&base, &capture(10, 20, vec![7, 9])));
            assert!(!same_field(&base, &capture(10, 20, vec![7])));
        }
        #[test]
        fn protected_ranges_use_utf16_code_units() {
            let text = "😀 https://x.test/a и `code()` конец";
            let ranges = prooflet_core::protected_ranges(text);
            assert!(!ranges.is_empty());
            let utf = protected_utf16(text);
            assert_eq!(utf.len(), ranges.len());
            for (r, &(a, b)) in ranges.iter().zip(&utf) {
                assert!(a < b);
                assert_eq!(utf16_offset(text, r.start), a);
                assert_eq!(utf16_offset(text, r.end), b);
                assert!(is_protected_utf16(a, b, &utf));
            }
            assert!(!is_protected_utf16(0, 2, &utf));
        }
        #[test]
        fn exceptions_match_whole_word_case_insensitively() {
            let exceptions = vec!["windows".to_string(), "ёлка".to_string()];
            assert!(is_exception("Windows", &exceptions));
            assert!(is_exception("WINDOWS", &exceptions));
            assert!(is_exception("ЁЛКА", &exceptions));
            assert!(!is_exception("Window", &exceptions));
            assert!(!is_exception("windows ", &exceptions));
        }
    }
}
#[cfg(windows)]
pub(crate) use win::{
    Capture, Event, clipboard_matches, clipboard_sequence, context_matches, cursor_anchor,
    disable_transitions, hide_popup, hotkeys, popup_id, replace_selection, same_field, show_popup,
    spelling,
};
#[cfg(not(windows))]
pub fn spelling(_: &str) -> Result<String> {
    bail!("Словарь доступен только на Windows")
}
#[cfg(not(windows))]
pub fn hotkeys(_: async_channel::Sender<Result<Capture, String>>) {}
