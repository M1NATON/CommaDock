use crate::{Operation, Target, platform};
use anyhow::{Result, ensure};
use prooflet_core::{Direction, EnglishPunctuator, Punctuator, Translator, protected_ranges};
use std::{path::PathBuf, sync::mpsc, time::Duration};

struct Request {
    op: Operation,
    text: String,
    target: Target,
    reply: async_channel::Sender<Result<String, String>>,
}

pub(super) struct Engine(mpsc::SyncSender<Request>);
impl Engine {
    pub fn new(root: PathBuf) -> Self {
        let (tx, rx) = mpsc::sync_channel::<Request>(1);
        std::thread::spawn(move || {
            let mut models = Models::default();
            loop {
                match rx.recv_timeout(Duration::from_secs(300)) {
                    Ok(req) => {
                        let result = models.transform(&root, req.op, &req.text, req.target);
                        let _ = req.reply.try_send(result.map_err(|e| e.to_string()));
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => models = Models::default(),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        Self(tx)
    }

    pub fn submit(
        &self,
        op: Operation,
        text: String,
        target: Target,
    ) -> async_channel::Receiver<Result<String, String>> {
        let (reply, rx) = async_channel::bounded(1);
        // Strip accepts only one operation at a time. A disconnected worker closes reply.
        let _ = self.0.try_send(Request {
            op,
            text,
            target,
            reply,
        });
        rx
    }
}

#[derive(Default)]
struct Models {
    ru: Option<Punctuator>,
    en: Option<EnglishPunctuator>,
    ru_en: Option<Translator>,
    en_ru: Option<Translator>,
}

fn cached<T>(slot: &mut Option<T>, load: impl FnOnce() -> Result<T>) -> Result<&mut T> {
    if let Some(value) = slot {
        return Ok(value);
    }
    Ok(slot.insert(load()?))
}

impl Models {
    fn transform(
        &mut self,
        root: &std::path::Path,
        op: Operation,
        text: &str,
        target: Target,
    ) -> Result<String> {
        ensure!(
            !text.trim().is_empty() && text.len() <= prooflet_core::MAX_INPUT,
            "Нет подходящего выделения"
        );
        if let Operation::Tool(tool) = op {
            return Ok(tool.apply(text));
        }
        let mut output = String::with_capacity(text.len());
        for paragraph in prooflet_core::paragraphs(text) {
            let body = paragraph.trim_end_matches(['\r', '\n']);
            if !body.chars().any(char::is_alphabetic) {
                output.push_str(paragraph);
                continue;
            }
            if op == Operation::Translate {
                for_plain(body, &mut output, |plain, out| {
                    let trimmed = plain.trim();
                    if !trimmed.chars().any(char::is_alphabetic) {
                        out.push_str(plain);
                        return Ok(());
                    }
                    let dir = Direction::from_text(trimmed);
                    if matches!(
                        (target, dir),
                        (Target::Russian, Direction::RuEn) | (Target::English, Direction::EnRu)
                    ) {
                        out.push_str(plain);
                    } else {
                        let slot = match dir {
                            Direction::RuEn => &mut self.ru_en,
                            Direction::EnRu => &mut self.en_ru,
                        };
                        let model =
                            cached(slot, || Translator::load(&root.join("translation"), dir))?;
                        let start = plain.len() - plain.trim_start().len();
                        out.push_str(&plain[..start]);
                        out.push_str(&model.translate(trimmed)?);
                        out.push_str(&plain[start + trimmed.len()..]);
                    }
                    Ok(())
                })?;
            } else {
                let corrected;
                let source = if op == Operation::Correct {
                    corrected = platform::spelling(body)?;
                    corrected.as_str()
                } else {
                    body
                };
                let result = match Direction::from_text(body) {
                    Direction::RuEn => {
                        cached(&mut self.ru, || Punctuator::load(&root.join("rupunct")))?
                            .restore(source)?
                    }
                    Direction::EnRu => cached(&mut self.en, || {
                        EnglishPunctuator::load(&root.join("enpunct"))
                    })?
                    .restore(source)?,
                };
                ensure!(
                    prooflet_core::punctuation_preserves_words(source, &result),
                    "Пунктуация не должна менять слова"
                );
                output.push_str(&result);
            }
            output.push_str(&paragraph[body.len()..]);
        }
        Ok(output)
    }
}

fn for_plain(
    text: &str,
    out: &mut String,
    mut transform: impl FnMut(&str, &mut String) -> Result<()>,
) -> Result<()> {
    let mut start = 0;
    for range in protected_ranges(text) {
        if start < range.start {
            transform(&text[start..range.start], out)?;
        }
        out.push_str(&text[range.clone()]);
        start = range.end;
    }
    if start < text.len() {
        transform(&text[start..], out)?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tool {
    Upper,
    Lower,
    Layout,
    Spaces,
    Typography,
}
impl Tool {
    pub const ALL: [Self; 5] = [
        Self::Upper,
        Self::Lower,
        Self::Layout,
        Self::Spaces,
        Self::Typography,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Upper => "В ВЕРХНИЙ РЕГИСТР",
            Self::Lower => "В нижний регистр",
            Self::Layout => "Сменить раскладку RU ↔ EN",
            Self::Spaces => "Убрать лишние пробелы",
            Self::Typography => "Типографика",
        }
    }
    fn apply(self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for_plain(text, &mut out, |plain, out| {
            match self {
                Self::Upper => out.push_str(&plain.to_uppercase()),
                Self::Lower => out.push_str(&plain.to_lowercase()),
                Self::Layout => {
                    let ru = Direction::from_text(plain) == Direction::RuEn;
                    out.extend(plain.chars().map(|c| swap_key(c, ru)));
                }
                Self::Spaces => {
                    let mut space = false;
                    for c in plain.chars() {
                        if c != ' ' || !space {
                            out.push(c);
                        }
                        space = c == ' ';
                    }
                }
                Self::Typography => out.push_str(
                    &plain
                        .replace("...", "…")
                        .replace(" -- ", " — ")
                        .replace(" - ", " — "),
                ),
            }
            Ok(())
        })
        .expect("text tools are infallible");
        out
    }
}
fn swap_key(c: char, ru: bool) -> char {
    const EN: &str = "`qwertyuiop[]asdfghjkl;'zxcvbnm,./~QWERTYUIOP{}ASDFGHJKL:\"ZXCVBNM<>?";
    const RU: &str = "ёйцукенгшщзхъфывапролджэячсмитьбю.ЁЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭЯЧСМИТЬБЮ,";
    let (from, to) = if ru { (RU, EN) } else { (EN, RU) };
    from.chars()
        .zip(to.chars())
        .find_map(|(a, b)| (a == c).then_some(b))
        .unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tools_preserve_technical_text_and_line_breaks() {
        assert_eq!(Tool::Layout.apply("Ghbdtn rfr ltkf"), "Привет как дела");
        assert_eq!(Tool::Layout.apply("Руддщ"), "Hello");
        assert_eq!(Tool::Layout.apply("Руддщ, ыщт."), "Hello? son/");
        assert_eq!(
            Tool::Upper.apply("тест `abc` a@b.com"),
            "ТЕСТ `abc` a@b.com"
        );
        assert_eq!(
            Tool::Lower.apply("ABC https://X.com/ABC"),
            "abc https://X.com/ABC"
        );
        assert_eq!(Tool::Spaces.apply("а   б\r\n\tв"), "а б\r\n\tв");
        assert_eq!(Tool::Typography.apply("Да - нет... 1-2"), "Да — нет… 1-2");
    }
    #[test]
    fn failed_load_can_retry_then_reuses_model() {
        let mut slot = None;
        assert!(cached(&mut slot, || anyhow::bail!("missing")).is_err());
        assert_eq!(*cached(&mut slot, || Ok(42)).unwrap(), 42);
        assert_eq!(*cached(&mut slot, || panic!("second load")).unwrap(), 42);
    }
    #[test]
    fn mixed_lines_and_protected_translation() {
        let mut m = Models::default();
        let root = std::path::Path::new(".");
        let input = "Hello\r\n\n`код`  https://example.com";
        assert_eq!(
            m.transform(root, Operation::Translate, input, Target::English)
                .unwrap(),
            input
        );
    }
    #[test]
    #[ignore = "requires local models and ONNX Runtime"]
    fn local_cache_timings() {
        let mut models = Models::default();
        for (op, text) in [
            (
                Operation::Punctuation,
                "привет как дела\r\nhello how are you today",
            ),
            (Operation::Translate, "Доброе утро!\nGood morning!"),
        ] {
            let mut previous = None;
            for phase in ["cold", "warm"] {
                let now = std::time::Instant::now();
                let result = models
                    .transform(&crate::models_dir(), op, text, Target::default())
                    .unwrap();
                let elapsed = now.elapsed();
                use windows::Win32::System::{
                    ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
                    Threading::GetCurrentProcess,
                };
                let mut counters = PROCESS_MEMORY_COUNTERS::default();
                unsafe {
                    GetProcessMemoryInfo(
                        GetCurrentProcess(),
                        &mut counters,
                        std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                    )
                    .unwrap();
                }
                println!(
                    "{} {phase}: {:?}, working set {} MiB",
                    op.id(),
                    elapsed,
                    counters.WorkingSetSize / 1_048_576
                );
                assert_eq!(result.lines().count(), 2);
                assert_ne!(result, text);
                if let Some(first) = previous {
                    assert_eq!(result, first);
                }
                previous = Some(result);
            }
        }
    }
}
