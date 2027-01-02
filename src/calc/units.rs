//! Unitati de masura si valute. Fiecare unitate stie cat face in cea de baza a felului ei, ca numar exact; cursul
//! valutelor vine o data la cateva ore de la frankfurter.dev, unde il publica bancile centrale, si se tine pe disc.
use super::num::{Dec, Num, ONE, PI};
use crate::{net, opts, opts::S, sys};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;

/// In unitatea de baza: (v + off) * k / by.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Unit { pub name: &'static str, pub sym: &'static str, also: &'static str, k: Dec, by: Dec, off: Dec }
/// Felurile, in ordinea din fereastra; primul e al valutelor.
pub const KINDS: [(&str, char); 13] = [
    ("Currency", '\u{E825}'), ("Length", '\u{ECC6}'), ("Weight", '\u{E7B8}'), ("Temperature", '\u{E9CA}'), ("Volume", '\u{EB42}'), ("Area", '\u{E922}'), ("Speed", '\u{EC4A}'),
    ("Time", '\u{E916}'), ("Data", '\u{EDA2}'), ("Energy", '\u{E945}'), ("Power", '\u{E7E8}'), ("Pressure", '\u{EC49}'), ("Angle", '\u{E7AD}'),
];
/// Numele, semnul, cat face; „a:b” inseamna a/b. Dupa semn, alte feluri in care se scrie in cautare.
type Row = (&'static str, &'static str, &'static str);
const LENGTH: &[Row] = &[
    ("Millimeters", "mm", "0.001"), ("Centimeters", "cm", "0.01"), ("Meters", "m", "1"), ("Kilometers", "km", "1000"), ("Inches", "in|inch|\"", "0.0254"), ("Feet", "ft|foot|'", "0.3048"), ("Yards", "yd", "0.9144"), ("Miles", "mi", "1609.344"),
    ("Nautical miles", "nmi|nm", "1852"), ("Micrometers", "µm|um|micron|microns", "1e-6"), ("Nanometers", "nm", "1e-9"), ("Astronomical units", "au", "149597870700"), ("Light years", "ly", "9460730472580800"),
];
const WEIGHT: &[Row] = &[
    ("Milligrams", "mg", "1e-6"), ("Grams", "g|gr", "0.001"), ("Kilograms", "kg|kilo|kilos|kgs", "1"), ("Metric tons", "t|ton|tons|tonne|tonnes", "1000"), ("Ounces", "oz", "0.028349523125"), ("Pounds", "lb|lbs", "0.45359237"),
    ("Stone", "st", "6.35029318"), ("US tons", "US t|short tons", "907.18474"), ("UK tons", "UK t|long tons", "1016.0469088"), ("Carats", "ct", "0.0002"),
];
const VOLUME: &[Row] = &[
    ("Milliliters", "ml", "0.001"), ("Centiliters", "cl", "0.01"), ("Liters", "L|litre|litres", "1"), ("Cubic centimeters", "cm³|cm3|cc", "0.001"), ("Cubic meters", "m³|m3", "1000"), ("Teaspoons", "tsp", "0.00492892159375"), ("Tablespoons", "tbsp", "0.01478676478125"),
    ("US fluid ounces", "fl oz", "0.0295735295625"), ("US cups", "cup|cups", "0.2365882365"), ("US pints", "pt|pint|pints", "0.473176473"), ("US quarts", "qt|quart|quarts", "0.946352946"), ("US gallons", "gal|gallon|gallons", "3.785411784"),
    ("UK fluid ounces", "UK fl oz", "0.0284130625"), ("UK pints", "UK pt|uk pint", "0.56826125"), ("UK gallons", "UK gal|uk gallon", "4.54609"), ("Cubic inches", "in³|in3", "0.016387064"), ("Cubic feet", "ft³|ft3", "28.316846592"),
];
const AREA: &[Row] = &[
    ("Square millimeters", "mm²|mm2", "1e-6"), ("Square centimeters", "cm²|cm2", "0.0001"), ("Square meters", "m²|m2|mp|sqm", "1"), ("Ares", "ar", "100"), ("Hectares", "ha", "10000"), ("Square kilometers", "km²|km2", "1000000"),
    ("Square inches", "in²|in2", "0.00064516"), ("Square feet", "ft²|ft2|sqft", "0.09290304"), ("Square yards", "yd²|yd2", "0.83612736"), ("Acres", "ac", "4046.8564224"), ("Square miles", "mi²|mi2", "2589988.110336"),
];
const SPEED: &[Row] = &[("Kilometers per hour", "km/h|kmh|kph", "5:18"), ("Meters per second", "m/s|mps", "1"), ("Miles per hour", "mph", "0.44704"), ("Knots", "kn|kt", "463:900"), ("Feet per second", "ft/s|fps", "0.3048"), ("Speed of light", "c", "299792458")];
const TIME: &[Row] = &[
    ("Milliseconds", "ms", "0.001"), ("Microseconds", "µs|us", "1e-6"), ("Seconds", "s|sec|secs", "1"), ("Minutes", "min|mins", "60"), ("Hours", "h|hr|hrs", "3600"), ("Days", "d", "86400"), ("Weeks", "wk", "604800"), ("Months", "mo", "2629746"), ("Years", "y|yr|yrs", "31556952"),
];
const DATA: &[Row] = &[
    ("Bits", "bit", "1:8"), ("Bytes", "B", "1"), ("Kilobytes", "kB", "1e3"), ("Megabytes", "MB", "1e6"), ("Gigabytes", "GB", "1e9"), ("Terabytes", "TB", "1e12"), ("Petabytes", "PB", "1e15"), ("Kibibytes", "KiB", "1024"), ("Mebibytes", "MiB", "1048576"),
    ("Gibibytes", "GiB", "1073741824"), ("Tebibytes", "TiB", "1099511627776"), ("Kilobits", "kbit|kbps", "125"), ("Megabits", "Mbit|mbps", "125000"), ("Gigabits", "Gbit|gbps", "125000000"),
];
const ENERGY: &[Row] = &[
    ("Joules", "J", "1"), ("Kilojoules", "kJ", "1000"), ("Calories", "cal", "4.184"), ("Kilocalories", "kcal", "4184"), ("Watt-hours", "Wh", "3600"), ("Kilowatt-hours", "kWh", "3600000"), ("British thermal units", "BTU", "1055.05585262"),
    ("Foot-pounds", "ft·lb|ftlb", "1.3558179483314004"), ("Electronvolts", "eV", "1.602176634e-19"),
];
const POWER: &[Row] = &[("Watts", "W", "1"), ("Kilowatts", "kW", "1000"), ("Megawatts", "MW", "1000000"), ("Metric horsepower", "PS|cp|cv", "735.49875"), ("US horsepower", "hp", "745.69987158227022"), ("BTU per hour", "BTU/h", "1055.05585262:3600")];
const PRESSURE: &[Row] = &[("Pascals", "Pa", "1"), ("Hectopascals", "hPa|mbar", "100"), ("Kilopascals", "kPa", "1000"), ("Bars", "bar", "100000"), ("Atmospheres", "atm", "101325"), ("Pounds per square inch", "psi", "6894.757293168361"), ("Millimeters of mercury", "mmHg|torr", "101325:760")];
const ANGLE: &[Row] = &[("Degrees", "°|deg", "1"), ("Radians", "rad", "180:pi"), ("Gradians", "grad", "0.9"), ("Turns", "turn", "360"), ("Arcminutes", "arcmin", "1:60"), ("Arcseconds", "arcsec", "1:3600")];
/// Cu ce incepe fiecare fel: din, in.
const FIRST: [(usize, usize); 13] = [(0, 0), (3, 7), (2, 5), (0, 1), (2, 11), (2, 7), (0, 2), (4, 3), (4, 9), (3, 1), (1, 3), (3, 5), (0, 1)];

/// Codul, numele, cum se mai scrie in cautare.
const MONEY: [(&str, &str, &str); 66] = [
    ("EUR", "Euro", "€|euros"), ("USD", "US dollar", "$|dollar|dollars|usd"), ("RON", "Romanian leu", "lei|leu"), ("GBP", "British pound", "£|pound sterling"), ("CHF", "Swiss franc", "franc|francs"), ("JPY", "Japanese yen", "¥|yen"), ("MDL", "Moldovan leu", ""),
    ("AED", "UAE dirham", "dirham"), ("ALL", "Albanian lek", "lek"), ("AMD", "Armenian dram", ""), ("ARS", "Argentine peso", ""), ("AUD", "Australian dollar", ""), ("AZN", "Azerbaijani manat", ""), ("BAM", "Bosnian mark", ""), ("BRL", "Brazilian real", "real|reais"), ("CAD", "Canadian dollar", ""),
    ("CLP", "Chilean peso", ""), ("CNY", "Chinese yuan", "yuan|rmb"), ("COP", "Colombian peso", ""), ("CZK", "Czech koruna", "koruna"), ("DKK", "Danish krone", ""), ("DZD", "Algerian dinar", ""), ("EGP", "Egyptian pound", ""), ("GEL", "Georgian lari", "lari"), ("HKD", "Hong Kong dollar", ""), ("HUF", "Hungarian forint", "forint|forints"),
    ("IDR", "Indonesian rupiah", "rupiah"), ("ILS", "Israeli shekel", "shekel|shekels"), ("INR", "Indian rupee", "rupee|rupees"), ("ISK", "Icelandic krona", ""), ("JOD", "Jordanian dinar", ""), ("KES", "Kenyan shilling", ""), ("KRW", "South Korean won", "won"), ("KWD", "Kuwaiti dinar", ""), ("KZT", "Kazakhstani tenge", "tenge"), ("MAD", "Moroccan dirham", ""),
    ("MKD", "Macedonian denar", ""), ("MXN", "Mexican peso", ""), ("MYR", "Malaysian ringgit", "ringgit"), ("NGN", "Nigerian naira", "naira"), ("NOK", "Norwegian krone", ""), ("NZD", "New Zealand dollar", ""), ("PEN", "Peruvian sol", ""), ("PHP", "Philippine peso", ""), ("PKR", "Pakistani rupee", ""), ("PLN", "Polish zloty", "zloty|zł"), ("QAR", "Qatari riyal", ""),
    ("RSD", "Serbian dinar", ""), ("RUB", "Russian ruble", "₽|ruble|rubles"), ("SAR", "Saudi riyal", "riyal"), ("SEK", "Swedish krona", ""), ("SGD", "Singapore dollar", ""), ("THB", "Thai baht", "baht"), ("TND", "Tunisian dinar", ""), ("TRY", "Turkish lira", "₺|lira"), ("TWD", "Taiwan dollar", ""), ("UAH", "Ukrainian hryvnia", "₴|hryvnia"), ("UYU", "Uruguayan peso", ""),
    ("UZS", "Uzbekistani som", ""), ("VND", "Vietnamese dong", "dong"), ("XAF", "Central African franc", ""), ("XOF", "West African franc", ""), ("ZAR", "South African rand", "rand"), ("BTC", "Bitcoin", "₿|bitcoins"), ("ETH", "Ethereum", "ether"), ("XAU", "Gold, troy ounces", "gold"),
];

fn num(s: &str) -> Dec { if s == "pi" { PI } else { Dec::read(s).unwrap_or(ONE) } }
fn unit(r: &Row) -> Unit {
    let (sym, also) = r.1.split_once('|').unwrap_or((r.1, ""));
    let (k, by) = r.2.split_once(':').unwrap_or((r.2, "1"));
    Unit { name: r.0, sym, also, k: num(k), by: num(by), off: Dec::default() }
}
/// Unitatile felului `k`. La valute, doar cele al caror curs il stim.
pub fn all(k: usize) -> Vec<Unit> {
    let t = match k {
        0 => return money(),
        3 => { let u = |name, sym, also, k: &str, by: &str, off: &str| Unit { name, sym, also, k: num(k), by: num(by), off: num(off) }; return vec![u("Celsius", "°C", "c", "1", "1", "0"), u("Fahrenheit", "°F", "f", "5", "9", "-32"), u("Kelvin", "K", "", "1", "1", "-273.15")] }
        1 => LENGTH, 2 => WEIGHT, 4 => VOLUME, 5 => AREA, 6 => SPEED, 7 => TIME, 8 => DATA, 9 => ENERGY, 10 => POWER, 11 => PRESSURE, _ => ANGLE,
    };
    t.iter().map(unit).collect()
}
pub fn first(k: usize) -> (usize, usize) { FIRST[k] }
pub fn turn(v: Dec, a: &Unit, b: &Unit) -> Num {
    if a == b { return Ok(v) }
    // impartirile raman la urma, ca 1 inch sa fie chiar 2,54 cm
    let top = v.add(a.off).mul(a.k).mul(b.by);
    top.div(a.by.mul(b.k))?.sub(b.off).ok()
}

// ---------- cursul ----------
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Rates { /** cand l-am luat, in secunde de la 1970 */ pub at: u64, /** ziua pentru care e */ pub day: String, v: Vec<(String, Dec)> }
static RATES: Mutex<Option<Rates>> = Mutex::new(None);
static TRIED: AtomicU64 = AtomicU64::new(0);
const FRESH: u64 = 12 * 3600;

fn file() -> PathBuf {
    #[cfg(feature = "probe")]
    if let Some(p) = std::env::var_os("ABUR_VALUTE") { return p.into() }
    sys::here().join("valute.json")
}
fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) }
fn take(s: &[u8]) -> Option<Rates> {
    let v: serde_json::Value = serde_json::from_slice(s).ok()?;
    let list: Vec<(String, Dec)> = v["rates"].as_object()?.iter().filter_map(|(k, n)| Some((k.clone(), Dec::read(n.as_str()?)?))).filter(|x| !x.1.zero() && !x.1.neg()).collect();
    (list.len() > 5).then(|| Rates { at: v["at"].as_u64().unwrap_or(0), day: v["day"].as_str().unwrap_or("").into(), v: list })
}
/// Raspunsul de pe internet: un sir de {date, base, quote, rate}.
fn read(s: &[u8], at: u64) -> Option<Rates> {
    let v: serde_json::Value = serde_json::from_slice(s).ok()?;
    let mut r = Rates { at, day: String::new(), v: vec![("EUR".into(), ONE)] };
    for x in v.as_array()? {
        let (Some(q), Some(n)) = (x["quote"].as_str(), x["rate"].as_f64()) else { continue };
        if x["base"].as_str() != Some("EUR") || n <= 0. || !MONEY.iter().any(|m| m.0 == q) { continue }
        r.v.push((q.into(), Dec::of(n)));
        if let Some(d) = x["date"].as_str() { if d > r.day.as_str() { r.day = d.into() } }
    }
    (r.v.len() > 5).then_some(r)
}
fn write(r: &Rates) {
    let m: serde_json::Map<String, serde_json::Value> = r.v.iter().map(|(k, d)| (k.clone(), super::show(*d, false, 20).1.into())).collect();
    let (to, s) = (file(), serde_json::json!({ "at": r.at, "day": r.day, "rates": m }).to_string());
    let new = to.with_extension("nou");
    if std::fs::write(&new, s).is_err() || std::fs::rename(&new, &to).is_err() { let _ = std::fs::remove_file(&new); }
}
/// Cursul pe care il avem deja, oricat de vechi.
pub fn rates() -> Option<Rates> {
    let mut g = RATES.lock().unwrap();
    if g.is_none() { *g = std::fs::read(file()).ok().and_then(|b| take(&b)) }
    g.clone()
}
/// E de luat din nou? Dupa o incercare nereusita asteptam un minut.
pub fn stale() -> bool { let t = now(); rates().is_none_or(|r| t.saturating_sub(r.at) > FRESH) && t.saturating_sub(TRIED.load(SeqCst)) > 60 }
/// Ia cursul de pe internet; dureaza, deci se cheama de pe alt fir. Spune daca a reusit.
pub fn fetch() -> bool {
    TRIED.store(now(), SeqCst);
    let Some(r) = net::get("api.frankfurter.dev", "/v2/rates?base=EUR").and_then(|b| read(&b, now())) else { return false };
    write(&r);
    *RATES.lock().unwrap() = Some(r);
    true
}
fn money() -> Vec<Unit> {
    let Some(r) = rates().filter(|_| opts::on(S::Rates)) else { return vec![] };
    MONEY.iter().filter_map(|m| { let d = r.v.iter().find(|x| x.0 == m.0)?.1; Some(Unit { name: m.1, sym: m.0, also: m.2, k: ONE, by: d, off: Dec::default() }) }).collect()
}
/// Banii din setarile Windows, daca le stim cursul; altfel lei.
pub fn home(code: &str) -> usize { let v = money(); v.iter().position(|u| u.sym == code).or_else(|| v.iter().position(|u| u.sym == "RON")).unwrap_or(0) }

// ---------- in cautare ----------
/// Cat de bine se potriveste: semnul scris exact, apoi la fel dar cu alte litere, apoi numele.
fn fits(u: &Unit, w: &str) -> Option<u8> {
    let low = |s: &str| s.to_lowercase();
    let (n, l) = (low(u.name), low(w));
    if u.sym == w { Some(0) } else if low(u.sym) == l { Some(1) } else if !u.also.is_empty() && u.also.split('|').any(|a| low(a) == l) { Some(2) }
    else if n == l || n.strip_suffix('s') == Some(&l) { Some(3) } else { None }
}
/// „5 km in mi”, „100 eur to ron”, „72 f to c”: valoarea, din ce, in ce, cat face.
pub fn ask(q: &str, comma: bool) -> Option<(Dec, Unit, Unit, Dec)> {
    let q = q.trim();
    let cut = q.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '−' | ' ')))?;
    // semnul banilor poate sta si in fata: „$20 in lei”
    let (n, rest) = if cut == 0 { let c = q.chars().next().filter(|c| "$€£¥₽₺₴₿".contains(*c))?; let r = q[c.len_utf8()..].trim_start(); let e = r.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))?; (&r[..e], format!("{c} {}", &r[e..])) } else { (&q[..cut], q[cut..].to_string()) };
    let v = super::eval(n, super::How { comma, strict: true, ..Default::default() }).ok()?.0;
    let low = rest.to_lowercase();
    if low.len() != rest.len() { return None }
    let (i, l) = [" in ", " to ", " as ", "="].iter().filter_map(|w| low.rfind(w).map(|i| (i, w.len()))).max_by_key(|x| x.0)?;
    let (a, b) = (rest[..i].trim(), rest[i + l..].trim());
    if a.is_empty() || b.is_empty() { return None }
    let mut best: Option<(u8, Unit, Unit)> = None;
    for k in 1..=KINDS.len() {
        // valutele la urma: „c” si „f” sunt intai grade
        let v = all(k % KINDS.len());
        let near = |w: &str| v.iter().filter_map(|u| Some((fits(u, w)?, *u))).min_by_key(|x| x.0);
        if let (Some(x), Some(y)) = (near(a), near(b)) { if best.is_none_or(|t| x.0 + y.0 < t.0) { best = Some((x.0 + y.0, x.1, y.1)) } }
    }
    let (_, a, b) = best?;
    let to = turn(v, &a, &b).ok()?;
    Some((v, a, b, if MONEY.iter().any(|m| m.0 == b.sym) { coins(to) } else { to }))
}
/// Banii au doua zecimale; sumele sub unu, patru cifre.
pub fn coins(v: Dec) -> Dec { let x = v.exp10(); v.near(if x < 0 { 4 } else { x as u32 + 3 }) }
/// Cere cineva bani in cautare? Abia atunci merita adus cursul.
pub fn about_money(q: &str) -> bool {
    let low = q.to_lowercase();
    q.contains(|c: char| c.is_ascii_digit()) && [" in ", " to ", " as ", "="].iter().any(|w| low.contains(w)) && low.split(|c: char| !c.is_alphabetic() && !"$€£¥₽₺₴₿".contains(c)).any(|w| !w.is_empty() && MONEY.iter().any(|m| m.0.eq_ignore_ascii_case(w) || m.2.split('|').any(|a| !a.is_empty() && a == w)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn say(k: usize, v: &str, a: &str, b: &str) -> String {
        let u = all(k);
        let f = |s: &str| *u.iter().find(|u| u.sym == s).unwrap();
        super::super::show(turn(Dec::read(v).unwrap(), &f(a), &f(b)).unwrap(), false, 16).1
    }
    #[test] fn exact() {
        for (k, v, a, b, w) in [(1, "1", "in", "cm", "2.54"), (1, "1", "mi", "km", "1.609344"), (1, "26.2", "mi", "km", "42.1648128"), (2, "1", "lb", "oz", "16"), (2, "70", "kg", "lb", "154.3235835294143"), (3, "100", "°C", "°F", "212"), (3, "-40", "°F", "°C", "-40"),
            (3, "0", "K", "°C", "-273.15"), (3, "98.6", "°F", "°C", "37"), (4, "1", "gal", "L", "3.785411784"), (5, "1", "ha", "m²", "10000"), (5, "1", "mi²", "ac", "640"), (6, "100", "km/h", "mph", "62.1371192237334"), (6, "36", "km/h", "m/s", "10"), (6, "1", "kn", "km/h", "1.852"),
            (7, "1", "wk", "h", "168"), (8, "1", "GiB", "MiB", "1024"), (8, "100", "Mbit", "MB", "12.5"), (8, "1", "B", "bit", "8"), (9, "1", "kWh", "kJ", "3600"), (10, "100", "PS", "kW", "73.549875"), (11, "1", "atm", "mmHg", "760"), (12, "180", "°", "rad", "3.141592653589793"), (12, "1", "turn", "arcsec", "1296000")] { assert_eq!(say(k, v, a, b), w, "{v} {a} {b}") }
    }
    #[test] fn there_and_back() {
        for k in 1..KINDS.len() {
            let u = all(k);
            let (a, b) = first(k);
            assert!(u.len() > a.max(b) && a != b, "{k}");
            for (i, x) in u.iter().enumerate() { for y in &u[i + 1..] { assert!(x.sym != y.sym && x.name != y.name); let v = Dec::read("12.5").unwrap(); let d = turn(turn(v, x, y).unwrap(), y, x).unwrap().sub(v); assert!(d.zero() || d.exp10() < -14, "{} {} {d:?}", x.sym, y.sym) } }
        }
    }
    const NET: &[u8] = br#"[{"date":"2027-01-01","base":"EUR","quote":"AAVE","rate":0.011},{"date":"2027-01-02","base":"EUR","quote":"RON","rate":5.3534},{"date":"2027-01-01","base":"EUR","quote":"USD","rate":1.0601},{"date":"2027-01-02","base":"EUR","quote":"GBP","rate":0.83329},
        {"date":"2027-01-02","base":"EUR","quote":"JPY","rate":172.4},{"date":"2027-01-02","base":"EUR","quote":"CHF","rate":0.92},{"date":"2027-01-02","base":"EUR","quote":"BTC","rate":0.0000115},{"date":"2027-01-02","base":"EUR","quote":"PLN","rate":-1}]"#;
    #[test] fn money_and_search() {
        assert!(read(b"[]", 1).is_none() && read(b"<html>", 1).is_none() && take(b"{}").is_none());
        let r = read(NET, 7).unwrap();
        assert_eq!((r.at, r.day.as_str(), r.v.len()), (7, "2027-01-02", 7));
        let j = serde_json::json!({ "at": 7, "day": "2027-01-02", "rates": r.v.iter().map(|(k, d)| (k.clone(), super::super::show(*d, false, 20).1.into())).collect::<serde_json::Map<_, _>>() }).to_string();
        assert_eq!(take(j.as_bytes()).unwrap().v.len(), 7);
        *RATES.lock().unwrap() = Some(r);
        assert_eq!(say(0, "100", "EUR", "RON"), "535.34"); assert_eq!(say(0, "1", "BTC", "EUR").split('.').next(), Some("86956")); assert_eq!(home("USD"), 1); assert_eq!(all(0)[home("XXX")].sym, "RON");
        let t = |q: &str| ask(q, false).map(|x| (x.1.sym, x.2.sym, super::super::show(x.3, false, 8).1));
        for (q, w) in [("5 km in mi", ("km", "mi", "3.106856")), ("100 eur to ron", ("EUR", "RON", "535.34")), ("72 f to c", ("°F", "°C", "22.222222")), ("10 in in cm", ("in", "cm", "25.4")), ("$20 in lei", ("USD", "RON", "101")), ("5ft in cm", ("ft", "cm", "152.4")),
            ("-5 C to F", ("°C", "°F", "23")), ("1 GB in MB", ("GB", "MB", "1000")), ("3 kilometers in meters", ("km", "m", "3000")), ("1,5 h to min", ("h", "min", "90")), ("200 mbps to MB", ("Mbit", "MB", "25")), ("1 fl oz in ml", ("fl oz", "ml", "29.57353")), ("2 pints in ml", ("pt", "ml", "946.35295"))] { assert_eq!(t(q), Some((w.0, w.1, w.2.to_string())), "{q}") }
        for q in ["", "km in mi", "5 km", "5 km in", "how to cook", "5 in", "2 apples in kg", "5 km in kg", "minecraft to go", "7 to 9"] { assert_eq!(t(q), None, "{q}") }
        assert!(about_money("100 eur to ron") && about_money("$20 in lei") && !about_money("5 km in mi") && !about_money("euro truck") && !about_money("5 eur"));
    }
}
