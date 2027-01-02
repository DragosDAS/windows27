//! Socoteli scrise direct in cautare: "12*3,5", "150 + 20%", "20% of 80", "2^10", "(3+4)/2".

struct P<'a> { s: &'a [char], i: usize, comma: bool, ops: u32 }

/// Rezultatul, sau nimic daca textul nu e o socoteala. `comma`: virgula desparte zecimalele pe calculatorul asta.
pub fn calc(q: &str, comma: bool) -> Option<f64> {
    let s: Vec<char> = q.to_lowercase().replace(" of ", "*").chars().filter(|c| !c.is_whitespace()).collect();
    if !s.iter().any(|c| c.is_ascii_digit()) || s.len() > 200 { return None }
    let s = s.strip_suffix(&['=']).unwrap_or(&s);
    let mut p = P { s, i: 0, comma, ops: 0 };
    let (v, pc) = p.sum(0)?;
    (p.i == s.len() && p.ops > 0 && v.is_finite()).then_some(if pc { v / 100. } else { v })
}
/// (cum se vede, cum se copiaza)
pub fn words(v: f64, comma: bool) -> (String, String) {
    if v != 0. && !(1e-9..1e15).contains(&v.abs()) { let t = format!("{v:.6e}"); return (t.clone(), t) }
    // 15 cifre sigure, ca 0,1+0,2 sa dea 0,3
    let n = (14 - v.abs().max(1.).log10().floor() as i32).clamp(0, 10) as usize;
    let mut t = format!("{v:.n$}");
    if t.contains('.') { t = t.trim_end_matches('0').trim_end_matches('.').into() }
    if t == "-0" { t = "0".into() }
    let (a, b) = t.split_once('.').map_or((t.as_str(), None), |x| (x.0, Some(x.1)));
    let (sign, a) = a.strip_prefix('-').map_or(("", a), |a| ("-", a));
    let dot = if comma { "," } else { "." };
    let tail = b.map_or(String::new(), |b| format!("{dot}{b}"));
    let mut g = String::new();
    for (i, c) in a.chars().enumerate() { if i > 0 && (a.len() - i) % 3 == 0 && a.len() > 4 { g.push('\u{2009}') } g.push(c) }
    (format!("{sign}{g}{tail}"), format!("{sign}{a}{tail}"))
}
impl P<'_> {
    fn eat(&mut self, v: &[char]) -> Option<char> { let c = *self.s.get(self.i).filter(|c| v.contains(c))?; self.i += 1; Some(c) }
    /// (valoarea, e scrisa cu %)
    fn sum(&mut self, deep: u32) -> Option<(f64, bool)> {
        let (mut a, mut pc) = self.mul(deep)?;
        while let Some(o) = self.eat(&['+', '-', '−']) {
            self.ops += 1;
            let (b, q) = self.mul(deep)?;
            if pc && !q { a /= 100.; pc = false }
            // 150 + 20% inseamna inca o cincime din 150
            let b = if q && !pc { a * b / 100. } else { b };
            a = if o == '+' { a + b } else { a - b };
        }
        Some((a, pc))
    }
    fn mul(&mut self, deep: u32) -> Option<(f64, bool)> {
        let (mut a, mut pc) = self.pow(deep)?;
        loop {
            let o = match self.eat(&['*', '×', 'x', '/', '÷']) { Some(o) => o, None if matches!(self.s.get(self.i), Some('(' | 'p' | 's')) => '*', None => return Some((a, pc)) };
            self.ops += 1;
            let (b, q) = self.pow(deep)?;
            let b = if q { b / 100. } else { b };
            if pc { a /= 100.; pc = false }
            a = if matches!(o, '/' | '÷') { a / b } else { a * b };
        }
    }
    fn pow(&mut self, deep: u32) -> Option<(f64, bool)> {
        if deep > 40 { return None }
        if let Some(c) = self.eat(&['-', '−', '+']) { let (v, q) = self.pow(deep + 1)?; return Some((if c == '+' { v } else { -v }, q)) }
        let a = self.atom(deep)?;
        if self.eat(&['^']).is_some() { self.ops += 1; let (b, q) = self.pow(deep + 1)?; return Some((a.powf(if q { b / 100. } else { b }), false)) }
        let pc = self.eat(&['%']).is_some();
        if pc { self.ops += 1 }
        Some((a, pc))
    }
    fn atom(&mut self, deep: u32) -> Option<f64> {
        if self.eat(&['(']).is_some() {
            let (v, q) = self.sum(deep + 1)?;
            self.eat(&[')'])?;
            return Some(if q { v / 100. } else { v });
        }
        for (n, k) in [("sqrt", 0), ("pi", 1)] {
            if self.s[self.i..].starts_with(&n.chars().collect::<Vec<_>>()) {
                self.i += n.len(); self.ops += 1;
                return if k == 1 { Some(std::f64::consts::PI) } else { Some(self.atom(deep + 1)?.sqrt()) };
            }
        }
        self.number()
    }
    fn number(&mut self) -> Option<f64> {
        let a = self.i;
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || matches!(c, '.' | ',')) { self.i += 1 }
        let t: String = self.s[a..self.i].iter().collect();
        // 2024-05 si 0740-123 sunt nume si telefoane, nu scaderi
        if t.len() > 1 && t.starts_with('0') && t.as_bytes()[1].is_ascii_digit() { return None }
        let (dots, commas) = (t.matches('.').count(), t.matches(',').count());
        // cine desparte zecimalele: ultimul semn, daca sunt amandoua; unul repetat desparte miile
        let dec = match (dots, commas) {
            (0, 0) => None,
            (1.., 1..) => { let d = if t.rfind('.') > t.rfind(',') { '.' } else { ',' }; if t.matches(d).count() > 1 { return None } Some(d) }
            (1, 0) | (0, 1) => {
                let d = if dots == 1 { '.' } else { ',' };
                let (x, y) = t.split_once(d)?;
                // "1,250": mii sau zecimale, dupa cum scrie Windows numerele
                if (d == ',') != self.comma && y.len() == 3 && (1..4).contains(&x.len()) && x != "0" && d == ',' { None } else { Some(d) }
            }
            _ => None,
        };
        let n: String = t.chars().filter_map(|c| if c.is_ascii_digit() { Some(c) } else if Some(c) == dec { Some('.') } else { None }).collect();
        n.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sums() {
        let t = |q, v: f64| { let g = calc(q, false).unwrap_or(f64::NAN); assert!((g - v).abs() < 1e-9, "{q} = {g}, nu {v}") };
        t("2+3*4", 14.); t("(2+3)*4", 20.); t("2^10", 1024.); t("-3^2", -9.); t("2^-1", 0.5); t("10/4=", 2.5);
        t("150 + 20%", 180.); t("150-10%", 135.); t("20% of 80", 16.); t("50%", 0.5); t("10%+5%", 0.15); t("200*15%", 30.);
        t("1,5+1", 2.5); t("1.5+1", 2.5); t("1,250+1", 1251.); t("1.234,5+1", 1235.5); t("1,234.5+1", 1235.5); t("1,234,567+1", 1234568.);
        t("sqrt(16)+1", 5.); t("2pi", std::f64::consts::TAU); t("2(3+4)", 14.); t("6x7", 42.); t("3 × 4 ÷ 2", 6.);
        assert!((calc("1,250+1", true).unwrap() - 2.25).abs() < 1e-9);
        for q in ["discord", "12", "3.5", "2024-05", "0740-123-456", "a+b", "2+", "c++", "1/0", "mp3", "(2+3", "7-zip", "", "%", "5x", "1.2.3,4,5+1"] { assert_eq!(calc(q, false), None, "{q}") }
    }
    #[test]
    fn shown() {
        assert_eq!(words(0.1 + 0.2, false).1, "0.3");
        assert_eq!(words(1234567.5, true), ("1\u{2009}234\u{2009}567,5".into(), "1234567,5".into()));
        assert_eq!(words(-1024., false).0, "-1024");
        assert_eq!(words(1. / 3., false).1, "0.3333333333");
        assert_eq!(words(-0., false).1, "0");
    }
}
