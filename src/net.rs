//! Internet, doar pentru trei lucruri: versuri (lrclib.net), vreme (open-meteo.com) si versiunile noi (github.com).
use serde_json::Value;
use windows::core::*;
use windows::Win32::Networking::WinHttp::*;

pub fn get(host: &str, path: &str) -> Option<Vec<u8>> { pull(host, path, 2 << 20, |_| {}) }
/// Cel mult `max` octeti; `tell` afla cat a venit pana acum.
pub fn pull(host: &str, path: &str, max: usize, tell: impl Fn(usize)) -> Option<Vec<u8>> {
    let (port, safe) = (INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_FLAG_SECURE);
    // in probe, in loc de GitHub raspunde un server de pe acest PC
    #[cfg(feature = "probe")]
    let own = std::env::var("ABUR_SERVER").ok().filter(|_| host.ends_with("github.com"));
    #[cfg(feature = "probe")]
    let (host, port, safe) = match own.as_ref().and_then(|x| x.split_once(':')) { Some((h, p)) => (h, p.parse().unwrap_or(0), WINHTTP_OPEN_REQUEST_FLAGS(0)), None => (host, port, safe) };
    unsafe {
        let s = WinHttpOpen(w!("Abur"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0);
        if s.is_null() { return None }
        let _ = WinHttpSetTimeouts(s, 5000, 5000, 8000, 8000);
        let c = WinHttpConnect(s, &HSTRING::from(host), port, 0);
        let q = WinHttpOpenRequest(c, w!("GET"), &HSTRING::from(path), None, None, std::ptr::null(), safe);
        let mut out = None;
        if !q.is_null() && WinHttpSendRequest(q, None, None, 0, 0, 0).is_ok() && WinHttpReceiveResponse(q, std::ptr::null_mut()).is_ok() {
            let (mut code, mut n) = (0u32, 4u32);
            let _ = WinHttpQueryHeaders(q, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut());
            if code == 200 {
                let mut v = vec![];
                let mut b = [0u8; 16384];
                loop {
                    let mut n = 0;
                    if WinHttpReadData(q, b.as_mut_ptr() as _, b.len() as u32, &mut n).is_err() || n == 0 || v.len() > max { break }
                    v.extend_from_slice(&b[..n as usize]);
                    tell(v.len());
                }
                out = Some(v);
            }
        }
        for h in [q, c, s] { if !h.is_null() { let _ = WinHttpCloseHandle(h); } }
        out
    }
}
pub fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
fn json(host: &str, path: &str) -> Option<Value> { serde_json::from_slice(&get(host, path)?).ok() }

/// Versuri cu timp: (milisecunde, rand).
pub type Lyrics = Vec<(i64, String)>;
pub fn lyrics(title: &str, artist: &str, secs: i64) -> Lyrics {
    let base = format!("artist_name={}&track_name={}", enc(artist), enc(title));
    let pick = |v: &Value| v["syncedLyrics"].as_str().map(lrc).filter(|l| !l.is_empty());
    json("lrclib.net", &format!("/api/get?{base}&duration={secs}")).as_ref().and_then(pick)
        .or_else(|| {
            let v = json("lrclib.net", &format!("/api/search?{base}"))?;
            v.as_array()?.iter().filter(|x| secs == 0 || (x["duration"].as_f64().unwrap_or(0.) as i64 - secs).abs() < 6).find_map(pick)
        })
        .unwrap_or_default()
}
fn lrc(s: &str) -> Lyrics {
    s.lines().filter_map(|l| {
        let (t, rest) = l.strip_prefix('[')?.split_once(']')?;
        let (m, sec) = t.split_once(':')?;
        Some((m.parse::<i64>().ok()? * 60000 + (sec.parse::<f64>().ok()? * 1000.) as i64, rest.trim().to_string()))
    }).collect()
}

#[derive(Clone, Default)]
pub struct Weather { pub now: f32, pub code: i64, pub day: bool, pub hi: f32, pub lo: f32 }
pub fn place(city: &str) -> Option<(String, f64, f64)> {
    let v = json("geocoding-api.open-meteo.com", &format!("/v1/search?name={}&count=1&language=en", enc(city)))?;
    let p = v["results"].get(0)?;
    Some((p["name"].as_str()?.into(), p["latitude"].as_f64()?, p["longitude"].as_f64()?))
}
pub fn weather(lat: f64, lon: f64) -> Option<Weather> {
    let v = json("api.open-meteo.com", &format!("/v1/forecast?latitude={lat:.2}&longitude={lon:.2}&current=temperature_2m,weather_code,is_day&daily=temperature_2m_max,temperature_2m_min&forecast_days=1&timezone=auto"))?;
    let c = &v["current"];
    Some(Weather {
        now: c["temperature_2m"].as_f64()? as f32, code: c["weather_code"].as_i64()?, day: c["is_day"].as_i64() == Some(1),
        hi: v["daily"]["temperature_2m_max"][0].as_f64()? as f32, lo: v["daily"]["temperature_2m_min"][0].as_f64()? as f32,
    })
}
pub fn sky(code: i64, day: bool) -> (char, &'static str) {
    match code {
        0 => (if day { '\u{E706}' } else { '\u{E708}' }, "Clear"),
        1 | 2 => (if day { '\u{E706}' } else { '\u{E708}' }, "Partly cloudy"),
        3 => ('\u{E753}', "Cloudy"),
        45 | 48 => ('\u{E753}', "Fog"),
        51..=67 | 80..=82 => ('\u{EB42}', "Rain"),
        71..=77 | 85 | 86 => ('\u{E9CA}', "Snow"),
        95.. => ('\u{E945}', "Storm"),
        _ => ('\u{E753}', ""),
    }
}
