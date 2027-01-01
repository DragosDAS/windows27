//! Campul de scris din cautare: selectie, mutare pe cuvant, anulare - ca orice caseta de text din Windows.
//! Pozitiile sunt in octeti si cad mereu pe marginea unui caracter vizibil.

const MAX: usize = 400;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum To { Left, Right, WordLeft, WordRight, Home, End }

#[derive(Default, Clone)]
pub struct Field {
    pub s: String,
    pub cur: usize,
    anc: usize,
    undo: Vec<(String, usize, usize)>,
    redo: Vec<(String, usize, usize)>,
    /// literele scrise una dupa alta se anuleaza impreuna
    run: bool,
    high: u16,
}
fn glued(c: char) -> bool { matches!(c as u32, 0x300..=0x36F | 0x200D | 0xFE00..=0xFE0F | 0x1F3FB..=0x1F3FF | 0x20D0..=0x20FF) }
/// 0 = spatiu, 1 = litera sau cifra, 2 = semn
fn kind(c: char) -> u8 { if c.is_whitespace() { 0 } else if c.is_alphanumeric() || c == '_' || glued(c) { 1 } else { 2 } }

impl Field {
    pub fn clear(&mut self) { *self = Field::default() }
    pub fn sel(&self) -> (usize, usize) { (self.cur.min(self.anc), self.cur.max(self.anc)) }
    pub fn picked(&self) -> &str { let (a, b) = self.sel(); &self.s[a..b] }
    fn next(&self, i: usize) -> usize {
        let mut it = self.s[i..].char_indices().peekable();
        let Some((_, mut last)) = it.next() else { return i };
        while let Some(&(_, c)) = it.peek() { if glued(c) || last == '\u{200D}' { last = c; it.next(); } else { break } }
        it.peek().map_or(self.s.len(), |x| i + x.0)
    }
    fn prev(&self, i: usize) -> usize {
        let (mut a, mut b) = (0, 0);
        while b < i { a = b; b = self.next(b) }
        a
    }
    /// Marginea cea mai apropiata la stanga, pentru pozitii venite din mouse.
    pub fn snap(&self, i: usize) -> usize { let mut b = 0; loop { let n = self.next(b); if n > i || n == b { return b } b = n } }
    fn word_left(&self, mut i: usize) -> usize {
        let at = |i: usize| self.s[..i].chars().next_back().map(kind);
        while at(i) == Some(0) { i = self.prev(i) }
        let k = at(i);
        while i > 0 && at(i) == k { i = self.prev(i) }
        i
    }
    fn word_right(&self, mut i: usize) -> usize {
        let at = |i: usize| self.s[i..].chars().next().map(kind);
        let k = at(i);
        if k != Some(0) { while i < self.s.len() && at(i) == k { i = self.next(i) } }
        while at(i) == Some(0) { i = self.next(i) }
        i
    }
    pub fn go(&mut self, to: To, keep: bool) {
        let (a, b) = self.sel();
        let i = match to {
            // fara Shift, sageata doar strange selectia la capatul ei
            To::Left if a != b && !keep => a,
            To::Right if a != b && !keep => b,
            To::Left => self.prev(self.cur), To::Right => self.next(self.cur),
            To::WordLeft => self.word_left(self.cur), To::WordRight => self.word_right(self.cur),
            To::Home => 0, To::End => self.s.len(),
        };
        self.set(i, keep);
    }
    pub fn set(&mut self, i: usize, keep: bool) { self.cur = i; if !keep { self.anc = i } self.run = false }
    pub fn all(&mut self) { self.anc = 0; self.cur = self.s.len(); self.run = false }
    /// Cuvantul (sau spatiul) de sub pozitia `i`.
    pub fn word(&mut self, i: usize) {
        let Some(k) = self.s[i..].chars().next().or_else(|| self.s.chars().next_back()).map(kind) else { return };
        let (mut a, mut b) = (i, i);
        while a > 0 && self.s[..a].chars().next_back().map(kind) == Some(k) { a = self.prev(a) }
        while b < self.s.len() && self.s[b..].chars().next().map(kind) == Some(k) { b = self.next(b) }
        self.anc = a; self.cur = b; self.run = false;
    }
    fn save(&mut self) {
        self.undo.push((self.s.clone(), self.cur, self.anc));
        if self.undo.len() > 100 { self.undo.remove(0); }
        self.redo.clear();
    }
    fn put(&mut self, t: &str) {
        let (a, b) = self.sel();
        self.s.replace_range(a..b, t);
        self.cur = a + t.len(); self.anc = self.cur;
    }
    /// O unitate UTF-16 din WM_CHAR; emoji vin in doua bucati.
    pub fn typed(&mut self, u: u16) -> bool {
        let c = if (0xD800..0xDC00).contains(&u) { self.high = u; return false }
            else if (0xDC00..0xE000).contains(&u) { char::decode_utf16([std::mem::take(&mut self.high), u]).next().and_then(|c| c.ok()) }
            else { char::from_u32(u as u32) };
        let Some(c) = c.filter(|c| !c.is_control()) else { return false };
        let (a, b) = self.sel();
        if self.s.len() - (b - a) + c.len_utf8() > MAX { return false }
        if !self.run || a != b || c == ' ' { self.save() }
        self.put(c.encode_utf8(&mut [0; 4]));
        self.run = true;
        true
    }
    pub fn paste(&mut self, t: &str) -> bool {
        let (a, b) = self.sel();
        let mut room = MAX - (self.s.len() - (b - a)).min(MAX);
        let t: String = t.trim_matches(['\r', '\n']).replace("\r\n", " ").chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control())
            .take_while(|c| { let ok = c.len_utf8() <= room; room = room.saturating_sub(c.len_utf8()); ok }).collect();
        if t.is_empty() { return false }
        self.save(); self.put(&t); self.run = false;
        true
    }
    /// Sterge selectia sau, fara ea, pana la `to`.
    pub fn del(&mut self, to: To) -> bool {
        if self.cur == self.anc {
            let (c, r) = (self.cur, self.run);
            self.go(to, true);
            if self.cur == c { self.run = r; return false }
            // dupa Ctrl+Z cursorul revine unde era, fara selectie
            let t = self.cur;
            self.cur = c; self.anc = c; self.save(); self.cur = t;
        } else { self.save() }
        self.put(""); self.run = false;
        true
    }
    pub fn back(&mut self, redo: bool) -> bool {
        let Some(x) = (if redo { self.redo.pop() } else { self.undo.pop() }) else { return false };
        let now = (std::mem::replace(&mut self.s, x.0), self.cur, self.anc);
        if redo { self.undo.push(now) } else { self.redo.push(now) }
        self.cur = x.1; self.anc = x.2; self.run = false;
        true
    }
    pub fn can(&self) -> bool { !self.undo.is_empty() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn f(s: &str) -> Field { let mut f = Field::default(); for u in s.encode_utf16() { f.typed(u); } f }
    #[test] fn select_all_replace_undo() {
        let mut x = f("abc def"); x.all(); assert_eq!(x.picked(), "abc def");
        x.typed('z' as u16); assert_eq!(x.s, "z");
        x.back(false); assert_eq!((x.s.as_str(), x.picked()), ("abc def", "abc def"));
        x.back(true); assert_eq!(x.s, "z");
    }
    #[test] fn undo_groups_words() {
        let mut x = f("unu doi"); x.back(false); assert_eq!(x.s, "unu"); x.back(false); assert_eq!(x.s, ""); assert!(!x.back(false));
        x.back(true); x.back(true); assert_eq!(x.s, "unu doi"); assert!(!x.back(true));
    }
    #[test] fn words() {
        let mut x = f("red dead-2  șah"); 
        x.go(To::WordLeft, false); assert_eq!(&x.s[x.cur..], "șah");
        x.go(To::WordLeft, false); assert_eq!(&x.s[x.cur..], "2  șah");
        x.go(To::Home, false); x.go(To::WordRight, true); assert_eq!(x.picked(), "red ");
        x.go(To::End, false); assert!(x.del(To::WordLeft)); assert_eq!(x.s, "red dead-2  ");
        x.back(false); assert_eq!((x.s.as_str(), x.picked()), ("red dead-2  șah", "")); assert_eq!(x.cur, x.s.len());
    }
    #[test] fn arrows_collapse() {
        let mut x = f("abcd"); x.go(To::Left, true); x.go(To::Left, true); assert_eq!(x.picked(), "cd");
        x.go(To::Left, false); assert_eq!((x.cur, x.picked()), (2, "")); x.go(To::End, true); x.go(To::Right, false); assert_eq!(x.cur, 4);
    }
    #[test] fn emoji_and_accents() {
        let mut x = f("a👨‍👩‍👧e\u{301}👍🏽"); 
        x.del(To::Left); assert_eq!(x.s, "a👨‍👩‍👧e\u{301}"); x.del(To::Left); assert_eq!(x.s, "a👨‍👩‍👧"); x.del(To::Left); assert_eq!(x.s, "a");
        assert!(!f("").del(To::Left)); assert!(!x.del(To::Right));
        let y = f("ș👍"); assert_eq!((y.snap(1), y.snap(3), y.snap(99)), (0, 2, 6));
    }
    #[test] fn paste_lines_and_limit() {
        let mut x = f("ab"); x.go(To::Left, false); assert!(x.paste("1\r\n2\t3\u{7}\r\n")); assert_eq!(x.s, "a1 2 3b"); assert_eq!(x.cur, 6);
        assert!(!x.paste("\r\n")); x.all(); x.paste(&"ș".repeat(900)); assert_eq!(x.s.len(), MAX); assert!(!x.typed('a' as u16)); x.all(); assert!(x.typed('a' as u16));
    }
    #[test] fn double_click() {
        let mut x = f("red dead 2"); x.word(5); assert_eq!(x.picked(), "dead"); x.word(3); assert_eq!(x.picked(), " "); let n = x.s.len(); x.word(n); assert_eq!(x.picked(), "2"); Field::default().word(0);
    }
}
