//! Cititor de coduri QR, pentru capturi: gaseste cele trei patrate din colturi, indreapta codul si ii citeste
//! literele. Windows nu are unul pentru poze. Codul nu iese nicaieri: totul se intampla aici.

/// Ce scrie pe un cod si colturile lui in poza: stanga sus, dreapta sus, dreapta jos, stanga jos.
#[derive(Clone, Debug, PartialEq)]
pub struct Code { pub text: String, pub at: [(f32, f32); 4] }

type P = (f32, f32);
fn sub(a: P, b: P) -> P { (a.0 - b.0, a.1 - b.1) }
fn len(a: P) -> f32 { a.0.hypot(a.1) }

/// Codurile dintr-o poza in tonuri de gri, de cel mult `MOST` ori.
pub fn find(w: usize, h: usize, gray: &[u8]) -> Vec<Code> {
    let mut out: Vec<Code> = vec![];
    if w < 21 || h < 21 || gray.len() < w * h { return out }
    // pe o pagina intunecata codul e uneori pe dos: alb pe negru
    for flip in [false, true] {
        let g: Vec<u8>;
        let b = Bits::new(w, h, if flip { g = gray.iter().map(|v| 255 - v).collect(); &g } else { gray });
        for c in b.codes() { if !out.iter().any(|o| len(sub(mid(o), mid(&c))) < len(sub(c.at[0], c.at[2])) / 4.) { out.push(c) } }
    }
    out.truncate(MOST);
    out
}
const MOST: usize = 12;
fn mid(c: &Code) -> P { ((c.at[0].0 + c.at[2].0) / 2., (c.at[0].1 + c.at[2].1) / 2.) }

// ---------- poza ----------
struct Bits { w: usize, h: usize, v: Vec<bool> }
/// Un patrat din colt: mijlocul, cat e un punct din cod si de cate ori l-am intalnit.
#[derive(Clone, Copy, Debug)]
struct Eye { p: P, m: f32, n: u32 }

impl Bits {
    /// Negru sau alb, dupa cat de luminos e in jur: umbrele si fundalurile colorate nu strica.
    fn new(w: usize, h: usize, g: &[u8]) -> Bits {
        const B: usize = 8;
        let (bw, bh) = (w.div_ceil(B), h.div_ceil(B));
        let mut black = vec![0u32; bw * bh];
        for by in 0..bh { for bx in 0..bw {
            // blocurile de la margine se imping inauntru, ca sa fie si ele intregi
            let (x0, y0) = ((bx * B).min(w - B), (by * B).min(h - B));
            let (mut lo, mut hi, mut sum) = (255u32, 0u32, 0u32);
            for l in g[y0 * w..].chunks(w).take(B) { for v in &l[x0..x0 + B] { let v = *v as u32; lo = lo.min(v); hi = hi.max(v); sum += v } }
            // un bloc de o singura culoare: alb, daca vecinii nu spun altceva
            black[by * bw + bx] = if hi - lo > 40 { sum / (B * B) as u32 } else {
                let near = if bx > 0 && by > 0 { (black[(by - 1) * bw + bx] + 2 * black[by * bw + bx - 1] + black[(by - 1) * bw + bx - 1]) / 4 } else { 0 };
                if lo < near { near } else { lo / 2 }
            };
        } }
        let mut v = vec![false; w * h];
        for by in 0..bh { for bx in 0..bw {
            let (cx, cy) = (bx.clamp(2.min(bw - 1), bw.saturating_sub(3).max(2.min(bw - 1))), by.clamp(2.min(bh - 1), bh.saturating_sub(3).max(2.min(bh - 1))));
            let (mut s, mut n) = (0, 0);
            for y in cy.saturating_sub(2)..(cy + 3).min(bh) { for x in cx.saturating_sub(2)..(cx + 3).min(bw) { s += black[y * bw + x]; n += 1 } }
            let t = s / n;
            for y in by * B..(by * B + B).min(h) { for x in bx * B..(bx * B + B).min(w) { v[y * w + x] = g[y * w + x] as u32 <= t } }
        } }
        Bits { w, h, v }
    }
    fn at(&self, p: P) -> Option<bool> { let (x, y) = (p.0.floor(), p.1.floor()); (x >= 0. && y >= 0. && x < self.w as f32 && y < self.h as f32).then(|| self.v[y as usize * self.w + x as usize]) }
    /// Negru, alb, negru de trei ori, alb, negru.
    fn ring(n: &[usize; 5]) -> Option<f32> {
        let m = n.iter().sum::<usize>() as f32 / 7.;
        let ok = |i: usize, k: f32| (n[i] as f32 - k * m).abs() < (k * m / 2.).max(0.8);
        (m >= 1. && n.iter().all(|v| *v > 0) && ok(0, 1.) && ok(1, 1.) && ok(2, 3.) && ok(3, 1.) && ok(4, 1.)).then_some(m)
    }
    /// Aceeasi proba, pornind din mijloc, pe verticala sau pe orizontala. Spune unde e mijlocul adevarat.
    fn cross(&self, x: usize, y: usize, down: bool, most: usize) -> Option<(f32, f32)> {
        let (at, end) = if down { (y, self.h) } else { (x, self.w) };
        let b = |i: usize| if down { self.v[i * self.w + x] } else { self.v[y * self.w + i] };
        if !b(at) { return None }
        let mut n = [0usize; 5];
        let mut i = at as isize;
        for (k, dark) in [(2, true), (1, false), (0, true)] { while i >= 0 && b(i as usize) == dark && n[k] <= most { n[k] += 1; i -= 1 } }
        let mut i = at + 1;
        for (k, dark) in [(2, true), (3, false), (4, true)] { while i < end && b(i) == dark && n[k] <= most * 2 { n[k] += 1; i += 1 } }
        Self::ring(&n).map(|m| (i as f32 - (n[4] + n[3]) as f32 - n[2] as f32 / 2., m))
    }
    fn eyes(&self) -> Vec<Eye> {
        let mut v: Vec<Eye> = vec![];
        for y in 0..self.h {
            let l = &self.v[y * self.w..(y + 1) * self.w];
            let (mut n, mut x) = ([0usize; 5], 0);
            let mut dark = false;
            while x < self.w {
                let s = x;
                while x < self.w && l[x] == dark { x += 1 }
                n.rotate_left(1); n[4] = x - s;
                if dark { if let Some(m) = Self::ring(&n) {
                    let cx = x as f32 - (n[4] + n[3]) as f32 - n[2] as f32 / 2.;
                    if let Some(e) = self.eye(cx, y, m) {
                        match v.iter_mut().find(|o| len(sub(o.p, e.p)) < o.m.max(1.5) * 1.5 && (o.m / e.m - 1.).abs() < 0.5) {
                            Some(o) => { let k = o.n as f32; o.p = ((o.p.0 * k + e.p.0) / (k + 1.), (o.p.1 * k + e.p.1) / (k + 1.)); o.m = (o.m * k + e.m) / (k + 1.); o.n += 1 }
                            None => v.push(e),
                        }
                    }
                } }
                dark = !dark;
            }
        }
        v
    }
    fn eye(&self, cx: f32, y: usize, m: f32) -> Option<Eye> {
        let most = (m * 5.) as usize + 2;
        let (cy, mv) = self.cross(cx as usize, y, true, most)?;
        let (cx, mh) = self.cross(cx as usize, (cy as usize).min(self.h - 1), false, most)?;
        (mv / mh < 1.7 && mh / mv < 1.7).then_some(Eye { p: (cx, cy), m: (mv + mh) / 2., n: 1 })
    }
    /// De la mijlocul lui `a` spre `b`: cat e pana iese din patrat, adica trei puncte si jumatate.
    fn reach(&self, a: P, b: P) -> Option<f32> {
        let (d, l) = (sub(b, a), len(sub(b, a)));
        let (mut turn, mut was) = (0, true);
        for i in 0..(l * 2.) as usize {
            let t = i as f32 / 2.;
            let c = self.at((a.0 + d.0 * t / l, a.1 + d.1 * t / l))?;
            if c != was { was = c; turn += 1; if turn == 3 { return Some(t / 3.5) } }
        }
        None
    }
    /// Cat e un punct din cod de-a lungul laturii dintre doua patrate.
    fn step(&self, a: P, b: P) -> Option<f32> {
        let past = |a: P, b: P| (a.0 * 2. - b.0, a.1 * 2. - b.1);
        let v: Vec<f32> = [(a, b), (b, a), (a, past(a, b)), (b, past(b, a))].into_iter().filter_map(|(a, b)| self.reach(a, b)).collect();
        (v.len() >= 2).then(|| v.iter().sum::<f32>() / v.len() as f32)
    }
    fn codes(&self) -> Vec<Code> {
        let mut e = self.eyes();
        // intr-o pagina plina de scris ies si altele; cele adevarate se vad pe multe randuri la rand
        e.retain(|e| e.n as f32 >= (e.m * 0.8).clamp(1., 4.));
        e.sort_by(|a, b| b.n.cmp(&a.n));
        e.truncate(80);
        let mut trio = vec![];
        for i in 0..e.len() { for j in i + 1..e.len() { for k in j + 1..e.len() {
            let (ms, mb) = (e[i].m.min(e[j].m).min(e[k].m), e[i].m.max(e[j].m).max(e[k].m));
            if mb > ms * 1.6 { continue }
            // coltul e cel din fata laturii lungi
            let d = |a: usize, b: usize| len(sub(e[a].p, e[b].p));
            let (jk, ik, ij) = (d(j, k), d(i, k), d(i, j));
            let (a, b, c) = if jk >= ik && jk >= ij { (i, j, k) } else if ik >= ij { (j, i, k) } else { (k, i, j) };
            let (u, v) = (sub(e[b].p, e[a].p), sub(e[c].p, e[a].p));
            let (lu, lv) = (len(u), len(v));
            let skew = ((u.0 * v.0 + u.1 * v.1) / (lu * lv)).abs();
            let odd = lu.max(lv) / lu.min(lv) - 1.;
            if skew > 0.35 || odd > 0.4 || lu < ms * 8. || lu > mb * 260. { continue }
            let (b, c) = if u.0 * v.1 - u.1 * v.0 > 0. { (b, c) } else { (c, b) };
            trio.push((skew + odd + (mb / ms - 1.), [a, b, c]));
        } } }
        trio.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut out, mut used) = (vec![], vec![false; e.len()]);
        for (_, t) in trio.into_iter().take(4000) {
            if out.len() >= MOST { break }
            if t.iter().any(|i| used[*i]) { continue }
            if let Some(c) = self.read(e[t[0]].p, e[t[1]].p, e[t[2]].p) { for i in t { used[i] = true } out.push(c) }
        }
        out
    }
    fn read(&self, a: P, b: P, c: P) -> Option<Code> {
        let (mu, mv) = (self.step(a, b)?, self.step(a, c)?);
        let (lu, lv) = (len(sub(b, a)), len(sub(c, a)));
        let n = (lu / mu + lv / mv) / 2. + 7.;
        // intre patrate, punctele sunt din doi in doi: numarate, spun exact cat e codul; fara ele nu e un cod
        let off = |a: P, b: P, l: f32, m: f32| { let d = sub(b, a); (d.0 / l * m * 3., d.1 / l * m * 3.) };
        let (du, dv) = (off(a, b, lu, mu), off(a, c, lv, mv));
        let v = [self.beats((a.0 + dv.0, a.1 + dv.1), (b.0 + dv.0, b.1 + dv.1), mu), self.beats((a.0 + du.0, a.1 + du.1), (c.0 + du.0, c.1 + du.1), mv)];
        if v.iter().all(|t| (t / n - 1.).abs() > 0.3) { return None }
        let ver = |n: f32| ((n - 17.) / 4.).round() as i32;
        let mut v = vec![ver(v[0]), ver(v[1]), ver(n), ver(n) + 1, ver(n) - 1];
        v.retain(|v| (1..=40).contains(v) && ((v * 4 + 17) as f32 / n - 1.).abs() < 0.3);
        let all = std::mem::take(&mut v);
        for i in all { if !v.contains(&i) { v.push(i) } }
        v.into_iter().find_map(|v| self.sample(a, b, c, v as usize * 4 + 17))
    }
    /// Latura codului, dupa de cate ori se schimba culoarea de la un patrat la altul.
    fn beats(&self, a: P, b: P, m: f32) -> f32 {
        let (d, k) = (sub(b, a), (len(sub(b, a)) / m * 4.) as i32);
        let (mut n, mut was) = (13, true);
        for i in 0..=k { let t = i as f32 / k as f32; if let Some(c) = self.at((a.0 + d.0 * t, a.1 + d.1 * t)) { if c != was { was = c; n += 1 } } }
        n as f32
    }
    fn sample(&self, a: P, b: P, c: P, n: usize) -> Option<Code> {
        let k = (n - 7) as f32;
        let (u, v) = (sub(b, a), sub(c, a));
        let (u, v) = ((u.0 / k, u.1 / k), (v.0 / k, v.1 / k));
        let far = |d: f32| (a.0 + (u.0 + v.0) * d, a.1 + (u.1 + v.1) * d);
        // al patrulea colt: patratelul mic din dreapta jos, daca il gasim; altfel codul e drept
        let f = n as f32;
        let mut maps = vec![];
        if n > 21 { if let Some(p) = self.small(far(k - 3.), u, v) { maps.push(Map::new([(3.5, 3.5), (f - 3.5, 3.5), (3.5, f - 3.5), (f - 6.5, f - 6.5)], [a, b, c, p])?) } }
        maps.push(Map::new([(3.5, 3.5), (f - 3.5, 3.5), (3.5, f - 3.5), (f - 3.5, f - 3.5)], [a, b, c, far(k)])?);
        for m in maps {
            let mut g = Grid { n, v: vec![false; n * n] };
            let mut whole = true;
            for y in 0..n { for x in 0..n { match self.at(m.to((x as f32 + 0.5, y as f32 + 0.5))) { Some(b) => g.v[y * n + x] = b, None => whole = false } } }
            let beat = (8..n - 8).filter(|i| g.v[6 * n + i] == (i % 2 == 0)).count() + (8..n - 8).filter(|i| g.v[i * n + 6] == (i % 2 == 0)).count();
            if !whole || beat * 10 < (n - 16) * 2 * 8 { continue }
            // unele sunt tiparite in oglinda
            if let Some(text) = g.text().or_else(|| g.turned().text()) { return Some(Code { text, at: [m.to((0., 0.)), m.to((f, 0.)), m.to((f, f)), m.to((0., f))] }) }
        }
        None
    }
    /// Patratelul mic (negru, alb, negru), cautat in jurul lui `p`.
    fn small(&self, p: P, u: P, v: P) -> Option<P> {
        let m = (len(u) + len(v)) / 2.;
        let (r, s) = ((m * 5.) as i32, ((m / 4.) as i32).max(1));
        let (mut best, mut sum, mut n) = (21, (0., 0.), 0);
        for dy in (-r..=r).step_by(s as usize) { for dx in (-r..=r).step_by(s as usize) {
            let o = (p.0 + dx as f32, p.1 + dy as f32);
            if self.at(o) != Some(true) { continue }
            let mut k = 0;
            for j in -2i32..=2 { for i in -2i32..=2 {
                let q = (o.0 + u.0 * i as f32 + v.0 * j as f32, o.1 + u.1 * i as f32 + v.1 * j as f32);
                if self.at(q) == Some(i.abs().max(j.abs()) != 1) { k += 1 }
            } }
            if k > best { (best, sum, n) = (k, (0., 0.), 0) }
            if k == best { sum = (sum.0 + o.0, sum.1 + o.1); n += 1 }
        } }
        // doua locuri la fel de bune, departe unul de altul, nu spun nimic
        (n > 0).then(|| (sum.0 / n as f32, sum.1 / n as f32)).filter(|c| self.at(*c) == Some(true))
    }
}
/// Duce un punct din cod in poza, chiar daca pagina e privita dintr-o parte.
struct Map([f64; 8]);
impl Map {
    fn new(from: [P; 4], to: [P; 4]) -> Option<Map> {
        let mut m = [[0f64; 9]; 8];
        for (i, (f, t)) in from.iter().zip(to).enumerate() {
            let (x, y, u, v) = (f.0 as f64, f.1 as f64, t.0 as f64, t.1 as f64);
            m[i * 2] = [x, y, 1., 0., 0., 0., -u * x, -u * y, u];
            m[i * 2 + 1] = [0., 0., 0., x, y, 1., -v * x, -v * y, v];
        }
        for i in 0..8 {
            let p = (i..8).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))?;
            if m[p][i].abs() < 1e-9 { return None }
            m.swap(i, p);
            let row = m[i];
            for (j, l) in m.iter_mut().enumerate() { if j != i { let k = l[i] / row[i]; for (a, b) in l.iter_mut().zip(row) { *a -= b * k } } }
        }
        Some(Map(std::array::from_fn(|i| m[i][8] / m[i][i])))
    }
    fn to(&self, p: P) -> P { let (x, y, a) = (p.0 as f64, p.1 as f64, &self.0); let d = a[6] * x + a[7] * y + 1.; (((a[0] * x + a[1] * y + a[2]) / d) as f32, ((a[3] * x + a[4] * y + a[5]) / d) as f32) }
}

// ---------- codul indreptat ----------
struct Grid { n: usize, v: Vec<bool> }
/// Octeti de reparat pe bloc si cate blocuri, pentru fiecare marime; randurile sunt treptele L, M, Q, H.
const FIX: [[u8; 40]; 4] = [
    [7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    [10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28],
    [13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30, 30, 30, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    [17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
];
const PARTS: [[u8; 40]; 4] = [
    [1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25],
    [1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49],
    [1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29, 34, 34, 35, 38, 40, 43, 45, 48, 51, 53, 56, 59, 62, 65, 68],
    [1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35, 37, 40, 42, 45, 48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81],
];
/// Unde stau patratelele mici, pe rand si pe coloana.
fn marks(ver: usize) -> Vec<usize> {
    if ver == 1 { return vec![] }
    let k = ver / 7 + 2;
    let step = if ver == 32 { 26 } else { (ver * 4 + k * 2 + 1) / (k * 2 - 2) * 2 };
    let mut v: Vec<usize> = (0..k - 1).map(|i| ver * 4 + 10 - i * step).collect();
    v.push(6);
    v.reverse();
    v
}
impl Grid {
    fn at(&self, x: usize, y: usize) -> bool { self.v[y * self.n + x] }
    fn turned(&self) -> Grid { let n = self.n; Grid { n, v: (0..n * n).map(|i| self.at(i / n, i % n)).collect() } }
    /// Treapta de reparat si masca, scrise de doua ori langa colturi; luam ce seamana cel mai bine.
    fn form(&self) -> Option<(usize, usize)> {
        let n = self.n;
        let one = (0..15).fold(0u32, |v, i| { let (x, y) = match i { 0..=5 => (8, i), 6 => (8, 7), 7 => (8, 8), 8 => (7, 8), _ => (14 - i, 8) }; v | (self.at(x, y) as u32) << i });
        let two = (0..15).fold(0u32, |v, i| { let (x, y) = if i < 8 { (n - 1 - i, 8) } else { (8, n - 15 + i) }; v | (self.at(x, y) as u32) << i });
        let (bad, k) = (0..32u32).map(|k| {
            let rest = (0..10).fold(k, |r, _| r << 1 ^ (r >> 9) * 0x537);
            let c = (k << 10 | rest) ^ 0x5412;
            ((c ^ one).count_ones().min((c ^ two).count_ones()), k)
        }).min()?;
        (bad <= 3).then_some(([1, 0, 3, 2][k as usize >> 3], k as usize & 7))
    }
    /// Locurile care nu tin litere: patratele, randurile de masura, scrisul despre cod.
    fn taken(&self) -> Vec<bool> {
        let n = self.n;
        let ver = (n - 17) / 4;
        let mut t = vec![false; n * n];
        let mut set = |x: usize, y: usize, w: usize, h: usize| for j in y..y + h { for i in x..x + w { t[j * n + i] = true } };
        set(0, 0, 9, 9); set(n - 8, 0, 8, 9); set(0, n - 8, 9, 8);
        set(6, 0, 1, n); set(0, 6, n, 1);
        let m = marks(ver);
        for (i, x) in m.iter().enumerate() { for (j, y) in m.iter().enumerate() {
            let last = m.len() - 1;
            if !((i == 0 && j == 0) || (i == 0 && j == last) || (i == last && j == 0)) { set(x - 2, y - 2, 5, 5) }
        } }
        if ver >= 7 { set(n - 11, 0, 3, 6); set(0, n - 11, 6, 3) }
        t
    }
    fn text(&self) -> Option<String> {
        let (n, ver) = (self.n, (self.n - 17) / 4);
        let (level, mask) = self.form()?;
        let taken = self.taken();
        let (mut raw, mut acc, mut k) = (vec![], 0u8, 0);
        let mut right = n as isize - 1;
        while right >= 1 {
            if right == 6 { right = 5 }
            for i in 0..n { for x in [right as usize, right as usize - 1] {
                let y = if (right + 1) & 2 == 0 { n - 1 - i } else { i };
                if taken[y * n + x] { continue }
                let m = match mask { 0 => (x + y) % 2, 1 => y % 2, 2 => x % 3, 3 => (x + y) % 3, 4 => (x / 3 + y / 2) % 2, 5 => x * y % 2 + x * y % 3, 6 => (x * y % 2 + x * y % 3) % 2, _ => ((x + y) % 2 + x * y % 3) % 2 } == 0;
                acc = acc << 1 | (self.at(x, y) ^ m) as u8; k += 1;
                if k == 8 { raw.push(acc); (acc, k) = (0, 0) }
            } }
            right -= 2;
        }
        // octetii blocurilor sunt amestecati, ca o pata sa strice cate putin din fiecare
        let (fix, parts) = (FIX[level][ver - 1] as usize, PARTS[level][ver - 1] as usize);
        let (short, few) = (raw.len() / parts - fix, parts - raw.len() % parts);
        let size = |b: usize| short + (b >= few) as usize;
        let mut b: Vec<Vec<u8>> = vec![vec![]; parts];
        let mut it = raw.into_iter();
        for i in 0..=short { for (j, b) in b.iter_mut().enumerate() { if i < size(j) { b.push(it.next()?) } } }
        for _ in 0..fix { for b in &mut b { b.push(it.next()?) } }
        let mut data = vec![];
        for (j, mut b) in b.into_iter().enumerate() { mend(&mut b, fix)?; data.extend(&b[..size(j)]) }
        words(&data, ver)
    }
}

// ---------- reparatul (Reed–Solomon) ----------
struct Field { exp: [u8; 512], log: [u8; 256] }
static GF: Field = {
    let (mut exp, mut log, mut x, mut i) = ([0u8; 512], [0u8; 256], 1usize, 0);
    while i < 255 { exp[i] = x as u8; exp[i + 255] = x as u8; log[x] = i as u8; x <<= 1; if x > 255 { x ^= 0x11d } i += 1 }
    Field { exp, log }
};
fn mul(a: u8, b: u8) -> u8 { if a == 0 || b == 0 { 0 } else { GF.exp[GF.log[a as usize] as usize + GF.log[b as usize] as usize] } }
fn inv(a: u8) -> u8 { GF.exp[255 - GF.log[a as usize] as usize] }
/// Valoarea in `x` a sirului cu puterea cea mica intai.
fn eval(p: &[u8], x: u8) -> u8 { p.iter().rev().fold(0, |s, c| mul(s, x) ^ c) }
/// Indreapta pe loc octetii stricati; `None` daca sunt prea multi.
fn mend(b: &mut [u8], fix: usize) -> Option<()> {
    let check = |b: &[u8]| -> Vec<u8> { (0..fix).map(|i| b.iter().fold(0, |s, c| mul(s, GF.exp[i]) ^ c)).collect() };
    let s = check(b);
    if s.iter().all(|v| *v == 0) { return Some(()) }
    // Berlekamp–Massey: polinomul care spune unde sunt greselile
    let (mut c, mut p, mut l, mut m, mut last) = (vec![1u8], vec![1u8], 0usize, 1usize, 1u8);
    for i in 0..fix {
        let d = (0..=l.min(c.len() - 1)).fold(0, |d, j| d ^ mul(c[j], s[i - j]));
        if d == 0 { m += 1; continue }
        let (k, old) = (mul(d, inv(last)), c.clone());
        if c.len() < p.len() + m { c.resize(p.len() + m, 0) }
        for (j, v) in p.iter().enumerate() { c[j + m] ^= mul(k, *v) }
        if 2 * l <= i { (l, p, last, m) = (i + 1 - l, old, d, 1) } else { m += 1 }
    }
    while c.last() == Some(&0) { c.pop(); }
    if c.len() != l + 1 || l * 2 > fix { return None }
    let n = b.len();
    let bad: Vec<usize> = (0..n).filter(|i| eval(&c, GF.exp[(255 - i % 255) % 255]) == 0).collect();
    if bad.len() != l { return None }
    // Forney: cat de mare e fiecare
    let mut o = vec![0u8; fix];
    for (i, a) in s.iter().enumerate() { for (j, v) in c.iter().enumerate() { if i + j < fix { o[i + j] ^= mul(*a, *v) } } }
    for i in bad {
        let x = GF.exp[(255 - i % 255) % 255];
        let slope = c.iter().enumerate().skip(1).step_by(2).fold(0, |d, (j, v)| d ^ mul(*v, (1..j).fold(1, |t, _| mul(t, x))));
        if slope == 0 { return None }
        b[n - 1 - i] ^= mul(mul(eval(&o, x), inv(slope)), GF.exp[i % 255]);
    }
    check(b).iter().all(|v| *v == 0).then_some(())
}

// ---------- literele ----------
struct Read<'a> { b: &'a [u8], i: usize }
impl Read<'_> {
    fn left(&self) -> usize { self.b.len() * 8 - self.i }
    fn take(&mut self, n: usize) -> Option<usize> {
        if self.left() < n { return None }
        Some((0..n).fold(0, |v, _| { let b = self.b[self.i / 8] >> (7 - self.i % 8) & 1; self.i += 1; v << 1 | b as usize }))
    }
}
fn words(b: &[u8], ver: usize) -> Option<String> {
    const ABC: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";
    let (mut r, mut out, mut page) = (Read { b, i: 0 }, String::new(), 0u32);
    // cati biti are numarul de litere creste cu marimea codului
    let wide = |v: [usize; 3]| v[if ver < 10 { 0 } else if ver < 27 { 1 } else { 2 }];
    while r.left() >= 4 {
        match r.take(4)? {
            0 => break,
            1 => {
                let mut n = r.take(wide([10, 12, 14]))?;
                while n > 0 { let k = n.min(3); let v = r.take([0, 4, 7, 10][k])?; if v >= [1, 10, 100, 1000][k] { return None } out += &format!("{v:0k$}"); n -= k }
            }
            2 => {
                let mut n = r.take(wide([9, 11, 13]))?;
                while n > 1 { let v = r.take(11)?; if v >= 45 * 45 { return None } out.push(ABC[v / 45] as char); out.push(ABC[v % 45] as char); n -= 2 }
                if n == 1 { out.push(*ABC.get(r.take(6)?)? as char) }
            }
            4 => {
                let n = r.take(wide([8, 16, 16]))?;
                if r.left() < n * 8 { return None }
                let v: Vec<u8> = (0..n).filter_map(|_| r.take(8)).map(|v| v as u8).collect();
                out += &match String::from_utf8(v) { Ok(s) => s, Err(e) => local(e.as_bytes(), page) };
            }
            8 => {
                let n = r.take(wide([8, 10, 12]))?;
                if r.left() < n * 13 { return None }
                let v: Vec<u8> = (0..n).filter_map(|_| r.take(13)).flat_map(|v| { let c = v / 0xC0 * 256 + v % 0xC0; ((c + if c < 0x1F00 { 0x8140 } else { 0xC140 }) as u16).to_be_bytes() }).collect();
                out += &local(&v, 932);
            }
            // in ce alfabet sunt octetii care urmeaza
            7 => {
                let a = r.take(8)?;
                let id = if a < 128 { a } else if a < 192 { (a & 63) << 8 | r.take(8)? } else { (a & 31) << 16 | r.take(16)? };
                page = match id { 20 => 932, 4..=18 => 28588 + id as u32, 21..=23 => 1229 + id as u32, 24 => 1256, 28 => 950, 29 => 936, 30 => 949, _ => 0 };
            }
            // rupt in mai multe coduri: citim bucata asta
            3 => { r.take(16)?; }
            5 => {}
            9 => { r.take(8)?; }
            _ => return None,
        }
    }
    (!out.trim().is_empty()).then_some(out)
}
/// Octeti care nu sunt UTF-8; fara alta vorba, sunt litere din vestul Europei.
fn local(v: &[u8], page: u32) -> String {
    use windows::Win32::Globalization::*;
    let mut o = vec![0u16; v.len() * 2];
    let n = [page, 1252].into_iter().filter(|p| *p > 0).map(|p| unsafe { MultiByteToWideChar(p, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), v, Some(&mut o)) }).find(|n| *n > 0).unwrap_or(0);
    String::from_utf16_lossy(&o[..n as usize])
}

#[cfg(test)]
mod tests {
    use super::*;
    // facute cu alt program decat al nostru, ca sa nu ne verificam singuri: latura, punctele rand cu rand, ce scrie
    type Sample = (usize, &'static str, &'static str);
    const A: Sample = (29, "fe14e3fc1726506eb800bb759c95dba12faec13b6107faaaafe014720082c1ce7489f8adaf97f821482b188676cdb0ca58d5cf8f643386190635f2591566627d9dffe07c3330eb1408aca1fb806d8463f9a7eb904a4311ba7ebfcdd19fe36e8b77fd04d206dfe85d3a0", "https://github.com/DragosDAS/windows27");
    const B: Sample = (25, "fe37bfc102906e954bb75c85dba372ec15c907faaafe011600626f3460e2db47965b3c968ae93ede6a4a0daf5d043a4be615ee22ff8050c43f906a304c113ba2afddd2804aea0d3f058018fe5a708", "Bună ziua, țară!");
    const C: Sample = (45, "fe4868fe8bfc10b1dba4906ebbedfc94bb7442a35bb5dbad04f8f7aec163cc782107faaaaaaaafe0083b10dc004a9aafd2b5a0aff4d9d0d19f9f1b28f3a95a98a521d39eed41db6c19c20895ff45585ed551bc89d517275c19e0670e9152b504813310bc5e8b80d161d2bc807be7192651fd07fa6efaf44114796445abae6b672b01155118d512afd2efa2efdd8a00dbb2bbacf5cff1f36410c982a615a57ae82c5c287e84d98f60a09b3a23f97041b71d8e5540ce5109f6a68eea24b8f25b02cca7ca965cf200a3e10829b7c0fd2afc805a2c47bc4bf8bf6a0fea5042d5123110badb3fb6ef9dd271ed943dee93a036b0250568b635db8fe76a879d168", "https://example.com/a-longer-one?with=words&that=needs&a=bigger&code=7");
    fn dot(c: &Sample, x: usize, y: usize) -> bool { let i = y * c.0 + x; u8::from_str_radix(&c.1[i / 4..i / 4 + 1], 16).unwrap() >> (3 - i % 4) & 1 == 1 }
    /// Un cod pus intr-o poza: coltul, cat e un punct, rasucit cu `turn`, in culorile `dark` si `light`.
    fn put(g: &mut [u8], w: usize, c: &Sample, at: P, (m, turn): (f32, f32), (dark, light): (u8, u8)) {
        let (s, k) = turn.sin_cos();
        for (i, v) in g.iter_mut().enumerate() {
            let (x, y) = ((i % w) as f32 + 0.5 - at.0, (i / w) as f32 + 0.5 - at.1);
            let (x, y) = (((x * k + y * s) / m).floor(), ((y * k - x * s) / m).floor());
            let n = c.0 as f32;
            if x >= -4. && y >= -4. && x < n + 4. && y < n + 4. { *v = if x >= 0. && y >= 0. && x < n && y < n && dot(c, x as usize, y as usize) { dark } else { light } }
        }
    }
    fn texts(v: Vec<Code>) -> Vec<String> { let mut v: Vec<String> = v.into_iter().map(|c| c.text).collect(); v.sort(); v }
    #[test] fn reads_every_way_up() {
        for c in [A, B, C] { for (m, turn) in [(3., 0.), (5.4, 0.), (4.3, 0.5), (4.3, 2.2), (4.3, -1.57)] {
            let mut g = vec![210u8; 700 * 700];
            put(&mut g, 700, &c, (350., 350.), (m, turn), (20, 240));
            assert_eq!(texts(find(700, 700, &g)), [c.2], "{m} {turn}");
        } }
    }
    #[test] fn says_where_it_is() {
        let mut g = vec![255u8; 400 * 300];
        put(&mut g, 400, &B, (60., 40.), (6., 0.), (0, 255));
        let c = find(400, 300, &g).remove(0);
        let s = B.0 as f32 * 6.;
        for (p, q) in c.at.iter().zip([(60., 40.), (60. + s, 40.), (60. + s, 40. + s), (60., 40. + s)]) { assert!(len(sub(*p, q)) < 4., "{:?}", c.at) }
    }
    #[test] fn many_at_once_and_light_on_dark() {
        let mut g = vec![30u8; 1000 * 400];
        put(&mut g, 1000, &A, (40., 60.), (5., 0.), (235, 25));
        put(&mut g, 1000, &B, (330., 60.), (5., 0.), (10, 250));
        put(&mut g, 1000, &C, (620., 60.), (5., 0.), (235, 25));
        let mut want = [A.2, B.2, C.2]; want.sort();
        assert_eq!(texts(find(1000, 400, &g)), want);
    }
    #[test] fn a_stain_or_a_mirror_does_not_matter() {
        let mut g = vec![255u8; 400 * 400];
        put(&mut g, 400, &C, (40., 40.), (6., 0.), (0, 255));
        for y in 160..185 { for x in 160..185 { g[y * 400 + x] = 255 } }
        for l in g.chunks_mut(400) { l.reverse() }
        assert_eq!(texts(find(400, 400, &g)), [C.2]);
    }
    #[test] fn nothing_where_there_is_nothing() {
        let g: Vec<u8> = (0..300 * 300u32).map(|i| if (i / 7 + i / 300 / 5).is_multiple_of(3) { 10 } else { 245 }).collect();
        assert!(find(300, 300, &g).is_empty() && find(300, 300, &vec![255; 90000]).is_empty() && find(4, 4, &[0; 16]).is_empty());
    }
    /// Exemplele din standard: numere, apoi litere mari; al doilea are si octetii de reparat.
    #[test] fn numbers_and_capitals() {
        assert_eq!(words(&[0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11], 1).as_deref(), Some("01234567"));
        let good = [32u8, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17, 196, 35, 39, 119, 235, 215, 231, 226, 93, 23];
        let mut b = good;
        for i in [0, 5, 9, 17, 25] { b[i] ^= 0x5A + i as u8 }
        assert!(mend(&mut b, 10).is_some() && b == good);
        assert_eq!(words(&b[..16], 1).as_deref(), Some("HELLO WORLD"));
        for i in 0..9 { b[i * 2] ^= 77 }
        assert!(mend(&mut b, 10).is_none());
    }
    #[test] fn other_alphabets() {
        // UTF-8 spus pe fata, octeti fara alfabet, japoneza
        assert_eq!(words(&[0x71, 0xA4, 0x02, 0xC8, 0x9B, 0], 1).as_deref(), Some("ț"));
        assert_eq!(words(&[0x40, 0x1E, 0x90], 1).as_deref(), Some("é"));
        assert_eq!(words(&[0x80, 0x26, 0xCF, 0xEA, 0xA8], 1).as_deref(), Some("点茗"));
    }
}
