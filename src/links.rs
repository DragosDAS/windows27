//! Linkuri fara coada de urmarire: ce-i spune site-ului cine ti l-a trimis si de unde, nu unde duce. Restul ramane
//! litera cu litera cum era. Un link semnat nu se atinge: schimbat, nu s-ar mai deschide.
const ANY: &[&str] = &["fbclid", "gclid", "gbraid", "wbraid", "dclid", "msclkid", "yclid", "twclid", "ttclid", "srsltid", "igsh", "igshid", "mc_cid", "mc_eid", "mkt_tok", "_ga", "_gl", "_hsenc", "_hsmi", "vero_id", "oly_enc_id", "oly_anon_id", "_trkparms", "_trksid"];
const SEALED: &[&str] = &["signature", "sig", "sign", "hmac", "hash", "x-amz-signature", "x-goog-signature"];
/// Ce mai pune fiecare site de la el.
const SITES: &[(&[&str], &[&str])] = &[
    (&["youtube.com", "youtu.be"], &["si", "feature", "pp", "ab_channel"]),
    (&["spotify.com"], &["si", "dlsi"]),
    (&["tiktok.com"], &["_r", "_t", "is_from_webapp", "is_copy_url", "sender_device", "sender_web_id", "web_id"]),
    (&["reddit.com"], &["share_id", "rdt"]),
    (&["facebook.com"], &["mibextid", "rdid", "share_url", "__tn__"]),
    (&["threads.net", "threads.com"], &["xmt", "slof"]),
    (&["linkedin.com"], &["trk", "trackingid", "lipi", "rcm"]),
];
const AMAZON: &[&str] = &["ref", "ref_", "qid", "sr", "crid", "sprefix", "dib", "dib_tag", "content-id"];
const ALI: &[&str] = &["spm", "scm", "pvid", "algo_pvid", "algo_exp_id", "pdp_npi", "pdp_ext_f", "curpageloguid", "utparam-url"];

pub fn host(url: &str) -> Option<String> {
    let s = url.split_once("://")?.1;
    let s = &s[..s.find(['/', '?', '#', '\\']).unwrap_or(s.len())];
    // cu nume si parola in fata nu e un link de trimis cuiva
    if s.contains('@') { return None }
    Some(s.split(':').next()?.to_ascii_lowercase())
}
/// Linkul curatat; nimic daca nu e un link sau daca era deja curat.
pub fn clean(s: &str) -> Option<String> {
    let t = s.trim();
    if !crate::clip::link(t) { return None }
    let h = host(t)?;
    let on = |d: &str| h == d || h.strip_suffix(d).is_some_and(|r| r.ends_with('.'));
    let (body, tail) = t.split_at(t.find('#').unwrap_or(t.len()));
    let (path, query) = body.split_once('?').map_or((body, None), |(p, q)| (p, Some(q)));
    let shop = |n: &str| h.split('.').any(|l| l == n);
    let (amazon, ali) = (shop("amazon"), shop("aliexpress"));
    let name = |p: &str| p.split('=').next().unwrap_or("").to_ascii_lowercase();
    let parts: Vec<&str> = query.map_or(vec![], |q| q.split('&').collect());
    if parts.iter().any(|p| SEALED.contains(&name(p).as_str())) { return None }
    let junk = |p: &str| {
        let n = name(p);
        let n = n.as_str();
        n.starts_with("utm_") || ANY.contains(&n)
            || SITES.iter().any(|(d, v)| v.contains(&n) && d.iter().any(|d| on(d)))
            || on("facebook.com") && n.starts_with("__cft__")
            || (on("x.com") || on("twitter.com")) && (matches!(n, "ref_src" | "ref_url") || path.contains("/status/") && matches!(n, "s" | "t"))
            || amazon && (AMAZON.contains(&n) || n.starts_with("pd_rd_") || n.starts_with("pf_rd_"))
            || ali && ALI.contains(&n)
    };
    let kept: Vec<&str> = parts.iter().filter(|p| !junk(p)).copied().collect();
    // Amazon isi pune semnul si in drum
    let short = if amazon { &path[..path.rfind("/ref=").unwrap_or(path.len())] } else { path };
    if kept.len() == parts.len() && short.len() == path.len() { return None }
    Some(format!("{short}{}{}{tail}", if kept.is_empty() { "" } else { "?" }, kept.join("&")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn only_the_tail_goes() {
        for (a, b) in [
            ("https://youtu.be/dQw4w9WgXcQ?si=AbC_d-1", "https://youtu.be/dQw4w9WgXcQ"),
            ("https://youtu.be/dQw4w9WgXcQ?si=AbC&t=42", "https://youtu.be/dQw4w9WgXcQ?t=42"),
            ("https://www.youtube.com/watch?v=abc&list=PL1&index=2&pp=iAQB&ab_channel=Some", "https://www.youtube.com/watch?v=abc&list=PL1&index=2"),
            ("  https://open.spotify.com/track/1?si=2\r\n", "https://open.spotify.com/track/1"),
            ("https://x.com/a/status/1?s=46&t=abc", "https://x.com/a/status/1"),
            ("https://www.instagram.com/reel/A/?igsh=abc==", "https://www.instagram.com/reel/A/"),
            ("https://shop.example/p?id=7&utm_source=a&utm_medium=b&color=red%20x#size", "https://shop.example/p?id=7&color=red%20x#size"),
            ("https://www.amazon.de/Some-Thing/dp/B0ABC/ref=sr_1_3?crid=1&dib=x&qid=1&sr=8-3&th=1&tag=me-21", "https://www.amazon.de/Some-Thing/dp/B0ABC?th=1&tag=me-21"),
            ("https://www.tiktok.com/@a/video/1?is_from_webapp=1&sender_device=pc", "https://www.tiktok.com/@a/video/1"),
            ("https://WWW.Example.com/?FBCLID=1", "https://WWW.Example.com/"),
        ] { assert_eq!(clean(a).as_deref(), Some(b)) }
    }
    #[test] fn the_rest_is_left_alone() {
        for a in [
            "https://youtu.be/dQw4w9WgXcQ?t=42", "https://example.com/?si=1&feature=2&t=3&s=4&ref=5", "https://x.com/search?q=rust&t=1", "not a link ?utm_source=a", "see https://a.b/?utm_source=a",
            "https://files.example/x?utm_source=a&signature=abc", "https://b.s3.amazonaws.com/x?X-Amz-Signature=1&utm_source=2", "https://notyoutube.com/?si=1", "https://a:b@example.com/?utm_source=a", "https://example.com/#?utm_source=a",
            "https://www.youtube.com/", "https://example.com/?", "ftp://a.b/?utm_source=1", "",
        ] { assert_eq!(clean(a), None, "{a}") }
    }
}
