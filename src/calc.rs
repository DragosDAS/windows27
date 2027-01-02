//! Calculatorul: socotelile scrise, in fereastra lui si direct in cautare ("12*3,5", "150 + 20%", "20% of 80", "2^10").
pub mod bits;
pub mod days;
pub mod num;
pub mod pad;
pub mod units;
pub mod win;

use num::{Bad, Dec, Num, E, PI};

/// Cum se citeste ce e scris.
#[derive(Clone, Copy, Default)]
pub struct How<'a> {
    /// virgula desparte zecimalele pe calculatorul asta
    pub comma: bool,
    pub deg: bool,
    /// in cautare: numai ce e sigur o socoteala, nu si nume care seamana
    pub strict: bool,
    /// rezultatele dinainte, cum sunt scrise si cat sunt de fapt: 1/3, apoi *3, da 1
    pub known: &'a [(String, Dec)],
}
struct P<'a> { s: &'a [char], i: usize, ops: u32, h: How<'a> }
const DEEP: u32 = 60;
/// Scrieri ale aceleiasi functii; cele mai lungi primele.
const FUN: [(&str, u8); 27] = [
    ("sin⁻¹", 3), ("cos⁻¹", 4), ("tan⁻¹", 5), ("arcsin", 3), ("arccos", 4), ("arctan", 5), ("asin", 3), ("acos", 4), ("atan", 5), ("sinh", 6), ("cosh", 7), ("tanh", 8), ("sin", 0), ("cos", 1), ("tan", 2),
    ("log₂", 11), ("log2", 11), ("log", 10), ("ln", 9), ("exp", 12), ("sqrt", 13), ("cbrt", 14), ("√", 13), ("∛", 14), ("abs", 15), ("floor", 16), ("ceil", 17),
];

/// Cat face, si cate operatii sunt.
pub fn eval(q: &str, h: How) -> Result<(Dec, u32), Bad> {
    let s: Vec<char> = q.replace(" of ", "*").chars().filter(|c| !c.is_whitespace()).collect();
    let s = s.strip_suffix(&['=']).unwrap_or(&s);
    if s.is_empty() || s.len() > 2000 { return Err(Bad::Text) }
    let mut p = P { s, i: 0, ops: 0, h };
    let (v, pc) = p.sum(0)?;
    if p.i != s.len() { return Err(Bad::Text) }
    Ok((part(v, pc), p.ops))
}
/// Rezultatul, sau nimic daca textul din cautare nu e o socoteala.
pub fn calc(q: &str, comma: bool) -> Option<Dec> {
    if !q.contains(|c: char| c.is_ascii_digit()) || q.len() > 200 { return None }
    eval(q, How { comma, deg: true, strict: true, known: &[] }).ok().filter(|x| x.1 > 0).map(|x| x.0)
}
/// In cautare ajung cateva zecimale.
pub fn words(v: Dec, comma: bool) -> (String, String) { show(if v.whole() { v } else { let v = v.near(14); if v.exp10() >= -4 { v.places(10) } else { v } }, comma, 16) }
/// (cum se vede, cum se copiaza), cu cel mult `sig` cifre; numerele intregi se scriu intregi cat incap.
pub fn show(v: Dec, comma: bool, sig: u32) -> (String, String) {
    let v = if v.whole() && v.exp10() < 28 { v } else { v.near(sig) };
    let x = v.exp10();
    if !(-8..28).contains(&x) || (x >= sig as i32 && !v.whole()) { return power(v, comma) }
    let (neg, d, e) = v.parts();
    let (dot, sign) = (if comma { "," } else { "." }, |s: &'static str| if neg { s } else { "" });
    let (a, b) = if e >= 0 { (d + &"0".repeat(e as usize), String::new()) } else { let n = -e as usize; let d = format!("{}{d}", "0".repeat((n + 1).saturating_sub(d.len()))); let k = d.len() - n; (d[..k].into(), format!("{dot}{}", &d[k..])) };
    (format!("{}{}{b}", sign("−"), group(&a, 3, 5)), format!("{}{a}{b}", sign("-")))
}
/// Ca 1,5×10³⁰.
pub fn power(v: Dec, comma: bool) -> (String, String) {
    let (neg, d, _) = v.parts();
    let x = v.exp10();
    let d = d.trim_end_matches('0');
    let m = if d.len() > 1 { format!("{}{}{}", &d[..1], if comma { "," } else { "." }, &d[1..]) } else { d.into() };
    (format!("{}{m}×10{}", if neg { "−" } else { "" }, x.to_string().chars().map(up).collect::<String>()), format!("{}{m}e{x}", if neg { "-" } else { "" }))
}
/// Cifra sau minusul, scris mic si sus.
pub fn up(c: char) -> char { match c { '0'..='9' => ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'][c as usize - 48], _ => '⁻' } }
/// Cifrele in grupuri de `n`, daca sunt macar `from`.
pub fn group(a: &str, n: usize, from: usize) -> String {
    let mut g = String::new();
    for (i, c) in a.chars().enumerate() { if i > 0 && (a.len() - i) % n == 0 && a.len() >= from { g.push('\u{2009}') } g.push(c) }
    g
}
fn part(v: Dec, pc: bool) -> Dec { if pc { v.mul(Dec::new(1, -2)) } else { v } }

impl P<'_> {
    fn eat(&mut self, v: &[char]) -> Option<char> { let c = *self.s.get(self.i).filter(|c| v.contains(c))?; self.i += 1; Some(c) }
    fn at(&self, w: &str) -> bool { let mut i = self.i; w.chars().all(|c| { let ok = self.s.get(i).is_some_and(|x| x.to_lowercase().eq(c.to_lowercase())); i += 1; ok }) }
    fn word(&mut self, w: &str) -> bool { let y = self.at(w); if y { self.i += w.chars().count() } y }
    fn end(&self) -> bool { self.i >= self.s.len() }
    /// (valoarea, e scrisa cu %)
    fn sum(&mut self, deep: u32) -> Result<(Dec, bool), Bad> {
        let (mut a, mut pc) = self.mul(deep)?;
        while let Some(o) = self.eat(&['+', '-', '−']) {
            self.ops += 1;
            let (b, q) = self.mul(deep)?;
            if pc && !q { a = part(a, true); pc = false }
            // 150 + 20% inseamna inca o cincime din 150
            let b = if q && !pc { part(a.mul(b), true) } else { b };
            a = if o == '+' { a.add(b) } else { a.sub(b) }.ok()?;
        }
        Ok((a, pc))
    }
    /// Urmeaza ceva care se inmulteste si fara semn, ca in 2π sau 2(3+4)?
    fn next_to(&self) -> bool {
        let Some(&c) = self.s.get(self.i) else { return false };
        if self.h.strict { return c == '(' || self.at("pi") || c == 'π' || self.at("sqrt") }
        c == '(' || c == 'π' || c.is_ascii_digit() || FUN.iter().any(|f| self.at(f.0)) || self.at("pi") || c == 'e'
    }
    fn mul(&mut self, deep: u32) -> Result<(Dec, bool), Bad> {
        let (mut a, mut pc) = self.pow(deep)?;
        loop {
            let o = match self.eat(&['*', '×', '·', 'x', '/', '÷', ':']) { Some(o) => o, None if self.word("mod") => 'm', None if self.next_to() => '*', None => return Ok((a, pc)) };
            self.ops += 1;
            let (b, q) = self.pow(deep)?;
            let b = part(b, q);
            if pc { a = part(a, true); pc = false }
            a = match o { '/' | '÷' | ':' => a.div(b)?, 'm' => a.rem(b)?, _ => a.mul(b) }.ok()?;
        }
    }
    fn pow(&mut self, deep: u32) -> Result<(Dec, bool), Bad> {
        if deep > DEEP { return Err(Bad::Text) }
        if let Some(c) = self.eat(&['-', '−', '+']) { let (v, q) = self.pow(deep + 1)?; return Ok((if c == '+' { v } else { v.flip() }, q)) }
        let a = self.post(deep)?;
        let root = self.word("root");
        if !root && self.eat(&['^']).is_none() { return Ok(a) }
        self.ops += 1;
        let (a, b) = (part(a.0, a.1), self.pow(deep + 1)?);
        let b = part(b.0, b.1);
        Ok((if root { a.root(b)? } else { a.pow(b)? }, false))
    }
    /// Semnele de dupa un numar: %, !, ² si ³.
    fn post(&mut self, deep: u32) -> Result<(Dec, bool), Bad> {
        let (mut v, mut pc) = (self.atom(deep)?, false);
        while let Some(c) = self.eat(&['%', '!', '²', '³']) {
            self.ops += 1;
            v = part(v, pc);
            pc = c == '%';
            match c { '!' => v = v.fact()?, '²' => v = v.mul(v).ok()?, '³' => v = v.mul(v).mul(v).ok()?, _ => {} }
        }
        Ok((v, pc))
    }
    fn atom(&mut self, deep: u32) -> Num {
        if deep > DEEP { return Err(Bad::Text) }
        if self.eat(&['(']).is_some() {
            let (v, q) = self.sum(deep + 1)?;
            // ultima paranteza poate lipsi cat inca scrii
            if self.eat(&[')']).is_none() && (self.h.strict || !self.end()) { return Err(Bad::Text) }
            return Ok(part(v, q));
        }
        for (w, k) in FUN {
            if !self.at(w) { continue }
            let (i, open) = (self.i + w.chars().count(), |p: &Self, i: usize| p.s.get(i) == Some(&'('));
            // in cautare, un nume fara paranteza e mai degraba o aplicatie
            if self.h.strict && !open(self, i) && !matches!(k, 13) { return Err(Bad::Text) }
            self.i = i; self.ops += 1;
            let x = if open(self, i) { self.atom(deep + 1)? } else { let (v, q) = self.post(deep + 1)?; part(v, q) };
            let d = self.h.deg;
            return match k {
                0 => x.sin(d), 1 => x.cos(d), 2 => x.tan(d), 3 => x.asin(d), 4 => x.acos(d), 5 => x.atan(d), 6 => x.sinh(), 7 => x.cosh(), 8 => x.tanh(), 9 => x.ln(), 10 => x.log10(), 11 => x.log2(), 12 => x.exp(),
                13 => x.sqrt(), 14 => Ok(x.cbrt()), 15 => Ok(x.abs()), 16 => Ok(x.floor()), _ => Ok(x.flip().floor().flip()),
            };
        }
        if self.word("π") || self.word("pi") { self.ops += 1; return Ok(PI) }
        if !self.h.strict && self.eat(&['e']).is_some() { self.ops += 1; return Ok(E) }
        self.number().ok_or(Bad::Text)
    }
    fn number(&mut self) -> Option<Dec> {
        for (w, v) in self.h.known {
            let n = w.chars().count();
            if self.s[self.i..].iter().copied().take(n).eq(w.chars()) && !self.s.get(self.i + n).is_some_and(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | 'e' | 'E')) { self.i += n; return Some(*v) }
        }
        let a = self.i;
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || matches!(c, '.' | ',')) { self.i += 1 }
        let t: String = self.s[a..self.i].iter().collect();
        // 2024-05 si 0740-123 sunt nume si telefoane, nu scaderi
        if self.h.strict && t.len() > 1 && t.starts_with('0') && t.as_bytes()[1].is_ascii_digit() { return None }
        let (dots, commas) = (t.matches('.').count(), t.matches(',').count());
        // cine desparte zecimalele: ultimul semn, daca sunt amandoua; unul repetat desparte miile
        let dec = match (dots, commas) {
            (0, 0) => None,
            (1.., 1..) => { let d = if t.rfind('.') > t.rfind(',') { '.' } else { ',' }; if t.matches(d).count() > 1 { return None } Some(d) }
            (1, 0) | (0, 1) => {
                let d = if dots == 1 { '.' } else { ',' };
                let (x, y) = t.split_once(d)?;
                // "1,250": mii sau zecimale, dupa cum scrie Windows numerele
                if (d == ',') != self.h.comma && y.len() == 3 && (1..4).contains(&x.len()) && x != "0" && d == ',' { None } else { Some(d) }
            }
            _ => None,
        };
        let mut n: String = t.chars().filter_map(|c| if c.is_ascii_digit() { Some(c) } else if Some(c) == dec { Some('.') } else { None }).collect();
        // 2E3, 2e-3: exponentul; 2e singur ramane de doua ori e
        let sign = |c: Option<&char>| matches!(c, Some('-' | '−' | '+'));
        if !n.is_empty() && matches!(self.s.get(self.i), Some('e' | 'E')) && self.s.get(self.i + 1 + sign(self.s.get(self.i + 1)) as usize).is_some_and(|c| c.is_ascii_digit()) {
            n.push('e'); self.i += 1;
            if sign(self.s.get(self.i)) { if self.s[self.i] != '+' { n.push('-') } self.i += 1 }
            while let Some(c) = self.s.get(self.i).filter(|c| c.is_ascii_digit()) { n.push(*c); self.i += 1 }
        }
        Dec::read(&n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use num::{ONE, TWO};
    fn d(v: f64) -> Dec { Dec::of(v) }
    #[test]
    fn sums() {
        let t = |q, v: f64| { let g = calc(q, false).map_or(f64::NAN, |x| x.f()); assert!((g - v).abs() < 1e-9, "{q} = {g}, nu {v}") };
        t("2+3*4", 14.); t("(2+3)*4", 20.); t("2^10", 1024.); t("-3^2", -9.); t("2^-1", 0.5); t("10/4=", 2.5);
        t("150 + 20%", 180.); t("150-10%", 135.); t("20% of 80", 16.); t("50%", 0.5); t("10%+5%", 0.15); t("200*15%", 30.);
        t("1,5+1", 2.5); t("1.5+1", 2.5); t("1,250+1", 1251.); t("1.234,5+1", 1235.5); t("1,234.5+1", 1235.5); t("1,234,567+1", 1234568.);
        t("sqrt(16)+1", 5.); t("2pi", std::f64::consts::TAU); t("2(3+4)", 14.); t("6x7", 42.); t("3 × 4 ÷ 2", 6.); t("sin(30)", 0.5); t("5!", 120.); t("17 mod 5", 2.); t("2e3+1", 2001.);
        assert!((calc("1,250+1", true).unwrap().f() - 2.25).abs() < 1e-9);
        for q in ["discord", "12", "3.5", "2024-05", "0740-123-456", "a+b", "2+", "c++", "1/0", "mp3", "(2+3", "7-zip", "", "%", "5x", "1.2.3,4,5+1", "3e", "log2", "exp2", "e+1", "1e5", "cos2", "4k", "ps5", "abs3"] { assert_eq!(calc(q, false), None, "{q}") }
    }
    #[test]
    fn in_the_window() {
        let t = |q, v: f64| { let g = eval(q, How::default()).map(|x| x.0); assert!(g.is_ok_and(|g| (g.f() - v).abs() < 1e-9), "{q} = {g:?}, nu {v}") };
        t("2×(3+4", 14.); t("sin⁻¹(1)×2", std::f64::consts::PI); t("2e", 2. * std::f64::consts::E); t("2E3", 2000.); t("2E−3", 0.002); t("√16", 4.); t("√(2)²", 2.); t("∛(27)", 3.); t("3²+4²", 25.); t("2³", 8.);
        t("27 root 3", 3.); t("2^3^2", 512.); t("7 mod 4", 3.); t("(1+1)3", 6.); t("sin(0)²+cos(0)²", 1.); t("5", 5.); t("log₂(8)", 3.); t("log(1000)", 3.); t("ln(e)", 1.); t("007", 7.); t("abs(−3)", 3.); t("ceil(2.1)+floor(2.9)", 5.); t("3!!", 720.);
        t("5×−2", -10.); t("2π", std::f64::consts::TAU); t("50+10%", 55.); t("e^(2)", std::f64::consts::E.powi(2));
        for (q, b) in [("1÷0", Bad::Zero), ("√(−1)", Bad::Real), ("2+", Bad::Text), ("2.5!", Bad::Whole), ("10^10000", Bad::Big), (")", Bad::Text), ("3000!×3000!", Bad::Big), ("5 mod 0", Bad::Zero), ("", Bad::Text)] { assert_eq!(eval(q, How::default()).err(), Some(b), "{q}") }
        // adancimea nu darama programul
        assert_eq!(eval(&"(".repeat(1900), How::default()).err(), Some(Bad::Text)); assert_eq!(eval(&"−".repeat(1900), How::default()).err(), Some(Bad::Text)); assert_eq!(eval(&"√".repeat(1900), How::default()).err(), Some(Bad::Text));
        let third = ONE.div(3.into()).unwrap();
        assert_eq!(show(eval("0.3333333333333333×3", How { known: &[("0.3333333333333333".into(), third)], ..Default::default() }).unwrap().0, false, 16).1, "1");
    }
    #[test]
    fn shown() {
        assert_eq!(words(d(0.1).add(d(0.2)), false).1, "0.3");
        assert_eq!(words(d(1234567.5), true), ("1\u{2009}234\u{2009}567,5".into(), "1234567,5".into()));
        assert_eq!(words(d(-1024.), false), ("−1024".into(), "-1024".into()));
        assert_eq!(words(ONE.div(3.into()).unwrap(), false).1, "0.3333333333");
        assert_eq!(words(d(-0.), false).1, "0");
        assert_eq!(show(TWO.pow(100.into()).unwrap(), false, 16), ("1.267650600228229×10³⁰".into(), "1.267650600228229e30".into()));
        assert_eq!(show(Dec::read("1e-20").unwrap(), false, 16).0, "1×10⁻²⁰");
        assert_eq!(show(Dec::from(25).fact().unwrap(), false, 16).1, "15511210043330985984000000");
        assert_eq!(show(TWO.sqrt().unwrap(), false, 16).1, "1.414213562373095"); assert_eq!(show(Dec::read("0.00001").unwrap(), true, 16).1, "0,00001");
        // ce se copiaza se poate citi la loc
        for s in ["-1.5e-30", "123456.789", "-0.001", "9e5000"] { let v = Dec::read(s).unwrap(); assert_eq!(eval(&show(v, false, 30).1, How::default()).unwrap().0, v) }
    }
}
