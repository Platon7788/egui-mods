//! Фронт состояний лексера пути `Virtual`.
//!
//! Входное состояние строки зависит от всех строк выше, поэтому лексер идёт
//! от начала документа, но только до нужной строки («фронт») и только по
//! требованию: окна, прыжка, прокрутки. Состояния хранятся разреженно —
//! входное состояние каждой `STRIDE`-й строки (контрольные точки); состояние
//! любой строки до фронта получается лексингом не более `STRIDE - 1` строк
//! от ближайшей точки. Токены при этом не хранятся: их строит окно строк.

use crate::{Language, LineState, lang::tokenize_line};

/// Шаг контрольных точек в строках. Память — одно `LineState` на `STRIDE`
/// строк; цена состояния строки до фронта — не более `STRIDE - 1` строк
/// лексинга.
pub(super) const STRIDE: usize = 32;

/// Строки документа для лексера: текст и начала строк в байтах.
#[derive(Clone, Copy)]
pub(super) struct Lines<'a> {
    pub text: &'a str,
    pub starts: &'a [usize],
}

impl<'a> Lines<'a> {
    /// Текст строки без `\n` (с `\r` у CRLF — его отрезает лексер).
    pub fn get(&self, line: usize) -> &'a str {
        let start = self.starts[line];
        let end = self
            .starts
            .get(line + 1)
            .map_or(self.text.len(), |&next| next - 1);
        &self.text[start..end]
    }
}

pub(super) struct LexFront {
    /// Входное состояние строк `0, STRIDE, 2·STRIDE, …` не дальше фронта:
    /// `checkpoints.len() == front / STRIDE + 1`.
    checkpoints: Vec<LineState>,
    /// Первая строка, входное состояние которой ещё не вычислено после
    /// всех строк выше; её состояние — `front_state`.
    front: usize,
    front_state: LineState,
}

impl Default for LexFront {
    fn default() -> Self {
        Self {
            checkpoints: vec![LineState::Code],
            front: 0,
            front_state: LineState::Code,
        }
    }
}

impl LexFront {
    /// Забыть все состояния (новый документ или язык).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Фронт продвинут дальше начала документа.
    pub fn is_started(&self) -> bool {
        self.front > 0
    }

    /// Строки начиная с `line` изменились: состояния до `line` включительно
    /// остаются верными (они зависят только от строк выше).
    pub fn rollback(&mut self, line: usize) {
        if line >= self.front {
            return;
        }
        let k = line / STRIDE;
        self.checkpoints.truncate(k + 1);
        self.front = k * STRIDE;
        self.front_state = self.checkpoints[k];
    }

    /// Входное состояние строки `line` (`line` < числа строк).
    pub fn state_at(&mut self, line: usize, lines: Lines<'_>, language: &Language) -> LineState {
        if line >= self.front {
            let mut state = self.front_state;
            for index in self.front..line {
                state = tokenize_line(lines.get(index), language, state).1;
                self.advance(index, state);
            }
            return state;
        }
        let k = line / STRIDE;
        let mut state = self.checkpoints[k];
        for index in k * STRIDE..line {
            state = tokenize_line(lines.get(index), language, state).1;
        }
        state
    }

    /// Строка `line` пролексирована окном с выходным состоянием `output`:
    /// если это строка фронта, фронт сдвигается на неё бесплатно.
    pub fn note(&mut self, line: usize, output: LineState) {
        if line == self.front {
            self.advance(line, output);
        }
    }

    fn advance(&mut self, line: usize, output: LineState) {
        debug_assert_eq!(line, self.front);
        self.front = line + 1;
        self.front_state = output;
        if self.front.is_multiple_of(STRIDE) {
            self.checkpoints.push(output);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starts(text: &str) -> Vec<usize> {
        std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect()
    }

    /// Оракул — последовательный лексинг всего документа.
    fn sequential(text: &str, language: &Language) -> Vec<LineState> {
        let mut state = LineState::Code;
        let mut out = Vec::new();
        for line in text.split('\n') {
            out.push(state);
            state = tokenize_line(line, language, state).1;
        }
        out
    }

    #[test]
    fn states_match_sequential_lexing_in_any_access_order_and_after_rollback() {
        let mut text = String::new();
        for i in 0..400 {
            match i % 7 {
                0 => text.push_str("/* open\n"),
                3 => text.push_str("close */ int x;\n"),
                5 => text.push_str("const char *s = \"a\\\n"),
                _ => text.push_str("f(x);\r\n"),
            }
        }
        let language = Language::C;
        let oracle = sequential(&text, &language);
        let starts = starts(&text);
        let lines = Lines {
            text: &text,
            starts: &starts,
        };
        let mut front = LexFront::default();
        for &line in &[0, 5, 300, 31, 32, 33, 399, 64, 1, 250] {
            assert_eq!(
                front.state_at(line, lines, &language),
                oracle[line],
                "{line}"
            );
        }
        // Окно сдвигает фронт, только если начинает с его строки.
        let mut fresh = LexFront::default();
        let mut state = fresh.state_at(0, lines, &language);
        for (line, &expected) in oracle.iter().enumerate().take(10) {
            assert_eq!(state, expected);
            state = tokenize_line(lines.get(line), &language, state).1;
            fresh.note(line, state);
        }
        assert_eq!(fresh.front, 10);
        assert_eq!(fresh.state_at(70, lines, &language), oracle[70]);
        assert_eq!(fresh.checkpoints.len(), 70 / STRIDE + 1);

        // Смена текста с 100-й строки: прежние состояния до неё верны.
        front.rollback(100);
        assert_eq!(front.front, 96);
        let changed = format!("{}/* x\n{}", &text[..starts[100]], &text[starts[101]..]);
        let oracle = sequential(&changed, &language);
        let starts = self::starts(&changed);
        let lines = Lines {
            text: &changed,
            starts: &starts,
        };
        for &line in &[399, 100, 97, 0, 250] {
            assert_eq!(
                front.state_at(line, lines, &language),
                oracle[line],
                "{line}"
            );
        }
        front.reset();
        assert!(!front.is_started());
    }
}
