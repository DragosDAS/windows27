//! Modul programator: numere intregi pe 8, 16, 32 sau 64 de biti, in bazele 2, 8, 10 si 16.
use super::{group, num::Bad};

struct P<'a> { s: &'a [char], i: usize, base: u32, word: u32 }
/// Pastreaza doar bitii care incap, cu semnul la locul lui.
pub fn fit(v: i64, word: u32) -> i64 { v << (64 - word) >> (64 - word) }
fn mask(word: u32) -> u64 { u64::MAX >> (64 - word) }

pub fn eval(q: &str, base: u32, word: u32) -> Result<i64, Bad> {
    let s: Vec<char> = q.to_lowercase().chars().collect();
    if s.len() > 2000 { return Err(Bad::Text) }
    let mut p = P { s: &s, i: 0, base, word };
    let v = p.level(0, 0)?;
    p.gap();
    if p.i == s.len() { Ok(v) } else { Err(Bad::Text) }
}
/// Scris in baza ceruta; `tidy` pune spatii intre grupuri.
pub fn show(v: i64, base: u32, word: u32, tidy: bool) -> String {
    let u = v as u64 & mask(word);
    let (s, n) = match base { 16 => (format!("{u:X}"), 4), 8 => (format!("{u:o}"), 3), 2 => (format!("{u:b}"), 4), _ => (v.unsigned_abs().to_string(), 3) };
    // bitii se citesc mai usor in grupuri pline
    let s = if tidy && base == 2 && v != 0 { format!("{}{s}", "0".repeat((4 - s.len() % 4) % 4)) } else { s };
    format!("{}{}", if base == 10 && v < 0 { if tidy { "−" } else { "-" } } else { "" }, if tidy { group(&s, n, 5) } else { s })
}
/// Semnele, de la cele care leaga cel mai slab.
const OPS: [&[&str]; 6] = [&["or", "|"], &["xor", "^"], &["and", "&"], &["<<", ">>", "lsh", "rsh"], &["+", "-", "−"], &["×", "*", "÷", "/", "mod", "%"]];
impl P<'_> {
    fn gap(&mut self) { while self.s.get(self.i).is_some_and(|c| c.is_whitespace()) { self.i += 1 } }
    fn eat(&mut self, w: &str) -> bool { self.gap(); let n = w.chars().count(); let y = self.s.len() >= self.i + n && self.s[self.i..self.i + n].iter().copied().eq(w.chars()); if y { self.i += n } y }
    fn level(&mut self, k: usize, deep: u32) -> Result<i64, Bad> {
        if k == OPS.len() { return self.one(deep) }
        let mut a = self.level(k + 1, deep)?;
        while let Some(o) = OPS[k].iter().find(|o| self.eat(o)) {
            let b = self.level(k + 1, deep)?;
            a = fit(match *o {
                "or" | "|" => a | b, "xor" | "^" => a ^ b, "and" | "&" => a & b,
                // mutat cu mai mult decat latimea nu mai ramane nimic
                "<<" | "lsh" => if !(0..self.word as i64).contains(&b) { 0 } else { a << b },
                ">>" | "rsh" => a >> b.clamp(0, 63),
                "+" => a.wrapping_add(b), "-" | "−" => a.wrapping_sub(b), "×" | "*" => a.wrapping_mul(b),
                _ if b == 0 => return Err(Bad::Zero),
                "÷" | "/" => a.wrapping_div(b), _ => a.wrapping_rem(b),
            }, self.word);
        }
        Ok(a)
    }
    fn one(&mut self, deep: u32) -> Result<i64, Bad> {
        if deep > 60 { return Err(Bad::Text) }
        if self.eat("-") || self.eat("−") { return Ok(fit(self.one(deep + 1)?.wrapping_neg(), self.word)) }
        if self.eat("not") || self.eat("~") { return Ok(fit(!self.one(deep + 1)?, self.word)) }
        if self.eat("(") {
            let v = self.level(0, deep + 1)?;
            return if self.eat(")") || { self.gap(); self.i == self.s.len() } { Ok(v) } else { Err(Bad::Text) };
        }
        self.gap();
        let (from, mut u) = (self.i, 0u128);
        while let Some(d) = self.s.get(self.i).and_then(|c| c.to_digit(self.base)) { u = (u * self.base as u128 + d as u128).min(1 << 100); self.i += 1 }
        if self.i == from { return Err(Bad::Text) }
        // in baza 10 se scriu numere cu semn; in rest, toti bitii
        if u > mask(self.word) as u128 || self.base == 10 && u > mask(self.word) as u128 / 2 + 1 { return Err(Bad::Big) }
        Ok(fit(u as i64, self.word))
    }
}
/// Aceeasi socoteala, cu numerele scrise in alta baza.
pub fn recast(q: &str, from: u32, to: u32, word: u32) -> String {
    let s: Vec<char> = q.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < s.len() {
        // AND incepe cu o litera care e si cifra in baza 16
        let w: String = s[i..].iter().take_while(|c| c.is_alphanumeric()).collect();
        if w.is_empty() { out.push(s[i]); i += 1; continue }
        match eval(&w, from, word) { Ok(v) => out += &show(v, to, word, false), Err(_) => out += &w }
        i += w.chars().count();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn sums() {
        let t = |q, b, w, v: i64| assert_eq!(eval(q, b, w), Ok(v), "{q}");
        t("2+3×4", 10, 64, 14); t("FF AND F", 16, 64, 15); t("A AND B", 16, 64, 10); t("1 OR 2 XOR 3", 10, 64, 1); t("1<<4", 10, 64, 16); t("NOT 0", 10, 8, -1); t("FF", 16, 8, -1); t("FF", 16, 16, 255);
        t("127+1", 10, 8, -128); t("−8 >> 1", 10, 64, -4); t("10 mod 4", 10, 64, 2); t("(1+2", 10, 64, 3); t("1<<64", 10, 64, 0); t("1 << 40", 10, 32, 0); t("101", 2, 64, 5); t("17", 8, 64, 15); t("−128", 10, 8, -128);
        t("FFFFFFFFFFFFFFFF", 16, 64, -1); t("6&3|8", 10, 64, 10);
        assert_eq!(eval("1÷0", 10, 64), Err(Bad::Zero)); assert_eq!(eval("300", 10, 8), Err(Bad::Big)); assert_eq!(eval("2", 2, 8), Err(Bad::Text)); assert_eq!(eval("1+", 10, 8), Err(Bad::Text)); assert_eq!(eval(&"(".repeat(900), 10, 8), Err(Bad::Text));
        assert_eq!(eval("−9223372036854775808÷−1", 10, 64), Ok(i64::MIN));
    }
    #[test] fn written() {
        assert_eq!(show(-1, 16, 32, true), "FFFF\u{2009}FFFF"); assert_eq!(show(-1, 10, 32, true), "−1"); assert_eq!(show(5, 2, 8, true), "0101"); assert_eq!(show(0, 2, 8, true), "0"); assert_eq!(show(i64::MIN, 10, 64, false), "-9223372036854775808");
        assert_eq!(recast("255 AND 15", 10, 16, 64), "FF AND F"); assert_eq!(recast("FF AND F", 16, 10, 64), "255 AND 15"); assert_eq!(recast("(10+2)×", 10, 2, 64), "(1010+10)×");
    }
}
