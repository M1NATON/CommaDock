//! Offline text operations, deliberately independent of the UI.
use anyhow::{Context, Result, bail, ensure};
use ort::{session::Session, value::Tensor};
use std::path::Path;
use tokenizers::Tokenizer;

pub const MAX_INPUT: usize = 32_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    RuEn,
    EnRu,
}
impl Direction {
    pub fn from_text(s: &str) -> Self {
        let ru = s
            .chars()
            .filter(|c| matches!(c, '\u{0400}'..='\u{052f}'))
            .count();
        let en = s.chars().filter(char::is_ascii_alphabetic).count();
        if ru >= en { Self::RuEn } else { Self::EnRu }
    }
}

/// Native Rust inference using only explicitly provided local Firefox model files.
/// The application has no networking feature activated.
pub struct Translator(fxtranslate::engine::Engine);
impl Translator {
    pub fn load(root: &Path, direction: Direction) -> Result<Self> {
        let dir = root.join(match direction {
            Direction::RuEn => "ru-en",
            Direction::EnRu => "en-ru",
        });
        let model = dir.join("model.bin");
        let src = dir.join("src.spm");
        let trg = dir.join("trg.spm");
        let trg = if trg.is_file() { trg } else { src.clone() };
        ensure!(
            model.is_file() && src.is_file(),
            "Локальная модель перевода не установлена"
        );
        Ok(Self(
            fxtranslate::engine::Engine::load_mmapped(&model, &src, &trg)
                .map_err(anyhow::Error::msg)?,
        ))
    }
    pub fn translate(&self, text: &str) -> Result<String> {
        ensure!(
            !text.trim().is_empty() && text.len() <= MAX_INPUT,
            "Недопустимый размер текста"
        );
        let result = self.0.translate_long(text);
        ensure!(!result.trim().is_empty(), "Модель вернула пустой результат");
        Ok(result)
    }
}

pub struct Punctuator {
    model: Session,
    tokenizer: Tokenizer,
}
impl Punctuator {
    pub fn load(dir: &Path) -> Result<Self> {
        let tokenizer = Tokenizer::from_file(dir.join("tokenizer.json"))
            .map_err(|e| anyhow::anyhow!("Tokenizer: {e}"))?;
        let model = Session::builder()?
            .with_intra_threads(2)?
            .commit_from_file(dir.join("rupunct_small_int8.onnx"))?;
        Ok(Self { model, tokenizer })
    }
    /// Adds punctuation/case without deleting existing punctuation or normalizing whitespace.
    /// It is intentionally conservative about non-prose, existing names, and long chunks.
    pub fn restore(&mut self, text: &str) -> Result<String> {
        ensure!(text.len() <= MAX_INPUT, "Слишком большой фрагмент");
        let mut result = String::with_capacity(text.len() + text.len() / 8);
        for line in text.split_inclusive('\n') {
            if line.contains("http://")
                || line.contains("https://")
                || line.contains('`')
                || line.contains("@")
                || line.contains("::")
            {
                result.push_str(line);
                continue;
            }
            let spans = word_spans(line);
            if spans.is_empty() {
                result.push_str(line);
                continue;
            }
            // Refuse rather than silently truncate or restart a sentence in the middle.
            if spans.len() > 200 {
                bail!("Длинная строка: раздели её на абзацы до 200 слов");
            }
            let words: Vec<String> = spans
                .iter()
                .map(|(a, b)| line[*a..*b].to_lowercase())
                .collect();
            let encoded = self
                .tokenizer
                .encode(words, true)
                .map_err(|e| anyhow::anyhow!("Tokenizer: {e}"))?;
            let n = encoded.len();
            ensure!(n <= 512, "Слишком длинная строка для модели пунктуации");
            let ids = Tensor::from_array((
                [1, n],
                encoded
                    .get_ids()
                    .iter()
                    .map(|v| *v as i64)
                    .collect::<Vec<_>>(),
            ))?;
            let mask = Tensor::from_array((
                [1, n],
                encoded
                    .get_attention_mask()
                    .iter()
                    .map(|v| *v as i64)
                    .collect::<Vec<_>>(),
            ))?;
            let types = Tensor::from_array((
                [1, n],
                encoded
                    .get_type_ids()
                    .iter()
                    .map(|v| *v as i64)
                    .collect::<Vec<_>>(),
            ))?;
            let outputs = self.model.run(
                ort::inputs!["input_ids"=>ids,"attention_mask"=>mask,"token_type_ids"=>types],
            )?;
            let (shape, scores) = outputs["logits"].try_extract_tensor::<f32>()?;
            ensure!(
                shape.len() == 3 && shape[2] == 33 && scores.len() == n * 33,
                "Неожиданный формат модели"
            );
            let mut labels = vec![None; spans.len()];
            for (i, w) in encoded.get_word_ids().iter().enumerate() {
                if let Some(w) = w.and_then(|w| usize::try_from(w).ok()) {
                    if w < labels.len() && labels[w].is_none() {
                        labels[w] = scores[i * 33..(i + 1) * 33]
                            .iter()
                            .enumerate()
                            .max_by(|a, b| a.1.total_cmp(b.1))
                            .map(|(j, _)| j);
                    }
                }
            }
            let mut offset = 0;
            for (i, (a, b)) in spans.iter().copied().enumerate() {
                result.push_str(&line[offset..a]);
                let word = &line[a..b];
                let next = spans.get(i + 1).map(|p| p.0).unwrap_or(line.len());
                let after = &line[b..next];
                let label = labels[i].unwrap_or(31);
                result.push_str(&restore_case(word, label % 3));
                if !after.chars().any(|c| {
                    matches!(
                        c,
                        '.' | ','
                            | '!'
                            | '?'
                            | ':'
                            | ';'
                            | '-'
                            | '—'
                            | '–'
                            | '…'
                            | '/'
                            | '\\'
                            | '('
                            | ')'
                            | '['
                            | ']'
                            | '«'
                            | '»'
                            | '"'
                    )
                }) {
                    // Hyphen/dash require word-aware spacing; preview rather than forcing join.
                    let punctuation = match label / 3 {
                        0 => ".",
                        1 => ",",
                        2 => "?",
                        3 => " —",
                        4 => "!",
                        5 => ":",
                        6 => ";",
                        7 => "-",
                        8 => "?!",
                        9 => "…",
                        _ => "",
                    };
                    if punctuation != "-" {
                        result.push_str(punctuation);
                    }
                }
                offset = b;
            }
            result.push_str(&line[offset..]);
        }
        Ok(result)
    }
}
fn word_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        if c.is_alphanumeric() {
            start.get_or_insert(i);
        } else if let Some(a) = start.take() {
            spans.push((a, i));
        }
    }
    if let Some(a) = start {
        spans.push((a, text.len()));
    }
    spans
}
fn restore_case(word: &str, mode: usize) -> String {
    // Never downcase existing acronyms/names, change only all-lowercase tokens.
    if mode != 0 || word.chars().any(char::is_uppercase) {
        return word.to_owned();
    }
    let mut iter = word.chars();
    let Some(first) = iter.next() else {
        return String::new();
    };
    first.to_uppercase().chain(iter).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direction() {
        assert_eq!(Direction::from_text("Привет World"), Direction::RuEn);
        assert_eq!(Direction::from_text("Hello, how are you?"), Direction::EnRu);
    }
    #[test]
    fn spans_are_utf8_safe() {
        assert_eq!(word_spans("Ёж, кот!"), vec![(0, 4), (6, 12)]);
    }
    #[test]
    fn existing_case() {
        assert_eq!(restore_case("Кроно", 1), "Кроно");
        assert_eq!(restore_case("NASA", 0), "NASA");
        assert_eq!(restore_case("ёж", 0), "Ёж");
    }
    #[test]
    fn model_local() {
        let Ok(dir) = std::env::var("PROOFLET_PUNCT_MODEL") else {
            return;
        };
        let mut p = Punctuator::load(Path::new(&dir)).unwrap();
        let out = p.restore("привет как дела").unwrap();
        eprintln!("{out}");
        assert!(out.contains('!') || out.contains('?') || out.contains('.') || out.contains(','));
        assert_eq!(
            p.restore("https://example.com/a\n").unwrap(),
            "https://example.com/a\n"
        );
    }
}

/// English Edge-Punct-Casing (Apache-2.0) with the documented 200-token
/// CNN-BiLSTM inputs. Uses the same local ONNX Runtime as Russian; no additional runtime.
/// Model reference: https://huggingface.co/frankyoujian/Edge-Punct-Casing
pub struct EnglishPunctuator {
    model: Session,
    unigram: tokenizers::models::unigram::Unigram,
}
impl EnglishPunctuator {
    pub fn load(dir: &Path) -> Result<Self> {
        let vocab = std::fs::read_to_string(dir.join("bpe.vocab"))?;
        let vocab = vocab
            .lines()
            .map(|line| {
                let (piece, score) = line
                    .rsplit_once('\t')
                    .ok_or_else(|| anyhow::anyhow!("Повреждён словарь EN"))?;
                Ok((piece.to_owned(), score.parse::<f64>()?))
            })
            .collect::<Result<Vec<_>>>()?;
        ensure!(
            vocab.get(0).map(|p| p.0.as_str()) == Some("<unk>")
                && vocab.get(1).map(|p| p.0.as_str()) == Some("<s>")
                && vocab.get(2).map(|p| p.0.as_str()) == Some("</s>"),
            "Неверный словарь EN"
        );
        let unigram = tokenizers::models::unigram::Unigram::from(vocab, Some(0), false)
            .map_err(|e| anyhow::anyhow!("Tokenizer EN: {e}"))?;
        let model = Session::builder()?
            .with_intra_threads(2)?
            .commit_from_file(dir.join("model.int8.onnx"))?;
        Ok(Self { model, unigram })
    }
    pub fn restore(&mut self, text: &str) -> Result<String> {
        use tokenizers::Model;
        ensure!(text.len() <= MAX_INPUT, "Слишком большой фрагмент");
        const MAX: usize = 200;
        let mut result = String::with_capacity(text.len() + text.len() / 8);
        for line in text.split_inclusive('\n') {
            if line.contains("http://")
                || line.contains("https://")
                || line.contains('`')
                || line.contains('@')
                || line.contains("::")
            {
                result.push_str(line);
                continue;
            }
            // English contractions and hyphenated words remain intact. Trim only
            // surrounding punctuation; keep every original byte in the final projection.
            let mut spans = Vec::new();
            let mut offset = 0;
            for token in line.split_whitespace() {
                let a = offset
                    + line[offset..]
                        .find(token)
                        .context("Не удалось определить позицию слова")?;
                offset = a + token.len();
                let first = token
                    .char_indices()
                    .find(|(_, c)| c.is_alphanumeric())
                    .map(|(i, _)| i);
                let last = token
                    .char_indices()
                    .rev()
                    .find(|(_, c)| c.is_alphanumeric())
                    .map(|(i, c)| i + c.len_utf8());
                if let (Some(a1), Some(b1)) = (first, last) {
                    spans.push((a + a1, a + b1));
                }
            }
            if spans.is_empty() {
                result.push_str(line);
                continue;
            }
            let mut ids = vec![1i32];
            let mut valids = vec![1i32];
            for (a, b) in spans.iter().copied() {
                let word = format!("▁{}", line[a..b].to_lowercase());
                let pieces = self
                    .unigram
                    .tokenize(&word)
                    .map_err(|e| anyhow::anyhow!("Tokenizer EN: {e}"))?;
                ensure!(
                    !pieces.is_empty() && ids.len() + pieces.len() < MAX,
                    "Длинная строка: раздели её на абзацы"
                );
                for (i, piece) in pieces.iter().enumerate() {
                    ids.push(piece.id as i32);
                    valids.push(if i == 0 { 1 } else { 0 });
                }
            }
            ids.push(2);
            valids.push(1);
            ids.resize(MAX, 0);
            valids.resize(MAX, 0);
            let labels = spans.len() + 2;
            let outputs = self.model.run(ort::inputs![
                Tensor::from_array(([1, MAX], ids))?,
                Tensor::from_array(([1, MAX], valids))?,
                Tensor::from_array(([1], vec![labels as i32]))?
            ])?;
            let (cs, case) = outputs[0].try_extract_tensor::<f32>()?;
            let (ps, punct) = outputs[1].try_extract_tensor::<f32>()?;
            ensure!(
                cs.len() == 2
                    && ps.len() == 2
                    && cs[1] == 4
                    && ps[1] == 4
                    && case.len() == spans.len() * 4
                    && punct.len() == case.len(),
                "Неожиданный формат модели EN"
            );
            let argmax = |values: &[f32]| {
                values
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            };
            offset = 0;
            for (i, (a, b)) in spans.iter().copied().enumerate() {
                result.push_str(&line[offset..a]);
                let word = &line[a..b];
                let next = spans.get(i + 1).map(|p| p.0).unwrap_or(line.len());
                let after = &line[b..next];
                let c = argmax(&case[i * 4..(i + 1) * 4]);
                let p = argmax(&punct[i * 4..(i + 1) * 4]);
                if word.chars().any(char::is_uppercase) {
                    result.push_str(word)
                } else if c == 1 {
                    result.push_str(&word.to_uppercase())
                } else if c == 2 {
                    result.push_str(&restore_case(word, 0))
                } else {
                    result.push_str(word)
                };
                if !after.chars().any(|c| {
                    matches!(
                        c,
                        '.' | ','
                            | '!'
                            | '?'
                            | ':'
                            | ';'
                            | '-'
                            | '—'
                            | '–'
                            | '…'
                            | '/'
                            | '\\'
                            | '('
                            | ')'
                            | '['
                            | ']'
                            | '«'
                            | '»'
                            | '"'
                    )
                }) {
                    result.push_str(match p {
                        1 => ",",
                        2 => ".",
                        3 => "?",
                        _ => "",
                    });
                }
                offset = b;
            }
            result.push_str(&line[offset..]);
        }
        Ok(result)
    }
}
