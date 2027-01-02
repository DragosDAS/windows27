//! Numere zecimale cu 34 de cifre. Cu numerele obisnuite ale procesorului, 0,1 + 0,2 nu da 0,3, iar 1/3*3 nu da 1.

/// De ce nu exista un rezultat.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Bad { /** neterminat sau scris gresit */ Text, Zero, Big, Real, Whole }
impl Bad {
    pub fn say(self) -> &'static str { match self { Bad::Text => "Something is missing", Bad::Zero => "Can't divide by zero", Bad::Big => "Too large", Bad::Real => "Not a real number", Bad::Whole => "Whole numbers only" } }
}
pub type Num = Result<Dec, Bad>;

/// `m` ori 10 la puterea `e`; `m` are cel mult 34 de cifre si nu se termina in zero.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Dec { m: i128, e: i32 }
const P: u32 = 34;
/// cel mai mare exponent, ca la Windows
const TOP: i32 = 9999;
const H: u128 = 100_000_000_000_000_000;
pub const ONE: Dec = Dec { m: 1, e: 0 };
pub const TWO: Dec = Dec { m: 2, e: 0 };
pub const PI: Dec = Dec { m: 3141592653589793238462643383279503, e: -33 };
pub const E: Dec = Dec { m: 2718281828459045235360287471352662, e: -33 };
const LN10: Dec = Dec { m: 2302585092994045684017991454684364, e: -33 };

fn long(u: u128) -> u32 { if u == 0 { 0 } else { u.ilog10() + 1 } }
/// Impartit la 10^n, rotunjit ca la scoala.
fn cut(m: i128, n: u32) -> i128 { if n > 38 { return 0 } let p = 10i128.pow(n); let (q, r) = (m / p, m % p); if r.abs() >= p - r.abs() { q + m.signum() } else { q } }

impl From<i64> for Dec { fn from(v: i64) -> Dec { Dec::new(v as i128, 0) } }
impl Dec {
    pub fn new(m: i128, e: i32) -> Dec { Dec { m, e }.near(P) }
    /// Rotunjit la `n` cifre.
    pub fn near(self, n: u32) -> Dec {
        let Dec { mut m, mut e } = self;
        let d = long(m.unsigned_abs());
        if d > n { m = cut(m, d - n); e += (d - n) as i32 }
        if m == 0 { return Dec::default() }
        while m % 10 == 0 { m /= 10; e += 1 }
        Dec { m, e }
    }
    /// Rotunjit la `n` zecimale.
    pub fn places(self, n: i32) -> Dec { if -self.e <= n { self } else { Dec::new(cut(self.m, (-self.e - n) as u32), -n) } }
    pub fn read(s: &str) -> Option<Dec> {
        let (s, x) = match s.find(['e', 'E']) { Some(i) => (&s[..i], s[i + 1..].parse::<i32>().ok()?), None => (s, 0) };
        let (neg, s) = s.strip_prefix('-').map_or((false, s), |s| (true, s));
        let (mut m, mut e, mut dot, mut any) = (0i128, x, false, false);
        for c in s.chars() {
            match c {
                '.' if !dot => dot = true,
                '0'..='9' => { any = true; if long(m as u128) < 37 { m = m * 10 + (c as u8 - b'0') as i128; if dot { e = e.checked_sub(1)? } } else if !dot { e = e.checked_add(1)? } }
                _ => return None,
            }
        }
        any.then(|| Dec::new(if neg { -m } else { m }, e))
    }
    pub fn of(f: f64) -> Dec { Dec::read(&format!("{f:e}")).unwrap_or_default() }
    pub fn f(self) -> f64 { format!("{}e{}", self.m, self.e).parse().unwrap_or(f64::NAN) }
    pub fn zero(self) -> bool { self.m == 0 }
    pub fn neg(self) -> bool { self.m < 0 }
    pub fn flip(self) -> Dec { Dec { m: -self.m, e: self.e } }
    pub fn abs(self) -> Dec { Dec { m: self.m.abs(), e: self.e } }
    /// Exponentul scrierii stiintifice: 1234 are 3.
    pub fn exp10(self) -> i32 { long(self.m.unsigned_abs()) as i32 - 1 + self.e }
    pub fn whole(self) -> bool { self.e >= 0 }
    fn up(self, n: i32) -> Dec { if self.m == 0 { self } else { Dec { m: self.m, e: self.e + n } } }
    /// Cifrele si exponentul lor, pentru scris.
    pub fn parts(self) -> (bool, String, i32) { (self.m < 0, self.m.unsigned_abs().to_string(), self.e) }
    pub fn int(self) -> Option<i128> { if self.e < 0 || self.exp10() > 37 { None } else { Some(self.m * 10i128.pow(self.e as u32)) } }
    /// Ce e prea mare nu se mai poate scrie; ce e prea mic e zero.
    pub fn ok(self) -> Num { if self.exp10() > TOP { Err(Bad::Big) } else if self.exp10() < -TOP { Ok(Dec::default()) } else { Ok(self) } }

    pub fn add(self, b: Dec) -> Dec {
        if self.m == 0 { return b } if b.m == 0 { return self }
        let (x, y) = if self.e >= b.e { (self, b) } else { (b, self) };
        let s = ((x.e - y.e) as u32).min(37 - long(x.m.unsigned_abs()));
        let e = x.e - s as i32;
        Dec::new(x.m * 10i128.pow(s) + cut(y.m, (e - y.e) as u32), e)
    }
    pub fn sub(self, b: Dec) -> Dec { self.add(b.flip()) }
    pub fn mul(self, b: Dec) -> Dec {
        let (x, y) = (self.m.unsigned_abs(), b.m.unsigned_abs());
        let (x1, x0, y1, y0) = (x / H, x % H, y / H, y % H);
        // tot produsul are pana la 68 de cifre: `hi` ori 10^34, plus `lo`
        let a = x0 * y0;
        let c = x1 * y0 + x0 * y1 + a / H;
        let (hi, lo) = (x1 * y1 + c / H, c % H * H + a % H);
        let k = (37 - long(hi)).min(34);
        let (m, e) = if hi == 0 { (lo, 0) } else { (hi * 10u128.pow(k) + lo / 10u128.pow(34 - k), 34 - k as i32) };
        let d = Dec::new(m as i128, self.e + b.e + e);
        if (self.m < 0) != (b.m < 0) { d.flip() } else { d }
    }
    pub fn div(self, b: Dec) -> Num {
        if b.m == 0 { return Err(Bad::Zero) }
        let (x, y) = (self.m.unsigned_abs(), b.m.unsigned_abs());
        let (mut q, mut r, mut e) = (x / y, x % y, self.e - b.e);
        while r != 0 && long(q) < 36 { r *= 10; q = q * 10 + r / y; r %= y; e -= 1 }
        let d = Dec::new(q as i128, e);
        Ok(if (self.m < 0) != (b.m < 0) { d.flip() } else { d })
    }
    /// Impartit la un numar despre care stim ca nu e zero.
    fn by(self, b: Dec) -> Dec { self.div(b).unwrap_or_default() }
    pub fn trunc(self) -> Dec { if self.e >= 0 { self } else if -self.e > 38 { Dec::default() } else { Dec::new(self.m / 10i128.pow(-self.e as u32), 0) } }
    pub fn floor(self) -> Dec { let t = self.trunc(); if self.m < 0 && t != self { t.sub(ONE) } else { t } }
    pub fn round(self) -> Dec { self.places(0) }
    /// Restul are semnul impartitorului: -7 mod 3 e 2.
    pub fn rem(self, b: Dec) -> Num { Ok(self.sub(b.mul(self.div(b)?.floor()))) }

    // ---------- functii ----------
    /// Ultimele cifre ale unei serii nu sunt sigure; fara ele, log2(8) e chiar 3.
    fn snap(self) -> Dec { self.near(31) }
    pub fn sqrt(self) -> Num {
        if self.m < 0 { return Err(Bad::Real) }
        if self.m == 0 { return Ok(self) }
        let k = self.exp10().div_euclid(2);
        let s = self.up(-2 * k);
        let mut y = Dec::of(s.f().sqrt());
        for _ in 0..2 { y = y.add(s.by(y)).mul(Dec { m: 5, e: -1 }) }
        Ok(y.near(33).up(k))
    }
    pub fn cbrt(self) -> Dec {
        if self.m == 0 { return self }
        let k = self.exp10().div_euclid(3);
        let s = self.up(-3 * k);
        let mut y = Dec::of(s.f().cbrt());
        for _ in 0..2 { y = y.sub(y.mul(y).mul(y).sub(s).by(y.mul(y).mul(3.into()))) }
        y.near(32).up(k)
    }
    fn exp_raw(self) -> Dec {
        let k = self.by(LN10).round();
        // restul e mic, iar injumatatit de 8 ori seria se termina repede
        let r = self.sub(k.mul(LN10)).mul(Dec { m: 390625, e: -8 });
        let (mut t, mut y, mut n) = (r, r, 2);
        while t.m != 0 && t.exp10() > y.exp10() - 37 { t = t.mul(r).by(n.into()); y = y.add(t); n += 1 }
        for _ in 0..8 { y = y.mul(y.add(TWO)) }
        y.add(ONE).up(k.int().unwrap_or(0) as i32)
    }
    pub fn exp(self) -> Num {
        if self.f() > 23100. { return Err(Bad::Big) }
        if self.f() < -23100. { return Ok(Dec::default()) }
        self.exp_raw().snap().ok()
    }
    fn ln_raw(self) -> (Dec, i32) {
        let d = self.exp10();
        let m = self.up(-d);
        let mut y = Dec::of(m.f().ln());
        for _ in 0..2 { let x = y.exp_raw(); y = y.add(m.sub(x).mul(TWO).by(m.add(x))) }
        (y, d)
    }
    pub fn ln(self) -> Num { if self.m <= 0 { return Err(Bad::Real) } let (y, d) = self.ln_raw(); Ok(y.add(LN10.mul((d as i64).into())).snap()) }
    pub fn log10(self) -> Num { if self.m <= 0 { return Err(Bad::Real) } let (y, d) = self.ln_raw(); Ok(y.by(LN10).add((d as i64).into()).snap()) }
    pub fn log2(self) -> Num { if self.m <= 0 { return Err(Bad::Real) } let (y, d) = self.ln_raw(); Ok(y.add(LN10.mul((d as i64).into())).by(TWO.ln_raw().0).near(30)) }
    /// Sinusul si cosinusul, pentru un unghi in grade sau in radiani.
    fn turn(self, deg: bool) -> (Dec, Dec) {
        // pana la cel mai apropiat sfert de cerc
        let (k, r) = if deg {
            let x = self.rem(360.into()).unwrap_or_default();
            let k = x.by(90.into()).round();
            (k, x.sub(k.mul(90.into())).mul(PI).by(180.into()))
        } else {
            let x = self.mul(TWO);
            let k = x.by(PI).round();
            let r = x.sub(k.mul(PI));
            (k, if r.m != 0 && r.exp10() < x.exp10().max(0) - 31 { Dec::default() } else { r.by(TWO) })
        };
        let sq = r.mul(r).flip();
        let run = |first: Dec, from: i64| { let (mut t, mut y, mut n) = (first, first, from); while t.m != 0 && t.exp10() > -40 { t = t.mul(sq).by((n * (n + 1)).into()); y = y.add(t); n += 2 } y };
        let (s, c) = (run(r, 2).snap(), run(ONE, 1).snap());
        match k.rem(4.into()).ok().and_then(|k| k.int()) { Some(1) => (c, s.flip()), Some(2) => (s.flip(), c.flip()), Some(3) => (c.flip(), s), _ => (s, c) }
    }
    pub fn sin(self, deg: bool) -> Num { self.arc(deg)?; Ok(self.turn(deg).0) }
    pub fn cos(self, deg: bool) -> Num { self.arc(deg)?; Ok(self.turn(deg).1) }
    pub fn tan(self, deg: bool) -> Num { self.arc(deg)?; let (s, c) = self.turn(deg); if c.m == 0 { Err(Bad::Real) } else { Ok(s.by(c).snap()) } }
    /// La unghiuri uriase nu mai ramane nicio cifra sigura.
    fn arc(self, _: bool) -> Result<(), Bad> { if self.exp10() > 25 { Err(Bad::Big) } else { Ok(()) } }
    fn atan_raw(self) -> Dec {
        // pentru numere mari: un sfert de cerc minus unghiul celalalt
        if self.exp10() > 0 { let h = PI.by(TWO).sub(ONE.by(self.abs()).atan_raw()); return if self.m < 0 { h.flip() } else { h } }
        let y = Dec::of(self.f().atan());
        let (s, c) = y.turn(false);
        let d = self.mul(c).sub(s).by(c.add(self.mul(s)));
        y.add(d)
    }
    fn angle(self, deg: bool) -> Dec { if deg { self.mul(180.into()).by(PI).snap() } else { self.snap() } }
    pub fn atan(self, deg: bool) -> Num { Ok(self.atan_raw().angle(deg)) }
    pub fn asin(self, deg: bool) -> Num {
        let c = ONE.sub(self.mul(self));
        if c.m < 0 { return Err(Bad::Real) }
        let q = if c.m == 0 { let h = PI.by(TWO); if self.m < 0 { h.flip() } else { h } } else { self.by(c.sqrt()?).atan_raw() };
        Ok(q.angle(deg))
    }
    pub fn acos(self, deg: bool) -> Num { Ok(if deg { Dec::from(90) } else { PI.by(TWO) }.sub(self.asin(deg)?).snap()) }
    pub fn sinh(self) -> Num { Ok(self.exp()?.sub(self.flip().exp()?).by(TWO).snap()) }
    pub fn cosh(self) -> Num { Ok(self.exp()?.add(self.flip().exp()?).by(TWO).snap()) }
    pub fn tanh(self) -> Num { if self.abs().f() > 100. { return Ok(if self.m < 0 { ONE.flip() } else { ONE }) } Ok(self.sinh()?.by(self.cosh()?).snap()) }
    pub fn fact(self) -> Num {
        let n = match self.int() { Some(n) if n >= 0 => n, _ => return Err(Bad::Whole) };
        if n > 3248 { return Err(Bad::Big) }
        Ok((2..=n as i64).fold(ONE, |a, i| a.mul(i.into())))
    }
    pub fn pow(self, b: Dec) -> Num {
        if b.m == 0 { return Ok(ONE) }
        if self.m == 0 { return if b.m < 0 { Err(Bad::Zero) } else { Ok(self) } }
        match b.int().filter(|n| n.abs() <= 1_000_000) {
            Some(n) => {
                let (mut y, mut x, mut n, back) = (ONE, self, n.unsigned_abs(), n < 0);
                while n > 0 {
                    if n & 1 == 1 { y = y.mul(x) }
                    n >>= 1;
                    if n > 0 { x = x.mul(x) }
                    // spre zero sau spre infinit, dupa cum e baza
                    if x.exp10().max(y.exp10()) > 2 * TOP { return if back { Ok(Dec::default()) } else { Err(Bad::Big) } }
                    if x.exp10().min(y.exp10()) < -2 * TOP { return if back { Err(Bad::Big) } else { Ok(Dec::default()) } }
                }
                if back { ONE.div(y)?.ok() } else { y.ok() }
            }
            None if self.m < 0 => Err(Bad::Real),
            None => b.mul(self.ln()?).exp(),
        }
    }
    /// Radacina de ordinul `n`; cele impare merg si din numere negative.
    pub fn root(self, n: Dec) -> Num {
        if n.m == 0 { return Err(Bad::Zero) }
        if n == TWO { return self.sqrt() }
        if n == 3.into() { return Ok(self.cbrt()) }
        if self.m == 0 { return if n.m < 0 { Err(Bad::Zero) } else { Ok(self) } }
        let odd = n.int().is_some_and(|n| n % 2 != 0);
        if self.m < 0 && !odd { return Err(Bad::Real) }
        let y = self.abs().ln()?.div(n)?.exp()?.near(29);
        Ok(if self.m < 0 { y.flip() } else { y })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(s: &str) -> Dec { Dec::read(s).unwrap() }
    fn near(a: Dec, b: &str) { let (b, e) = (d(b), a.sub(d(b)).abs()); assert!(e.zero() || e.exp10() < b.exp10().max(-5) - 29, "{a:?} nu e {b:?}") }
    #[test] fn exact() {
        assert_eq!(d("0.1").add(d("0.2")), d("0.3"));
        assert_eq!(ONE.div(3.into()).unwrap().mul(3.into()).near(33), ONE);
        assert_eq!(d("9007199254740993").add(ONE), d("9007199254740994"));
        assert_eq!(d("1234567890123456789").mul(d("9876543210987654321")).near(34), d("12193263113702179522374638011112635269").near(34));
        assert_eq!(d("1e30").add(d("1e-3")), d("1000000000000000000000000000000.001"));
        assert_eq!(d("1e60").add(ONE), d("1e60"));
        assert_eq!(d("99.5").round(), d("100")); assert_eq!(d("-2.5").floor(), d("-3")); assert_eq!(d("-7").rem(3.into()).unwrap(), TWO);
        assert_eq!(d("2").pow(d("100")).unwrap(), d("1267650600228229401496703205376"));
        assert_eq!(d("25").fact().unwrap(), d("15511210043330985984000000"));
        assert_eq!(d("2").pow(d("-2")).unwrap(), d("0.25")); assert_eq!(d("1.005").places(2), d("1.01"));
    }
    #[test] fn against_the_processor() {
        // aceleasi operatii ca procesorul, pe numere la intamplare
        let mut s = 7u64;
        let mut r = || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s % 2_000_003) as f64 / 1000. - 1000. };
        let same = |a: Dec, b: f64| { let a = a.f(); assert!((a - b).abs() <= b.abs().max(1.) * 1e-12, "{a} nu e {b}") };
        for _ in 0..400 {
            let (a, b) = (r(), r());
            let (x, y) = (Dec::of(a), Dec::of(b));
            same(x.add(y), a + b); same(x.sub(y), a - b); same(x.mul(y), a * b);
            if b != 0. { same(x.div(y).unwrap(), a / b) }
            same(x.sin(false).unwrap(), a.sin()); same(x.cos(false).unwrap(), a.cos()); same(x.atan(false).unwrap(), a.atan());
            let u = a / 1000.; same(Dec::of(u).asin(false).unwrap(), u.asin());
            same(x.abs().sqrt().unwrap(), a.abs().sqrt()); same(x.cbrt(), a.cbrt());
            if a != 0. { same(x.abs().ln().unwrap(), a.abs().ln()); same(x.abs().pow(Dec::of(u)).unwrap(), a.abs().powf(u)) }
            same(Dec::of(a / 50.).exp().unwrap().by(Dec::of((a / 50.).exp())), 1.);
        }
    }
    #[test] fn thirty_digits() {
        near(ONE.exp().unwrap(), "2.718281828459045235360287471352662"); near(LN10.exp().unwrap(), "10"); near(TWO.ln().unwrap(), "0.6931471805599453094172321214581766");
        near(TWO.sqrt().unwrap(), "1.414213562373095048801688724209698"); near(ONE.atan(false).unwrap().mul(4.into()), "3.141592653589793238462643383279503");
        assert_eq!(d("30").sin(true).unwrap(), d("0.5")); assert_eq!(d("60").cos(true).unwrap(), d("0.5")); assert_eq!(d("45").tan(true).unwrap(), ONE); assert_eq!(d("720").sin(true).unwrap(), Dec::default());
        assert_eq!(PI.sin(false).unwrap(), Dec::default()); assert_eq!(PI.mul(3.into()).cos(false).unwrap(), ONE.flip()); assert_eq!(d("90").tan(true), Err(Bad::Real));
        assert_eq!(d("8").log2().unwrap(), 3.into()); assert_eq!(d("1000").log10().unwrap(), 3.into()); assert_eq!(d("0.001").log10().unwrap(), d("-3"));
        assert_eq!(d("0.5").asin(true).unwrap(), d("30")); assert_eq!(d("0.5").acos(true).unwrap(), d("60")); assert_eq!(ONE.atan(true).unwrap(), d("45"));
        assert_eq!(d("-8").cbrt(), d("-2")); assert_eq!(d("32").root(5.into()).unwrap(), TWO); assert_eq!(d("-32").root(5.into()).unwrap(), d("-2")); assert_eq!(d("2.25").sqrt().unwrap(), d("1.5"));
        near(TWO.pow(d("0.5")).unwrap(), "1.414213562373095048801688724209698");
    }
    #[test] fn edges() {
        assert_eq!(ONE.div(Dec::default()), Err(Bad::Zero)); assert_eq!(d("-1").sqrt(), Err(Bad::Real)); assert_eq!(d("10").pow(d("10000")), Err(Bad::Big)); assert_eq!(d("0.1").pow(d("20000")).unwrap(), Dec::default());
        assert_eq!(d("10").pow(d("9999")).unwrap(), d("1e9999")); assert_eq!(d("1.5").fact(), Err(Bad::Whole)); assert_eq!(d("4000").fact(), Err(Bad::Big)); assert!(d("3248").fact().is_ok());
        assert_eq!(Dec::default().ln(), Err(Bad::Real)); assert_eq!(d("2").asin(true), Err(Bad::Real)); assert_eq!(d("1e30").sin(true), Err(Bad::Big)); assert_eq!(Dec::read("1e99999999999"), None); assert_eq!(Dec::read("."), None);
        for a in ["1e9999", "-1e9999", "1e-9999", "9.999999999999999999999999999999999e33"] { for b in ["1e9999", "1e-9999", "-3"] { let (a, b) = (d(a), d(b)); let _ = (a.add(b), a.sub(b), a.mul(b).ok(), a.div(b).map(|x| x.ok()), a.rem(b), a.pow(b), a.root(b), a.floor(), a.places(3)); } let a = d(a); let _ = (a.exp(), a.ln(), a.sin(false), a.atan(true), a.sqrt(), a.cbrt(), a.fact(), a.tanh(), a.cosh(), a.f()); }
    }
}
