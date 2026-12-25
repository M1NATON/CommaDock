//! Offline text operations, deliberately independent of the UI.
use anyhow::{Context, Result, ensure};
use ort::{session::Session, value::Tensor};
use std::path::Path;
use tokenizers::Tokenizer;

mod text;
pub use text::{model_lines, paragraphs, protected_ranges};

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
    /// Technical spans are copied verbatim; plain text around them is restored.
    pub fn restore(&mut self, text: &str) -> Result<String> {
        ensure!(text.len() <= MAX_INPUT, "Слишком большой фрагмент");
        let mut result = String::with_capacity(text.len() + text.len() / 8);
        for line in paragraphs(text) {
            let chunks = model_lines(line)?;
            let mut state = RestoreState::line_start();
            for (i, chunk) in chunks.iter().enumerate() {
                let last_chunk = i + 1 == chunks.len();
                self.restore_ru_chunk(chunk, last_chunk, &mut state, &mut result)?;
            }
        }
        Ok(result)
    }

    fn restore_ru_chunk(
        &mut self,
        chunk: &str,
        last_chunk: bool,
        state: &mut RestoreState,
        out: &mut String,
    ) -> Result<()> {
        let ranges = protected_ranges(chunk);
        let mut start = 0;
        for range in ranges {
            self.restore_ru_segment(&chunk[start..range.start], false, state, out)?;
            out.push_str(&chunk[range.clone()]);
            state.sentence_start = false;
            start = range.end;
        }
        self.restore_ru_segment(&chunk[start..], last_chunk, state, out)
    }

    fn restore_ru_segment(
        &mut self,
        segment: &str,
        final_segment: bool,
        state: &mut RestoreState,
        out: &mut String,
    ) -> Result<()> {
        let spans = word_spans(segment);
        if spans.is_empty() {
            state.gap(segment);
            out.push_str(segment);
            return Ok(());
        }
        let leading = &segment[..spans[0].0];
        state.gap(leading);
        let predictions = self.predict_ru(segment, &spans)?;
        let mut offset = 0;
        for (i, (a, b)) in spans.iter().copied().enumerate() {
            out.push_str(&segment[offset..a]);
            let word = &segment[a..b];
            let next = spans.get(i + 1).map(|p| p.0).unwrap_or(segment.len());
            let after = &segment[b..next];
            let p = predictions[i];
            let title = state.sentence_start
                || (p.title >= 0.94 && !state.after_soft_boundary && !introductory_ru(word));
            out.push_str(&restore_case(word, if title { 0 } else { 1 }));
            state.question_cue |= question_cue_ru(word);
            let following_intro = spans
                .get(i + 1)
                .is_some_and(|&(x, y)| introductory_ru(&segment[x..y]));
            let existing = has_existing_punctuation(after);
            let last_word = i + 1 == spans.len();
            let terminal_allowed = final_segment && last_word;
            let acronym_next = spans.get(i + 1).is_some_and(|&(x, y)| {
                let w = &segment[x..y];
                w.chars().count() > 1 && w.chars().all(|c| c.is_uppercase())
            });
            let mut punct = if existing {
                10
            } else {
                conservative_ru_punctuation(
                    p,
                    terminal_allowed,
                    state.question_cue,
                    following_intro,
                )
            };
            // Never invent a sentence end in the middle of a phrase, before a
            // protected span, or at an artificial chunk boundary.
            if last_word && !terminal_allowed && matches!(punct, 0 | 2 | 4 | 8 | 9) {
                punct = 10;
            }
            if acronym_next && punct == 0 {
                punct = 10;
            }
            // A question cue inside a phrase is not a sentence end.
            if punct == 2 && !last_word && question_cue_ru(word) {
                punct = 10;
            }
            let mark = match punct {
                0 => ".",
                1 => ",",
                2 => "?",
                3 => " —",
                4 => "!",
                5 => ":",
                6 => ";",
                8 => "?!",
                9 => "…",
                _ => "",
            };
            out.push_str(mark);
            state.sentence_start =
                matches!(punct, 0 | 2 | 4 | 8 | 9) || has_sentence_boundary(after);
            state.after_soft_boundary = matches!(punct, 1 | 3 | 5 | 6)
                || after.chars().any(|c| matches!(c, ',' | '—' | ':' | ';'));
            if state.sentence_start {
                state.question_cue = false;
            }
            offset = b;
        }
        let trailing = &segment[offset..];
        state.gap(trailing);
        out.push_str(trailing);
        Ok(())
    }

    fn predict_ru(&mut self, segment: &str, spans: &[(usize, usize)]) -> Result<Vec<RuPrediction>> {
        let words: Vec<String> = spans
            .iter()
            .map(|(a, b)| segment[*a..*b].to_lowercase())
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
        let outputs = self
            .model
            .run(ort::inputs!["input_ids"=>ids,"attention_mask"=>mask,"token_type_ids"=>types])?;
        let (shape, scores) = outputs["logits"].try_extract_tensor::<f32>()?;
        ensure!(
            shape.len() == 3 && shape[2] == 33 && scores.len() == n * 33,
            "Неожиданный формат модели"
        );
        let mut predictions = vec![RuPrediction::none(); spans.len()];
        let mut seen = vec![false; spans.len()];
        for (i, w) in encoded.get_word_ids().iter().enumerate() {
            if let Some(w) = w.and_then(|w| usize::try_from(w).ok())
                && w < predictions.len()
                && !seen[w]
            {
                predictions[w] = RuPrediction::from_logits(&scores[i * 33..(i + 1) * 33]);
                seen[w] = true;
            }
        }
        ensure!(seen.iter().all(|v| *v), "Модель не вернула метку для слова");
        Ok(predictions)
    }
}
/// A spelling engine may propose arbitrary substitutions. Accept only a local
/// single-word typo fix in the same alphabet, never a rewrite or a split/join.
pub fn safe_spelling_suggestion(word: &str, suggestion: &str) -> bool {
    fn script(c: char) -> u8 {
        if c.is_ascii_alphabetic() {
            1
        } else if ('\u{0400}'..='\u{052f}').contains(&c) && c.is_alphabetic() {
            2
        } else {
            0
        }
    }
    let Some(first) = word.chars().next() else {
        return false;
    };
    let kind = script(first);
    if kind == 0
        || suggestion.is_empty()
        || word.chars().any(|c| script(c) != kind)
        || suggestion.chars().any(|c| script(c) != kind)
    {
        return false;
    }
    // Preserve acronyms and identifiers; no speculative correction of them.
    if word.chars().count() > 1 && word.chars().all(char::is_uppercase) {
        return false;
    }
    let a: Vec<char> = word.to_lowercase().chars().collect();
    let b: Vec<char> = suggestion.to_lowercase().chars().collect();
    if a.len() < 3 || a.len() > 64 || b.len() > 64 {
        return false;
    }
    let limit = if a.len() <= 5 { 1 } else { 2 };
    if a.len().abs_diff(b.len()) > limit {
        return false;
    }
    // Optimal-string-alignment edit distance, allowing adjacent transpositions.
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]));
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()] <= limit
}
/// Punctuation is a projection of the supplied text, not a generator.
pub fn punctuation_preserves_words(source: &str, result: &str) -> bool {
    let words = |s: &str| {
        word_spans(s)
            .into_iter()
            .map(|(a, b)| s[a..b].to_lowercase())
            .collect::<Vec<_>>()
    };
    words(source) == words(result)
}
#[derive(Clone, Copy)]
struct RuPrediction {
    punct: [f32; 11],
    title: f32,
}
impl RuPrediction {
    fn none() -> Self {
        let mut punct = [0.; 11];
        punct[10] = 1.;
        Self { punct, title: 0. }
    }
    fn from_logits(scores: &[f32]) -> Self {
        if scores.len() != 33 || scores.iter().any(|s| !s.is_finite()) {
            return Self::none();
        }
        let max = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let mut p = Self {
            punct: [0.; 11],
            title: 0.,
        };
        let z = scores.iter().map(|x| (x - max).exp()).sum::<f32>();
        for (i, x) in scores.iter().enumerate() {
            let v = (*x - max).exp() / z;
            p.punct[i / 3] += v;
            if i % 3 == 0 {
                p.title += v;
            }
        }
        p
    }
    fn best(self) -> (usize, f32) {
        self.punct
            .into_iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((10, 1.))
    }
}
fn introductory_ru(word: &str) -> bool {
    matches!(
        word.to_lowercase().as_str(),
        "может"
            | "возможно"
            | "наверное"
            | "вероятно"
            | "пожалуй"
            | "кажется"
            | "кстати"
            | "похоже"
    )
}
fn question_cue_ru(word: &str) -> bool {
    matches!(
        word.to_lowercase().as_str(),
        "как"
            | "кто"
            | "что"
            | "где"
            | "когда"
            | "куда"
            | "откуда"
            | "сколько"
            | "зачем"
            | "почему"
            | "ли"
            | "разве"
            | "неужели"
            | "какой"
            | "какая"
            | "какое"
            | "какие"
            | "чей"
            | "чья"
            | "чьё"
            | "чьи"
    )
}
/// Avoid uncertain changes of intonation. The model's joint logits are
/// marginalized over case, rather than treating a single joint class as truth.
fn conservative_ru_punctuation(
    p: RuPrediction,
    last: bool,
    question_cue: bool,
    following_intro: bool,
) -> usize {
    let (best, score) = p.best();
    if last {
        if question_cue && p.punct[2] >= 0.24 && p.punct[2] >= score * 0.70 {
            return 2;
        }
        // An ambiguous final intonation is better left unmarked than guessed.
        if matches!(best, 2 | 4 | 8) && score < 0.50 && !question_cue {
            return 10;
        }
        if matches!(best, 2 | 4 | 8) && score < 0.65 && p.punct[0] >= 0.18 {
            return 0;
        }
        return best;
    }
    if following_intro
        && !question_cue
        && matches!(best, 0 | 2 | 3 | 4 | 8 | 9)
        && score < 0.72
        && p.punct[1] >= 0.15
    {
        return 1;
    }
    if matches!(best, 0 | 2 | 3 | 4 | 8 | 9) && score < 0.58 {
        if question_cue && best == 2 && score >= 0.35 {
            return 2;
        }
        if p.punct[1] >= 0.18 && p.punct[10] < 0.45 {
            return 1;
        }
        if p.punct[10] >= 0.13 {
            return 10;
        }
    }
    best
}
fn has_sentence_boundary(after: &str) -> bool {
    after.chars().any(|c| matches!(c, '.' | '?' | '!' | '…'))
        && after.chars().any(char::is_whitespace)
}

pub(crate) fn word_spans(text: &str) -> Vec<(usize, usize)> {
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
#[derive(Clone, Copy)]
struct RestoreState {
    sentence_start: bool,
    question_cue: bool,
    after_soft_boundary: bool,
}
impl RestoreState {
    fn line_start() -> Self {
        Self {
            sentence_start: true,
            question_cue: false,
            after_soft_boundary: false,
        }
    }
    fn gap(&mut self, text: &str) {
        if has_sentence_boundary(text) {
            self.sentence_start = true;
            self.question_cue = false;
        }
        if text.chars().any(|c| matches!(c, ',' | '—' | ':' | ';')) {
            self.after_soft_boundary = true;
        }
    }
}
fn has_existing_punctuation(after: &str) -> bool {
    after.chars().any(|c| {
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
    })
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
            vocab.first().map(|p| p.0.as_str()) == Some("<unk>")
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
        ensure!(text.len() <= MAX_INPUT, "Слишком большой фрагмент");
        let mut result = String::with_capacity(text.len() + text.len() / 8);
        for line in paragraphs(text) {
            let chunks = text::split_model_lines(line, |s| Ok(self.piece_count(s)? <= 198))?;
            let mut state = RestoreState::line_start();
            for (i, chunk) in chunks.iter().enumerate() {
                let last_chunk = i + 1 == chunks.len();
                self.restore_en_chunk(chunk, last_chunk, &mut state, &mut result)?;
            }
        }
        Ok(result)
    }

    fn piece_count(&mut self, text: &str) -> Result<usize> {
        use tokenizers::Model;
        let mut total = 0;
        for (a, b) in word_spans(text) {
            let word = format!("▁{}", text[a..b].to_lowercase());
            let pieces = self
                .unigram
                .tokenize(&word)
                .map_err(|e| anyhow::anyhow!("Tokenizer EN: {e}"))?;
            total += pieces.len();
        }
        Ok(total)
    }

    fn restore_en_chunk(
        &mut self,
        chunk: &str,
        last_chunk: bool,
        state: &mut RestoreState,
        out: &mut String,
    ) -> Result<()> {
        let ranges = protected_ranges(chunk);
        let mut start = 0;
        for range in ranges {
            self.restore_en_segment(&chunk[start..range.start], false, state, out)?;
            out.push_str(&chunk[range.clone()]);
            state.sentence_start = false;
            start = range.end;
        }
        self.restore_en_segment(&chunk[start..], last_chunk, state, out)
    }

    fn restore_en_segment(
        &mut self,
        segment: &str,
        final_segment: bool,
        state: &mut RestoreState,
        out: &mut String,
    ) -> Result<()> {
        use tokenizers::Model;
        const MAX: usize = 200;
        // English contractions and hyphenated words remain intact. Trim only
        // surrounding punctuation; keep every original byte in the final projection.
        let mut spans = Vec::new();
        let mut offset = 0;
        for token in segment.split_whitespace() {
            let a = offset
                + segment[offset..]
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
            state.gap(segment);
            out.push_str(segment);
            return Ok(());
        }
        let leading = &segment[..spans[0].0];
        state.gap(leading);
        let mut ids = vec![1i32];
        let mut valids = vec![1i32];
        for (a, b) in spans.iter().copied() {
            let word = format!("▁{}", segment[a..b].to_lowercase());
            let pieces = self
                .unigram
                .tokenize(&word)
                .map_err(|e| anyhow::anyhow!("Tokenizer EN: {e}"))?;
            ensure!(
                !pieces.is_empty() && ids.len() + pieces.len() < MAX,
                "Слишком длинная строка для модели пунктуации"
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
        let mut offset = 0;
        for (i, (a, b)) in spans.iter().copied().enumerate() {
            out.push_str(&segment[offset..a]);
            let word = &segment[a..b];
            let next = spans.get(i + 1).map(|p| p.0).unwrap_or(segment.len());
            let after = &segment[b..next];
            let c = argmax(&case[i * 4..(i + 1) * 4]);
            let p = argmax(&punct[i * 4..(i + 1) * 4]);
            if word.chars().any(char::is_uppercase) || !state.sentence_start {
                out.push_str(word)
            } else if c == 1 {
                out.push_str(&word.to_uppercase())
            } else if c == 2 {
                out.push_str(&restore_case(word, 0))
            } else {
                out.push_str(word)
            };
            let last_word = i + 1 == spans.len();
            let terminal_allowed = final_segment && last_word;
            let existing = has_existing_punctuation(after);
            let mut mark = match p {
                1 => ",",
                2 => ".",
                3 => "?",
                _ => "",
            };
            if existing || (last_word && !terminal_allowed && matches!(p, 2 | 3)) {
                mark = "";
            }
            out.push_str(mark);
            state.sentence_start = matches!(mark, "." | "?") || has_sentence_boundary(after);
            state.after_soft_boundary = mark == ",";
            offset = b;
        }
        let trailing = &segment[offset..];
        state.gap(trailing);
        out.push_str(trailing);
        Ok(())
    }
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
    fn spelling_replacements_are_local_and_same_script() {
        assert!(safe_spelling_suggestion("прикльная", "прикольная"));
        assert!(safe_spelling_suggestion("recieved", "received"));
        assert!(safe_spelling_suggestion("сообшение", "сообщение"));
        assert!(!safe_spelling_suggestion("понадобится", "надо"));
        assert!(!safe_spelling_suggestion("текст", "другой текст"));
        assert!(!safe_spelling_suggestion("NASA", "Nasa"));
        assert!(!safe_spelling_suggestion("text", "текст"));
        assert!(!safe_spelling_suggestion("word", "word!"));
    }
    #[test]
    fn punctuation_cannot_change_word_sequence() {
        assert!(punctuation_preserves_words(
            "привет как дела",
            "Привет, как дела?"
        ));
        assert!(punctuation_preserves_words(
            "Hello how are you",
            "Hello, how are you?"
        ));
        assert!(!punctuation_preserves_words(
            "она может помочь",
            "Она поможет."
        ));
        assert!(!punctuation_preserves_words("one two", "one too"));
        assert!(!punctuation_preserves_words("два слова", "дваслова"));
    }
    #[test]
    fn uncertain_boundary_prefers_comma_before_introductory_marker() {
        let p = RuPrediction {
            punct: [0.08, 0.28, 0.36, 0.17, 0.03, 0., 0., 0., 0.02, 0.01, 0.05],
            title: 0.,
        };
        assert_eq!(conservative_ru_punctuation(p, false, false, true), 1);
        assert_eq!(conservative_ru_punctuation(p, true, true, false), 2);
        let ambiguous = RuPrediction {
            punct: [0.29, 0.01, 0.28, 0.01, 0.39, 0., 0., 0., 0.01, 0., 0.01],
            title: 0.,
        };
        assert_eq!(
            conservative_ru_punctuation(ambiguous, true, false, false),
            10
        );
    }

    #[test]
    fn model_local() {
        let Ok(dir) = std::env::var("PROOFLET_PUNCT_MODEL") else {
            return;
        };
        let mut p = Punctuator::load(Path::new(&dir)).unwrap();
        let out = p.restore("привет как дела").unwrap();
        eprintln!("{out}");
        assert_eq!(out, "Привет, как дела?");
        for (src, expected) in [
            (
                "я сделал приложение возможно тебе пригодится",
                "Я сделал приложение, возможно, тебе пригодится.",
            ),
            (
                "сегодня я работаю над проектом потом пойду домой",
                "Сегодня я работаю над проектом, потом пойду домой.",
            ),
        ] {
            let actual = p.restore(src).unwrap();
            assert_eq!(actual, expected);
            assert!(punctuation_preserves_words(src, &actual));
        }
        assert_eq!(
            p.restore("https://example.com/a\n").unwrap(),
            "https://example.com/a\n"
        );
    }
}
