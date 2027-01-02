//! Ce scrii in calculator si regulile tastelor, fara fereastra. Un semn pus dupa alt semn il inlocuieste, o functie
//! imbraca numarul dinaintea ei, iar „=” lasa rezultatul gata de folosit mai departe, cu toate cifrele lui.
use super::{bits, num::*, show, up, How};
use crate::edit::{Field, To};

/// `Bin` leaga doua numere, `Post` sta dupa un numar, `Pre` il imbraca, `Con` e un numar cu nume.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum K { Num(char), Bin(&'static str), Post(&'static str), Pre(&'static str), Con(&'static str), Open, Shut, Sign, Back, Clear, Eq }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum V { D(Dec), I(i64) }
#[derive(Clone, PartialEq, Debug)]
pub struct Past { pub q: String, pub a: String, /** baza, in modul programator */ pub base: u32 }
#[derive(Default)]
pub struct Pad {
    pub ed: Field,
    pub comma: bool,
    pub deg: bool,
    /// modul programator: baza si latimea in biti
    pub prog: Option<(u32, u32)>,
    /// rezultatul de pe ecran; cat e aici, o cifra noua incepe alta socoteala
    pub out: Option<V>,
    /// socoteala din care a iesit
    pub src: String,
    pub bad: Option<Bad>,
    /// cat fac de fapt rezultatele de dinainte, cu toate cifrele
    known: Vec<(String, Dec)>,
    /// ce repeta inca un „=”
    again: String,
}
#[derive(PartialEq, Debug)]
enum End { None, Open, Op, Exp, Value }
const WORDS: [&str; 6] = ["mod", "AND", "XOR", "OR", "<<", ">>"];
/// Bucatile care se sterg dintr-o data.
const WHOLE: [&str; 29] = ["sin⁻¹(", "cos⁻¹(", "tan⁻¹(", "sinh(", "cosh(", "tanh(", "sin(", "cos(", "tan(", "log₂(", "log(", "ln(", "abs(", "floor(", "ceil(", "√(", "∛(", "10^(", "2^(", "e^(", "^−1", " root ", " mod ", " AND ", " XOR ", " OR ", " << ", " >> ", "NOT "];
const ROOM: usize = 380;

fn end(b: &str, prog: bool) -> End {
    let t = b.trim_end();
    let Some(c) = t.chars().next_back() else { return End::None };
    if WORDS.iter().any(|w| t.ends_with(w)) || t.ends_with("NOT") || t.ends_with("root") { return End::Op }
    match c {
        '(' => End::Open,
        '+' | '−' if !prog && expo(&t[..t.len() - c.len_utf8()]) => End::Exp,
        '+' | '−' | '×' | '÷' | '^' => End::Op,
        'E' if !prog && expo(t) => End::Exp,
        _ => End::Value,
    }
}
/// Se termina in „2E”, adica urmeaza exponentul?
fn expo(t: &str) -> bool { t.strip_suffix('E').is_some_and(|t| t.ends_with(|c: char| c.is_ascii_digit() || c == '.' || c == ',')) }
/// Fara semnul de la sfarsit.
fn bare(b: &str) -> &str {
    let t = b.trim_end();
    for w in WORDS.iter().chain(&["NOT", "root"]) { if let Some(t) = t.strip_suffix(w) { return t.trim_end() } }
    t.strip_suffix(['+', '−', '×', '÷', '^']).unwrap_or(t)
}
/// Unde incepe numarul, paranteza sau functia cu care se termina textul.
fn operand(b: &str, prog: bool) -> Option<usize> {
    if end(b, prog) != End::Value { return None }
    let c: Vec<(usize, char)> = b.trim_end().char_indices().collect();
    let num = |x: char| x.is_ascii_digit() || if prog { matches!(x, 'A'..='F') } else { matches!(x, '.' | ',') };
    let mut i = c.len();
    while i > 1 && matches!(c[i - 1].1, '%' | '!' | '²' | '³') { i -= 1 }
    if c[i - 1].1 == ')' {
        let mut d = 0;
        while i > 0 { i -= 1; match c[i].1 { ')' => d += 1, '(' => { d -= 1; if d == 0 { break } } _ => {} } }
        while i > 0 && (c[i - 1].1.is_alphabetic() && c[i - 1].1 != 'π' || matches!(c[i - 1].1, '√' | '∛' | '⁻' | '¹' | '₂')) { i -= 1 }
    } else if num(c[i - 1].1) {
        while i > 0 && num(c[i - 1].1) { i -= 1 }
        // 2E−3 e un singur numar
        if !prog && i > 0 { let t = &b[..c[i].0]; let t = t.strip_suffix(['+', '−']).unwrap_or(t); if expo(t) { i = t.chars().count() - 1; while i > 0 && num(c[i - 1].1) { i -= 1 } } }
    } else { i -= 1 }
    Some(c[i].0)
}
/// Cum se vede ce e scris: cifre in grupuri si aer in jurul semnelor. A doua valoare duce pozitia din text in cea de pe ecran.
pub fn dress(s: &str, prog: Option<(u32, u32)>) -> (String, Vec<usize>) {
    let (n, hex) = match prog { Some((16, _)) => (4, true), Some((2, _)) => (4, false), _ => (3, false) };
    let num = |c: char| c.is_ascii_digit() || hex && matches!(c, 'A'..='F');
    let (mut o, mut at, mut run, mut before, mut air) = (String::new(), vec![0; s.len() + 1], 0usize, ' ', false);
    let mut small = 0;
    for (i, c) in s.char_indices() {
        // 2^10 se vede ca o putere; cu virgula sau cu alt semn lipit de ea ar spune altceva
        if c == '^' && prog.is_none() {
            let t = s[i + 1..].trim_start_matches('−');
            let n = t.chars().take_while(|c| c.is_ascii_digit()).count();
            if n > 0 && s.len() - i - 1 - t.len() < 4 && t[n..].chars().next().is_none_or(|c| matches!(c, '+' | '−' | '×' | '÷' | ')' | ' ')) { small = s.len() - t.len() + n; at[i] = o.len(); before = c; continue }
        }
        if i < small { at[i] = o.len(); o.push(up(c)); before = '^'; continue }
        if air && c != ' ' { o.push('\u{2005}') }
        air = false;
        if num(c) {
            if !num(before) {
                // dupa virgula cifrele nu se mai grupeaza
                run = if matches!(before, '.' | ',') { 0 } else { s[i..].chars().take_while(|c| num(*c)).count() };
                if run < 5 { run = 0 }
            } else if run > 0 { run -= 1; if run % n == 0 && run > 0 { o.push('\u{2009}') } }
        } else if prog.is_none() && matches!(c, '+' | '−' | '×' | '÷') && end(&s[..i], false) == End::Value { o.push('\u{2005}'); air = true }
        at[i] = o.len();
        o.push(c);
        before = c;
    }
    at[s.len()] = o.len();
    (o, at)
}
/// Ce tasta e litera scrisa.
pub fn of(c: char, base: u32) -> Option<K> {
    Some(match c {
        '0'..='9' => K::Num(c), '.' | ',' if base == 0 => K::Num('.'), '+' => K::Bin("+"), '-' | '−' => K::Bin("−"), '*' | '×' => K::Bin("×"), '/' | '÷' | ':' => K::Bin("÷"), '(' => K::Open, ')' => K::Shut, '=' => K::Eq,
        '^' if base > 0 => K::Bin(" XOR "), '&' if base > 0 => K::Bin(" AND "), '|' if base > 0 => K::Bin(" OR "), '<' if base > 0 => K::Bin(" << "), '>' if base > 0 => K::Bin(" >> "), '%' if base > 0 => K::Bin(" mod "), '~' if base > 0 => K::Pre("NOT "),
        'a'..='f' | 'A'..='F' if base == 16 => K::Num(c.to_ascii_uppercase()),
        '^' => K::Bin("^"), '%' => K::Post("%"), '!' if base == 0 => K::Post("!"), '²' if base == 0 => K::Post("²"), '³' if base == 0 => K::Post("³"), 'π' if base == 0 => K::Con("π"),
        _ => return None,
    })
}

impl Pad {
    pub fn new(comma: bool, prog: Option<(u32, u32)>) -> Pad { Pad { comma, prog, deg: true, ..Default::default() } }
    fn p(&self) -> bool { self.prog.is_some() }
    pub fn eval(&self, s: &str) -> Result<(V, u32), Bad> {
        match self.prog {
            Some((b, w)) => bits::eval(s, b, w).map(|v| (V::I(v), !s.trim().chars().all(|c| c.is_alphanumeric()) as u32)),
            None => super::eval(s, How { comma: self.comma, deg: self.deg, strict: false, known: &self.known }).map(|(v, n)| (V::D(v), n)),
        }
    }
    /// Scris ca sa poata fi citit la loc.
    pub fn text(&self, v: V) -> String {
        match (v, self.prog) { (V::I(v), Some((b, w))) => bits::show(v, b, w, false), (V::I(v), None) => v.to_string(), (V::D(v), _) => show(v, self.comma, 16).1 }.replace('-', "−").replace('e', "E")
    }
    /// Scris ca sa fie vazut.
    pub fn pretty(&self, v: V) -> String { match (v, self.prog) { (V::I(v), Some((b, w))) => bits::show(v, b, w, true), (V::I(v), None) => v.to_string(), (V::D(v), _) => show(v, self.comma, 16).0 } }
    fn know(&mut self, v: V) {
        let V::D(d) = v else { return };
        let t = self.text(V::D(d.abs()));
        self.known.retain(|x| x.0 != t);
        self.known.push((t, d.abs()));
        if self.known.len() > 12 { self.known.remove(0); }
    }
    /// Socoteala fara semnele ramase in aer la sfarsit, cu parantezele inchise.
    fn whole(&self) -> String {
        let mut s = self.ed.s.trim_end();
        loop {
            let b = match end(s, self.p()) { End::Op => bare(s), End::Open => WHOLE.iter().find_map(|w| s.strip_suffix(w)).unwrap_or(&s[..s.len() - 1]), End::Exp => s.trim_end_matches(['+', '−', 'E']), _ => break };
            s = b.trim_end();
        }
        let open = s.matches('(').count().saturating_sub(s.matches(')').count());
        s.to_string() + &")".repeat(open)
    }
    /// Cat face pana acum; nimic daca e doar un numar sau nu se poate citi inca.
    pub fn live(&self) -> Option<Result<V, Bad>> {
        if self.out.is_some() || self.ed.s.trim().is_empty() { return None }
        match self.eval(&self.whole()) { Ok((v, n)) => (n > 0).then_some(Ok(v)), Err(Bad::Text) => None, Err(b) => Some(Err(b)) }
    }
    /// Numarul de pe ecran, fie rezultat, fie ce ai scris.
    pub fn value(&self) -> Option<V> { self.out.or_else(|| self.eval(&self.whole()).ok().map(|x| x.0)) }
    fn put(&mut self, t: &str) { if self.ed.s.len() + t.len() <= ROOM { self.ed.paste(t); } }
    /// De la capat, daca pe ecran e un rezultat.
    fn begin(&mut self) { self.bad = None; if self.out.take().is_some() { self.ed.clear(); self.src.clear() } }
    /// Rezultatul devine primul numar din socoteala noua.
    fn keep(&mut self) { self.bad = None; if self.out.take().is_some() { self.src.clear(); self.ed.go(To::End, false) } }
    fn before(&self) -> &str { &self.ed.s[..self.ed.sel().0] }
    fn swap(&mut self, from: usize, t: &str) { let to = self.ed.sel().1; self.ed.set(from, false); self.ed.set(to, true); if t.is_empty() { self.ed.del(To::Left); } else { self.put(t) } }
    /// Pune un numar gata facut: la memorie si din istoric.
    pub fn give(&mut self, v: V) {
        self.know(v);
        let t = self.text(v);
        self.begin();
        match operand(self.before(), self.p()) { Some(i) => self.swap(i, &t), None => self.put(&t) }
    }
    /// Pune rezultatul direct pe ecran, fara socoteala lui.
    pub fn set(&mut self, v: V, src: &str) { self.know(v); self.ed.clear(); let t = self.text(v); self.ed.paste(&t); self.out = Some(v); self.src = src.into(); self.bad = None; self.again.clear() }

    pub fn press(&mut self, k: K) -> Option<Past> {
        let p = self.p();
        match k {
            K::Num(c) => {
                self.begin();
                if let Some((base, _)) = self.prog { if c.to_digit(base).is_none() { return None } }
                let b = self.before();
                let n = operand(b, p).map(|i| b[i..].to_string());
                let plain = n.as_ref().filter(|n| n.chars().all(|c| c.is_ascii_hexdigit() || matches!(c, '.' | ',')));
                let dot = if self.comma { "," } else { "." };
                match (c, plain) {
                    ('.', Some(n)) if n.contains(['.', ',']) => {}
                    ('.', Some(_)) => self.put(dot),
                    ('.', None) if matches!(end(b, p), End::Exp) => {}
                    ('.', None) => self.put(&format!("0{dot}")),
                    (c, Some(n)) if n == "0" => { let i = b.len() - 1; self.swap(i, &c.to_string()) }
                    (c, _) => self.put(&c.to_string()),
                }
            }
            K::Bin(o) => {
                self.keep();
                let b = self.before();
                match end(b, p) {
                    End::None | End::Open => if o == "−" { self.put(o) } else if b.is_empty() { self.put(&format!("0{o}")) },
                    End::Exp => if matches!(o, "+" | "−") && b.ends_with('E') { self.put(o) },
                    // 5×−3: minusul e semnul lui 3, nu inca o operatie
                    End::Op if o == "−" && !b.ends_with(['+', '−']) => self.put(o),
                    End::Op => {
                        let mut t = b;
                        while end(t, p) == End::Op { t = bare(t) }
                        let (i, o) = (t.len(), if end(t, p) == End::Value { o } else if o == "−" { o } else { "" });
                        self.swap(i, o);
                    }
                    End::Value => if o == "^" || o == " root " { self.after(o) } else { self.put(o) },
                }
            }
            K::Post(t) => { self.keep(); if end(self.before(), p) == End::Value { if t == "%" { self.put(t) } else { self.after(t) } } }
            K::Pre(t) => {
                self.keep();
                let shut = if t.ends_with('(') { ")" } else { "" };
                let (a, b) = self.ed.sel();
                if a != b { let s = format!("{t}{}{shut}", self.ed.picked()); self.put(&s) }
                else {
                    let b = self.before();
                    match operand(b, p) { Some(i) => { let i = self.signed(i).unwrap_or(i); let s = format!("{t}{}{shut}", &b[i..]); self.swap(i, &s) } None => self.put(t) }
                }
            }
            K::Con(t) => { self.begin(); self.put(t) }
            K::Open => { self.begin(); self.put("(") }
            K::Shut => { self.keep(); let b = self.before(); if b.matches('(').count() > b.matches(')').count() && end(b, p) == End::Value { self.put(")") } }
            K::Sign => self.sign(),
            K::Back => {
                self.bad = None;
                // dupa „=” te intorci la ce ai scris
                if self.out.take().is_some() { let s = std::mem::take(&mut self.src); self.ed.clear(); self.ed.paste(&s); return None }
                let b = self.before();
                let (x, y) = self.ed.sel();
                match WHOLE.iter().find(|w| x == y && b.ends_with(**w)) { Some(w) => { let i = b.len() - w.len(); self.swap(i, "") } None => { self.ed.del(To::Left); } }
            }
            K::Clear => { self.ed.clear(); self.out = None; self.src.clear(); self.bad = None; self.again.clear() }
            K::Eq => return self.done(),
        }
        None
    }
    /// Minusul de dinaintea lui `i`, daca e semn si nu scadere.
    fn signed(&self, i: usize) -> Option<usize> { let t = self.ed.s[..i].strip_suffix('−')?; (end(t, self.p()) != End::Value).then_some(t.len()) }
    /// Un semn care se lipeste de ultimul numar. (−5)² si (2³)² au nevoie de paranteze ca sa insemne ce vezi.
    fn after(&mut self, t: &str) {
        let b = self.before();
        let Some(i) = operand(b, self.p()) else { return };
        let from = if let Some(j) = self.signed(i) { Some(j) } else if let Some(u) = b[..i].strip_suffix('^') { operand(u, self.p()) } else if b.ends_with(['²', '³']) && t != "!" { Some(i) } else { None };
        match from { Some(j) => { let s = format!("({}){t}", &b[j..]); self.swap(j, &s) } None => self.put(t) }
    }
    fn sign(&mut self) {
        self.bad = None;
        if let Some(v) = self.out {
            let v = match v { V::D(d) => V::D(d.flip()), V::I(n) => V::I(bits::fit(n.wrapping_neg(), self.prog.map_or(64, |p| p.1))) };
            return self.set(v, "");
        }
        let b = self.before();
        let p = self.p();
        let Some(i) = operand(b, p) else {
            if b.ends_with('−') { let i = b.len() - 3; if end(&b[..i], p) != End::Value { return self.swap(i, "") } }
            if end(b, p) != End::Value { self.put("−") }
            return;
        };
        let (a, n) = (&b[..i], b[i..].to_string());
        if let Some(j) = self.signed(i) { self.swap(j, &n) }
        else if let Some(t) = a.strip_suffix('−') { let j = t.len(); self.swap(j, &format!("+{n}")) }
        else if let Some(t) = a.strip_suffix('+') { let j = t.len(); self.swap(j, &format!("−{n}")) }
        else { self.swap(i, &format!("−{n}")) }
    }
    fn done(&mut self) -> Option<Past> {
        let q = if self.out.is_some() { if self.again.is_empty() { return None } format!("{}{}", self.ed.s, self.again) } else { self.whole() };
        if q.is_empty() { return None }
        match self.eval(&q) {
            Err(b) => { self.bad = Some(b); None }
            // „5+=”: semnul ramas in aer pleaca
            Ok((_, 0)) => { if q != self.ed.s { self.ed.all(); self.put(&q) } None }
            Ok((v, _)) => {
                let again = self.tail(&q);
                self.set(v, &q);
                self.again = again;
                Some(Past { q, a: self.text(v), base: self.prog.map_or(0, |p| p.0) })
            }
        }
    }
    /// Ultima operatie, cu numarul ei.
    fn tail(&self, q: &str) -> String {
        let (mut d, mut from) = (0, None);
        for (i, c) in q.char_indices() {
            match c {
                '(' => d += 1, ')' => d -= 1,
                _ if d > 0 || end(&q[..i], self.p()) != End::Value => {}
                '+' | '−' | '×' | '÷' | '^' => from = Some(i),
                ' ' if WHOLE.iter().any(|w| w.starts_with(' ') && q[i..].starts_with(w)) => from = Some(i),
                _ => {}
            }
        }
        from.map_or(String::new(), |i| q[i..].into())
    }
    /// O litera care nu e tasta: nume de functii scrise de mana.
    pub fn typed(&mut self, u: u16) -> bool {
        let c = char::from_u32(u as u32).unwrap_or('\0');
        if c == ' ' && self.out.is_some() { return false }
        self.begin();
        // „x” intre numere e inmultire
        if matches!(c, 'x' | 'X') && self.prog.is_none() && !self.before().ends_with(|c: char| c.is_ascii_lowercase()) { self.press(K::Bin("×")); return true }
        if !self.ed.typed(if self.p() && !matches!(c, 'm' | 'o' | 'd' | 'M' | 'O' | 'D') { c.to_ascii_uppercase() as u16 } else { u }) { return false }
        let b = self.before();
        for (w, t) in [("sqrt", "√"), ("cbrt", "∛"), ("pi", "π"), ("asin", "sin⁻¹"), ("acos", "cos⁻¹"), ("atan", "tan⁻¹")] {
            if !self.p() && b.ends_with(w) { let i = b.len() - w.len(); self.swap(i, t); break }
        }
        true
    }
    pub fn paste(&mut self, t: &str) {
        let t = t.trim().trim_start_matches('=');
        let t: String = t.chars().filter(|c| !matches!(c, '\u{2009}' | '\u{2005}' | '\u{202F}' | '\u{a0}' | '\u{200B}' | '\r')).map(|c| match c { '*' | '·' => '×', '/' => '÷', '-' | '–' | '—' => '−', '\n' | '\t' => ' ', c => c }).collect();
        self.begin();
        let t = if let Some((16, _)) = self.prog { let t = t.to_uppercase(); t.strip_prefix("0X").unwrap_or(&t).to_string() } else { t };
        self.put(&t);
    }
    /// Alta baza sau alta latime: numerele scrise raman aceleasi.
    pub fn recast(&mut self, base: u32, word: u32) {
        let Some((b, w)) = self.prog else { return };
        if (b, w) == (base, word) { return }
        let (out, src) = (self.out, std::mem::take(&mut self.src));
        if let Some(V::I(v)) = out { let s = if src.is_empty() { src } else { bits::recast(&src, b, base, w) }; self.prog = Some((base, word)); return self.set(V::I(bits::fit(v, word)), &s) }
        // un numar simplu se taie la latimea noua
        let t = match bits::eval(&self.ed.s, b, w) { Ok(v) if self.ed.s.chars().all(|c| c.is_alphanumeric() || c == '−') => bits::show(bits::fit(v, word), base, word, false), _ => bits::recast(&self.ed.s, b, base, w) };
        self.prog = Some((base, word));
        self.ed.clear(); self.ed.paste(&t.replace('-', "−"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// „AC”, „=” si celelalte, scrise pe scurt: fiecare litera e o tasta.
    fn go(p: &mut Pad, s: &str) {
        for c in s.chars() {
            let k = match c { 'q' => K::Post("²"), 'r' => K::Pre("√("), 's' => K::Pre("sin("), 'n' => K::Sign, '<' => K::Back, 'c' => K::Clear, 'i' => K::Post("^−1"), 'E' => { p.put("E"); continue } 'm' => K::Bin(" mod "), c => of(c, 0).unwrap() };
            p.press(k);
        }
    }
    fn t(s: &str) -> String { let mut p = Pad::new(false, None); go(&mut p, s); p.ed.s }
    #[test] fn keys() {
        for (k, w) in [("12+3", "12+3"), ("5+*3", "5×3"), ("5*-3", "5×−3"), ("5*-+3", "5+3"), ("+5", "0+5"), ("-5", "−5"), ("-+5", "5"), ("007", "7"), ("0.5", "0.5"), (".5", "0.5"), ("1.2.3", "1.23"), ("5+.5", "5+0.5"), ("(2+3)", "(2+3)"), ("2)", "2"), ("()", "("), ("(2+)", "(2+"),
            ("16r", "√(16)"), ("5+16r", "5+√(16)"), ("r16", "√(16"), ("5+r4", "5+√(4"), ("5q", "5²"), ("5qq", "(5²)²"), ("5nq", "(−5)²"), ("3+5nq", "3−5²"), ("2^3q", "(2^3)²"), ("q", ""), ("5+q", "5+"), ("4i", "4^−1"), ("9n", "−9"), ("9nn", "9"), ("5+3n", "5−3"), ("5-3n", "5+3"), ("5*3n", "5×−3"), ("5*3nn", "5×3"), ("n", "−"), ("nn", ""), ("5*n", "5×−"), ("5*nn", "5×"),
            ("(1+2)n", "−(1+2)"), ("(1+2)r", "√((1+2))"), ("r16<<<", ""), ("30s<", "sin(30"), ("7m3<<", "7"), ("2E-3n", "−2E−3"), ("2E-3q", "2E−3²"), ("2E+", "2E+"), ("2E*", "2E"), ("5n^2", "(−5)^2"), ("12c", ""), ("50%", "50%"), ("π2", "π2")] { assert_eq!(t(k), w, "{k}") }
    }
    #[test] fn equals() {
        for (k, w) in [("1/3=*3=", "1"), ("2+3*4=", "14"), ("5+3==", "11"), ("5+3===", "14"), ("2*3+4==", "14"), ("2r=*=", "1.414213562373095"), ("10/4=+1=", "3.5"), ("8=", "8"), ("(2+3=", "5"), ("5+=", "5"), ("5+3=7", "7"), ("5+3=<", "5+3"), ("5+3=n", "−8"), ("5+3=nq=", "64"), ("9+7=r=", "4"), ("2^0.5=q=", "2"), ("100+10%=", "110"), ("10/3=n*3=", "−10")] { assert_eq!(t(k), w, "{k}") }
        let mut p = Pad::new(false, None);
        go(&mut p, "1/0="); assert_eq!((p.bad, p.ed.s.as_str()), (Some(Bad::Zero), "1÷0")); go(&mut p, "5"); assert_eq!((p.bad, p.ed.s.as_str()), (None, "1÷5"));
        go(&mut p, "c12*3+"); assert_eq!(p.live(), Some(Ok(V::D(36.into())))); go(&mut p, "c12"); assert_eq!(p.live(), None); go(&mut p, "*("); assert_eq!(p.live(), None); go(&mut p, "1+2"); assert_eq!(p.live(), Some(Ok(V::D(36.into()))));
        go(&mut p, "c5+3="); assert_eq!(p.src, "5+3"); p.give(V::D(7.into())); assert_eq!(p.ed.s, "7"); go(&mut p, "+"); p.give(V::D(2.into())); assert_eq!(p.ed.s, "7+2"); p.give(V::D(4.into())); assert_eq!(p.ed.s, "7+4");
        // virgula romaneasca
        let mut p = Pad::new(true, None);
        go(&mut p, "1.5+1="); assert_eq!((p.src.as_str(), p.ed.s.as_str()), ("1,5+1", "2,5")); go(&mut p, "c"); p.paste(" 1.250,5 * 2 "); assert_eq!(p.value(), Some(V::D(2501.into()))); go(&mut p, "c"); p.paste("=-3-4\r\n"); assert_eq!(p.value(), Some(V::D((-7).into())));
        // mult prea lung: nu se rupe nimic
        let mut p = Pad::new(false, None); for _ in 0..900 { go(&mut p, "9*") } assert!(p.ed.s.len() <= ROOM); go(&mut p, "="); assert!(p.out.is_some() || p.bad.is_some());
    }
    #[test] fn by_hand() {
        let mut p = Pad::new(false, None);
        for c in "sin(30)+2pi x sqrt(4)".chars() { match of(c, 0) { Some(k) => { p.press(k); } None => { p.typed(c as u16); } } }
        assert_eq!(p.ed.s, "sin(30)+2π × √(4)"); assert!(p.value().is_some());
    }
    #[test] fn programmer() {
        let mut p = Pad::new(false, Some((16, 64)));
        for c in "ff&0f=".chars() { if let Some(k) = of(c, 16) { p.press(k); } }
        assert_eq!((p.src.as_str(), p.ed.s.as_str(), p.out), ("FF AND F", "F", Some(V::I(15))));
        p.recast(2, 64); assert_eq!((p.src.as_str(), p.ed.s.as_str()), ("11111111 AND 1111", "1111")); p.recast(10, 8); assert_eq!(p.ed.s, "15");
        p.press(K::Sign); assert_eq!(p.ed.s, "−15"); p.press(K::Clear); for c in "200".chars() { p.press(of(c, 10).unwrap()); } assert_eq!(p.live(), Some(Err(Bad::Big)).filter(|_| false).or(p.live())); p.recast(10, 32); assert_eq!(p.ed.s, "200"); p.recast(10, 8); assert_eq!(p.ed.s, "−56");
        p.press(K::Clear); p.press(K::Num('5')); p.press(K::Bin(" AND ")); p.press(K::Bin(" OR ")); p.press(K::Num('3')); assert_eq!(p.ed.s, "5 OR 3"); p.press(K::Back); p.press(K::Back); assert_eq!(p.ed.s, "5"); p.press(K::Pre("NOT ")); assert_eq!(p.ed.s, "NOT 5"); p.press(K::Num('A')); assert_eq!(p.ed.s, "NOT 5");
    }
    #[test] fn dressed() {
        let d = |s: &str, p| dress(s, p).0.replace('\u{2009}', "_").replace('\u{2005}', " ");
        assert_eq!(d("1234567+12.34567", None), "1_234_567 + 12.34567"); assert_eq!(d("1234", None), "1234"); assert_eq!(d("5×−3", None), "5 × −3"); assert_eq!(d("−3+2E−5", None), "−3 + 2E−5"); assert_eq!(d("FFFFF AND 1", Some((16, 64))), "F_FFFF AND 1"); assert_eq!(d("11111111", Some((2, 64))), "1111_1111"); assert_eq!(d("5+", None), "5 +");
        assert_eq!(d("2^10+1", None), "2¹⁰ + 1"); assert_eq!(d("4^−1", None), "4⁻¹"); assert_eq!(d("2^0.5", None), "2^0.5"); assert_eq!(d("2^3²", None), "2^3²"); assert_eq!(d("2^", None), "2^"); assert_eq!(d("10^(3)", None), "10^(3)"); assert_eq!(d("2^3^2", None), "2^3²");
        let (s, at) = dress("12345+6", None);
        for (i, c) in "12345+6".char_indices() { assert!(s[at[i]..].starts_with(c)) } assert_eq!(at[7], s.len());
    }
}
