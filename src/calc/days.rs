//! Zile: cat e intre doua date si ce data e peste un timp.

#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub struct Day { pub y: i32, pub m: u32, pub d: u32 }
pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
pub const WEEK: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
pub fn long(y: i32, m: u32) -> u32 { match m { 2 => 28 + (y % 4 == 0 && y % 100 != 0 || y % 400 == 0) as u32, 4 | 6 | 9 | 11 => 30, _ => 31 } }
impl Day {
    /// Zile de la 1 ianuarie 1970.
    pub fn n(self) -> i64 {
        let (y, m) = (self.y as i64 - (self.m <= 2) as i64, (self.m as i64 + 9) % 12);
        let c = y.div_euclid(400);
        let o = y - c * 400;
        c * 146_097 + o * 365 + o / 4 - o / 100 + (153 * m + 2) / 5 + self.d as i64 - 1 - 719_468
    }
    pub fn of(n: i64) -> Day {
        let n = n + 719_468;
        let c = n.div_euclid(146_097);
        let e = n - c * 146_097;
        let y = (e - e / 1460 + e / 36_524 - e / 146_096) / 365;
        let d = e - (365 * y + y / 4 - y / 100);
        let m = (5 * d + 2) / 153;
        Day { y: (y + c * 400 + (m >= 10) as i64) as i32, m: ((m + 2) % 12 + 1) as u32, d: (d - (153 * m + 2) / 5 + 1) as u32 }
    }
    /// 0 e luni.
    pub fn week(self) -> usize { (self.n() + 3).rem_euclid(7) as usize }
    pub fn months(self, n: i32) -> Day { let t = self.y * 12 + self.m as i32 - 1 + n; let (y, m) = (t.div_euclid(12), t.rem_euclid(12) as u32 + 1); Day { y, m, d: self.d.min(long(y, m)) } }
    /// Muta cu ani si luni, apoi cu zile; 31 ianuarie plus o luna e ultima zi din februarie.
    pub fn shift(self, y: i32, m: i32, d: i32) -> Day { Day::of(self.months(y * 12 + m).n() + d as i64) }
    pub fn say(self) -> String { format!("{}, {} {} {}", WEEK[self.week()], self.d, MONTHS[self.m as usize - 1], self.y) }
    pub fn short(self) -> String { format!("{} {} {}", self.d, &MONTHS[self.m as usize - 1][..3], self.y) }
}
/// Ani, luni, saptamani si zile intre doua date, si totalul in zile.
pub fn between(a: Day, b: Day) -> ([i64; 4], i64) {
    let (a, b) = if a.n() <= b.n() { (a, b) } else { (b, a) };
    let mut k = (b.y - a.y) * 12 + b.m as i32 - a.m as i32;
    if a.months(k).n() > b.n() { k -= 1 }
    let d = b.n() - a.months(k).n();
    ([k as i64 / 12, k as i64 % 12, d / 7, d % 7], b.n() - a.n())
}
/// Cate zile de lucru sunt dupa `a`, pana la `b` inclusiv.
pub fn work(a: Day, b: Day) -> i64 {
    let (a, b) = if a.n() <= b.n() { (a.n(), b.n()) } else { (b.n(), a.n()) };
    let w = (b - a) / 7;
    w * 5 + (a + w * 7 + 1..=b).filter(|n| Day::of(*n).week() < 5).count() as i64
}
pub fn spell(v: &[(i64, &str)]) -> String {
    let v: Vec<String> = v.iter().filter(|x| x.0 != 0).map(|(n, s)| format!("{n} {s}{}", if *n == 1 { "" } else { "s" })).collect();
    match v.split_last() { None => "Same day".into(), Some((z, [])) => z.clone(), Some((z, v)) => format!("{} and {z}", v.join(", ")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(y: i32, m: u32, d: u32) -> Day { Day { y, m, d } }
    #[test] fn there_and_back() {
        assert_eq!(d(1970, 1, 1).n(), 0); assert_eq!(d(2000, 3, 1).n(), 11_017); assert_eq!(d(2027, 1, 2).week(), 5); assert_eq!(d(1900, 1, 1).week(), 0);
        for n in (-800_000..800_000).step_by(37) { let x = Day::of(n); assert_eq!(x.n(), n); assert!((1..=12).contains(&x.m) && x.d >= 1 && x.d <= long(x.y, x.m)) }
    }
    #[test] fn apart() {
        assert_eq!(between(d(2024, 1, 31), d(2024, 3, 1)), ([0, 1, 0, 1], 30)); assert_eq!(between(d(2027, 1, 2), d(2020, 2, 29)), ([6, 10, 0, 4], 2499)); assert_eq!(between(d(2024, 2, 29), d(2025, 2, 28)), ([1, 0, 0, 0], 365));
        assert_eq!(d(2024, 1, 31).shift(0, 1, 0), d(2024, 2, 29)); assert_eq!(d(2024, 2, 29).shift(1, 0, 1), d(2025, 3, 1)); assert_eq!(d(2024, 1, 1).shift(0, 0, -1), d(2023, 12, 31)); assert_eq!(d(2024, 1, 15).shift(0, -13, 0), d(2022, 12, 15));
        for a in (0..9000).step_by(211) { for b in (a..a + 3000).step_by(97) { let ([y, m, w, z], all) = between(Day::of(a), Day::of(b)); assert_eq!(all, b - a); assert_eq!(Day::of(a).shift(y as i32, m as i32, (w * 7 + z) as i32).n(), b) } }
        assert_eq!((work(d(2027, 1, 1), d(2027, 1, 4)), work(d(2027, 1, 4), d(2027, 1, 18)), work(d(2027, 1, 2), d(2027, 1, 2))), (1, 10, 0));
        assert_eq!(spell(&[(1, "year"), (0, "month"), (2, "week"), (1, "day")]), "1 year, 2 weeks and 1 day"); assert_eq!(spell(&[(0, "day")]), "Same day");
    }
}
