//! Cat HTTP ii trebuie unei trimiteri de fisiere. Tot ce vine e scris de altcineva: nimic nu se crede pe cuvant si nimic nu creste fara margine.
use std::io::{self, BufRead, Read, Write};
use std::time::{Duration, Instant};

pub fn bad(s: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, s) }
/// Primul rand si ce ne intereseaza din antet.
#[derive(Default, Debug)]
pub struct Head { pub first: String, pub size: Option<u64>, pub parts: bool, /** dupa raspuns inchide */ pub close: bool, /** asteapta un semn inainte sa trimita */ pub wait: bool }

fn line(r: &mut impl BufRead, room: &mut usize, by: Instant) -> io::Result<Option<String>> {
    let mut v = vec![];
    loop {
        if Instant::now() > by { return Err(bad("prea incet")) }
        let b = r.fill_buf()?;
        if b.is_empty() { return if v.is_empty() { Ok(None) } else { Err(bad("taiat")) } }
        let (n, end) = match b.iter().position(|c| *c == b'\n') { Some(i) => (i + 1, true), None => (b.len(), false) };
        if n > *room { return Err(bad("antet prea lung")) }
        *room -= n;
        v.extend_from_slice(&b[..n]);
        r.consume(n);
        if end { break }
    }
    while v.last().is_some_and(|c| *c == b'\n' || *c == b'\r') { v.pop(); }
    String::from_utf8(v).map(Some).map_err(|_| bad("antet ciudat"))
}
/// `None`: celalalt a terminat si a inchis.
pub fn head(r: &mut impl BufRead) -> io::Result<Option<Head>> {
    let (mut room, by) = (16 << 10, Instant::now() + Duration::from_secs(20));
    let Some(first) = line(r, &mut room, by)? else { return Ok(None) };
    let mut h = Head { close: first.contains("HTTP/1.0"), first, ..Default::default() };
    loop {
        let Some(l) = line(r, &mut room, by)? else { return Err(bad("taiat")) };
        if l.is_empty() { return Ok(Some(h)) }
        let Some((k, v)) = l.split_once(':') else { return Err(bad("antet ciudat")) };
        let v = v.trim();
        match k.trim().to_ascii_lowercase().as_str() {
            "content-length" => { let n = v.parse().map_err(|_| bad("marime ciudata"))?; if h.size.is_some_and(|x| x != n) { return Err(bad("doua marimi")) } h.size = Some(n) }
            "transfer-encoding" => if v.eq_ignore_ascii_case("chunked") { h.parts = true } else { return Err(bad("fel necunoscut")) },
            "connection" => h.close = v.eq_ignore_ascii_case("close"),
            "expect" => h.wait = v.eq_ignore_ascii_case("100-continue"),
            _ => {}
        }
    }
}
/// Ce vine dupa antet: atat cat s-a spus, pe bucati, sau (la raspunsuri) pana se inchide.
pub struct Body<'a, R> { r: &'a mut R, left: u64, kind: Kind }
#[derive(PartialEq)]
enum Kind { Size, Parts, /** ultima bucata a trecut */ Done, End }
impl<'a, R: BufRead> Body<'a, R> {
    pub fn new(r: &'a mut R, h: &Head, answer: bool) -> Self {
        let kind = if h.parts { Kind::Parts } else if h.size.is_none() && answer { Kind::End } else { Kind::Size };
        Body { r, left: if h.parts { 0 } else { h.size.unwrap_or(0) }, kind }
    }
    /// Tot ce urmeaza, daca nu trece de `max`.
    pub fn all(mut self, max: usize) -> io::Result<Vec<u8>> {
        let mut v = vec![];
        (&mut self).take(max as u64 + 1).read_to_end(&mut v)?;
        if v.len() > max { Err(bad("prea mare")) } else { Ok(v) }
    }
}
impl<R: BufRead> Read for Body<'_, R> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        if to.is_empty() || self.kind == Kind::Done { return Ok(0) }
        if self.kind == Kind::End { return self.r.read(to) }
        if self.left == 0 {
            if self.kind == Kind::Size { return Ok(0) }
            let by = Instant::now() + Duration::from_secs(20);
            let n = line(self.r, &mut 256, by)?.ok_or_else(|| bad("taiat"))?;
            let n = n.split(';').next().unwrap_or("").trim();
            self.left = u64::from_str_radix(n, 16).ok().filter(|_| !n.starts_with('+')).ok_or_else(|| bad("bucata ciudata"))?;
            if self.left == 0 {
                let mut room = 4096;
                while !line(self.r, &mut room, by)?.ok_or_else(|| bad("taiat"))?.is_empty() {}
                self.kind = Kind::Done;
                return Ok(0)
            }
        }
        let n = self.left.min(to.len() as u64) as usize;
        let n = self.r.read(&mut to[..n])?;
        if n == 0 { return Err(bad("taiat")) }
        self.left -= n as u64;
        if self.left == 0 && self.kind == Kind::Parts && !line(self.r, &mut 8, Instant::now() + Duration::from_secs(20))?.is_some_and(|l| l.is_empty()) { return Err(bad("bucata ciudata")) }
        Ok(n)
    }
}
pub fn reply(w: &mut impl Write, code: u16, json: &str, close: bool) -> io::Result<()> {
    let name = match code { 200 => "OK", 204 => "No Content", 400 => "Bad Request", 403 => "Forbidden", 404 => "Not Found", 409 => "Conflict", 413 => "Content Too Large", 429 => "Too Many Requests", _ => "Internal Server Error" };
    let size = if code == 204 { String::new() } else { format!("Content-Length: {}\r\n", json.len()) };
    let kind = if json.is_empty() { "" } else { "Content-Type: application/json; charset=utf-8\r\n" };
    w.write_all(format!("HTTP/1.1 {code} {name}\r\n{kind}{size}{}\r\n{json}", if close { "Connection: close\r\n" } else { "" }).as_bytes())
}
/// Drumul si ce urmeaza dupa semnul de intrebare.
pub fn split(s: &str) -> (&str, Vec<(String, String)>) {
    let (p, q) = s.split_once('?').unwrap_or((s, ""));
    (p, q.split('&').filter(|x| !x.is_empty()).map(|x| { let (k, v) = x.split_once('=').unwrap_or((x, "")); (plain(k), plain(v)) }).collect())
}
fn plain(s: &str) -> String {
    let (b, mut v, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let hex = |c: Option<&u8>| c.and_then(|c| (*c as char).to_digit(16));
        match (b[i], hex(b.get(i + 1)), hex(b.get(i + 2))) { (b'%', Some(h), Some(l)) => { v.push((h * 16 + l) as u8); i += 3 } (b'+', ..) => { v.push(b' '); i += 1 } (c, ..) => { v.push(c); i += 1 } }
    }
    String::from_utf8_lossy(&v).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;
    fn body(s: &str) -> io::Result<Vec<u8>> { let mut r = BufReader::with_capacity(7, s.as_bytes()); let h = head(&mut r)?.unwrap(); Body::new(&mut r, &h, false).all(1000) }
    #[test] fn reads_what_was_sent() {
        assert_eq!(body("POST /a HTTP/1.1\r\nContent-Length: 5\r\n\r\nhelloREST").unwrap(), b"hello");
        assert_eq!(body("POST /a HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWiki\r\n6;x=y\r\npedia \r\n0\r\nA: b\r\n\r\nREST").unwrap(), b"Wikipedia ");
        assert_eq!(body("GET / HTTP/1.1\r\n\r\n").unwrap(), b"");
        assert!(head(&mut &b""[..]).unwrap().is_none());
    }
    #[test] fn refuses_what_makes_no_sense() {
        for s in ["POST / HTTP/1.1\r\nContent-Length: -5\r\n\r\n", "POST / HTTP/1.1\r\nContent-Length: 5\r\nContent-Length: 6\r\n\r\nhello", "POST / HTTP/1.1\r\nContent-Length: 9\r\n\r\nhello", "POST / HTTP/1.1\r\nTransfer-Encoding: gzip\r\n\r\n",
            "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n", "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n-1\r\n", "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffffff\r\n", "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabcdef\r\n", "POST / HTTP/1.1\r\nfara doua puncte\r\n\r\n", "POST / HTTP/1.1\r\n"] { assert!(body(s).is_err(), "{s:?}") }
        assert!(body(&format!("POST / HTTP/1.1\r\nContent-Length: 2000\r\n\r\n{}", "a".repeat(2000))).is_err());
        assert!(body(&format!("POST / HTTP/1.1\r\nA: {}\r\n\r\n", "a".repeat(20000))).is_err());
    }
    #[test] fn takes_addresses_apart() {
        let (p, q) = split("/api/x?sessionId=a%2Fb&token=1+2&gol&rau=%zz%4");
        assert_eq!((p, q.len()), ("/api/x", 4));
        assert_eq!((q[0].1.as_str(), q[1].1.as_str(), q[3].1.as_str()), ("a/b", "1 2", "%zz%4"));
    }
}
