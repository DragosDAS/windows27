use std::{env, fs, path::Path};

fn main() {
    // RivaTuner citeste aceasta variabila exportata din exe si nu mai deseneaza / nu mai agata nimic in procesul nostru.
    println!("cargo:rustc-link-arg-bins=/EXPORT:RTSSHooksCompatibility,DATA");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/abur.ico");
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("abur.res");
    fs::write(&out, res(&fs::read("assets/abur.ico").unwrap())).unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// Iconita exe-ului, in formatul pe care il ia direct link.exe: fiecare marime aparte, apoi lista lor.
fn res(ico: &[u8]) -> Vec<u8> {
    let (icon, group) = (3, 14);
    let u16at = |i: usize| u16::from_le_bytes([ico[i], ico[i + 1]]);
    let u32at = |i: usize| u32::from_le_bytes(ico[i..i + 4].try_into().unwrap()) as usize;
    let mut out = entry(0, 0, &[]);
    let mut list = ico[..6].to_vec();
    for n in 0..u16at(4) {
        let e = 6 + n as usize * 16;
        out.extend(entry(icon, n + 1, &ico[u32at(e + 12)..][..u32at(e + 8)]));
        list.extend(&ico[e..e + 12]);
        list.extend((n + 1).to_le_bytes());
    }
    out.extend(entry(group, 1, &list));
    out.extend(entry(16, 1, &about(&env::var("CARGO_PKG_VERSION").unwrap())));
    out
}
/// Numele si versiunea din Properties > Details; semnarea cere sa fie aceleasi la fiecare versiune.
fn about(ver: &str) -> Vec<u8> {
    let n: Vec<u16> = ver.split('.').map(|x| x.parse().unwrap()).collect();
    let (hi, lo) = ((n[0] as u32) << 16 | n[1] as u32, (n[2] as u32) << 16);
    let fixed: Vec<u8> = [0xFEEF04BDu32, 0x10000, hi, lo, hi, lo, 0x3F, 0, 0x40004, 1, 0, 0, 0].iter().flat_map(|x| x.to_le_bytes()).collect();
    let text = [("FileDescription", "Abur"), ("FileVersion", ver), ("InternalName", "Abur"), ("LegalCopyright", "DragosDAS and contributors"), ("OriginalFilename", "Abur.exe"), ("ProductName", "Abur"), ("ProductVersion", ver)];
    let text: Vec<_> = text.iter().map(|(k, v)| { let v: Vec<u8> = v.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect(); node(k, 1, v.len() as u16 / 2, &v, &[]) }).collect();
    let text = node("StringFileInfo", 1, 0, &[], &[node("040904B0", 1, 0, &[], &text)]);
    let lang = node("VarFileInfo", 1, 0, &[], &[node("Translation", 0, 4, &[9, 4, 0xB0, 4], &[])]);
    node("VS_VERSION_INFO", 0, fixed.len() as u16, &fixed, &[text, lang])
}
/// O bucata din datele versiunii: lungimile, numele, valoarea, apoi ce tine in ea, toate la multiplu de patru.
fn node(key: &str, text: u16, len: u16, val: &[u8], kids: &[Vec<u8>]) -> Vec<u8> {
    let mut v: Vec<u8> = [0, len, text].into_iter().chain(key.encode_utf16()).chain([0]).flat_map(|x| x.to_le_bytes()).collect();
    for part in std::iter::once(val).chain(kids.iter().map(|k| &k[..])) { v.resize(v.len().next_multiple_of(4), 0); v.extend(part) }
    let n = (v.len() as u16).to_le_bytes();
    v[..2].copy_from_slice(&n);
    v
}
fn entry(kind: u16, id: u16, data: &[u8]) -> Vec<u8> {
    let mut v = (data.len() as u32).to_le_bytes().to_vec();
    v.extend(32u32.to_le_bytes());
    for x in [0xFFFF, kind, 0xFFFF, id] { v.extend(x.to_le_bytes()) }
    // versiunea datelor, apoi cum se tin in memorie si limba (neutra)
    v.extend([0; 4]); v.extend([if kind == 0 { 0 } else { 0x30 }, if kind == 0 { 0 } else { 0x10 }, 0, 0]); v.extend([0; 8]);
    v.extend(data);
    v.resize(v.len().next_multiple_of(4), 0);
    v
}
