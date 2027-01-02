//! Conexiunea criptata, facuta de Windows (Schannel). Fiecare aparat are certificatul lui, facut pe loc; al nostru e
//! legat de o cheie care sta in depozitul Windows al contului tau si nu iese de acolo.
use crate::sys;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authentication::Identity::*;
use windows::Win32::Security::Credentials::SecHandle;
use windows::Win32::Security::Cryptography::*;

/// Cine suntem: certificatul, cu dreptul de a raspunde in numele lui, si amprenta dupa care ne stiu ceilalti.
pub struct Own { inn: SecHandle, out: SecHandle, pub mark: String }
unsafe impl Send for Own {}
unsafe impl Sync for Own {}

pub fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02X}")).collect() }
/// Amprenta unui certificat: SHA-256 din octetii lui.
pub unsafe fn mark(c: *const CERT_CONTEXT) -> String {
    let mut h = [0u8; 32];
    let _ = BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, std::slice::from_raw_parts((*c).pbCertEncoded, (*c).cbCertEncoded as usize), &mut h);
    hex(&h)
}
impl Own {
    pub fn get() -> Option<Own> { unsafe { Self::make().map_err(|e| crate::log(&format!("aproape, certificat: {e}"))).ok() } }
    unsafe fn make() -> Result<Own> {
        const KEEP: PCWSTR = w!("AburCertificat");
        let mut prov = NCRYPT_PROV_HANDLE::default();
        NCryptOpenStorageProvider(&mut prov, MS_KEY_STORAGE_PROVIDER, 0)?;
        // probele au cheia lor
        let mut name = sys::wide(&if cfg!(test) { "Abur nearby test".into() } else { format!("Abur nearby{}", if cfg!(feature = "probe") { std::env::var("ABUR_CHEIE").unwrap_or_default() } else { String::new() }) });
        let (mut store, mut key) = (sys::wide("Microsoft Software Key Storage Provider"), NCRYPT_KEY_HANDLE::default());
        let at = PCWSTR(name.as_ptr());
        if NCryptOpenKey(prov, &mut key, at, CERT_KEY_SPEC(0), NCRYPT_FLAGS(0)).is_err() {
            NCryptCreatePersistedKey(prov, &mut key, w!("RSA"), at, CERT_KEY_SPEC(0), NCRYPT_FLAGS(0))?;
            NCryptSetProperty(NCRYPT_HANDLE(key.0), w!("Length"), &2048u32.to_le_bytes(), NCRYPT_FLAGS(0))?;
            NCryptFinalizeKey(key, NCRYPT_FLAGS(0))?;
        }
        let info = CRYPT_KEY_PROV_INFO { pwszContainerName: PWSTR(name.as_mut_ptr()), pwszProvName: PWSTR(store.as_mut_ptr()), ..Default::default() };
        // certificatul sta langa cheie, ca amprenta sa ramana aceeasi si maine
        let (mut b, mut n) = (vec![0u8; 4096], 0);
        let mut cert: *const CERT_CONTEXT = std::ptr::null();
        if NCryptGetProperty(NCRYPT_HANDLE(key.0), KEEP, Some(&mut b), &mut n, windows::Win32::Security::OBJECT_SECURITY_INFORMATION(0)).is_ok() { cert = CertCreateCertificateContext(X509_ASN_ENCODING, &b[..(n as usize).min(4096)]) }
        if cert.is_null() {
            let (mut who, mut n) = ([0u8; 64], 64);
            CertStrToNameW(X509_ASN_ENCODING, w!("CN=Abur"), CERT_X500_NAME_STR, None, Some(who.as_mut_ptr()), &mut n, None)?;
            let who = CRYPT_INTEGER_BLOB { cbData: n, pbData: who.as_mut_ptr() };
            let how = CRYPT_ALGORITHM_IDENTIFIER { pszObjId: PSTR(s!("1.2.840.113549.1.1.11").0 as _), ..Default::default() };
            let mut end = windows::Win32::System::SystemInformation::GetSystemTime();
            (end.wYear, end.wDay) = (end.wYear + 10, end.wDay.min(28));
            cert = CertCreateSelfSignCertificate(Some(HCRYPTPROV_OR_NCRYPT_KEY_HANDLE(key.0)), &who, CERT_CREATE_SELFSIGN_FLAGS(0), Some(&info), Some(&how), None, Some(&end), None);
            if cert.is_null() { return Err(Error::from_thread()) }
            let _ = NCryptSetProperty(NCRYPT_HANDLE(key.0), KEEP, std::slice::from_raw_parts((*cert).pbCertEncoded, (*cert).cbCertEncoded as usize), NCRYPT_PERSIST_FLAG);
        }
        let _ = NCryptFreeObject(NCRYPT_HANDLE(key.0));
        let _ = NCryptFreeObject(NCRYPT_HANDLE(prov.0));
        CertSetCertificateContextProperty(cert, CERT_KEY_PROV_INFO_PROP_ID, 0, Some(&info as *const _ as _))?;
        let mut list = [cert as *mut CERT_CONTEXT];
        let mut have = |side, flags| {
            let c = SCH_CREDENTIALS { dwVersion: SCH_CREDENTIALS_VERSION, cCreds: 1, paCred: list.as_mut_ptr(), dwFlags: flags, ..Default::default() };
            let mut h = SecHandle::default();
            AcquireCredentialsHandleW(None, UNISP_NAME_W, side, None, Some(&c as *const _ as _), None, None, &mut h, None).map(|_| h)
        };
        // certificatul celuilalt nu e semnat de nimeni: il verificam noi, dupa amprenta
        let (inn, out) = (have(SECPKG_CRED_INBOUND, 0)?, have(SECPKG_CRED_OUTBOUND, (SCH_CRED_MANUAL_CRED_VALIDATION | SCH_CRED_NO_DEFAULT_CREDS).0)?);
        Ok(Own { inn, out, mark: mark(cert) })
    }
}
#[cfg(test)]
pub fn forget(name: &str) {
    unsafe {
        let (mut prov, mut key, n) = (NCRYPT_PROV_HANDLE::default(), NCRYPT_KEY_HANDLE::default(), sys::wide(name));
        if NCryptOpenStorageProvider(&mut prov, MS_KEY_STORAGE_PROVIDER, 0).is_ok() && NCryptOpenKey(prov, &mut key, PCWSTR(n.as_ptr()), CERT_KEY_SPEC(0), NCRYPT_FLAGS(0)).is_ok() { let _ = NCryptDeleteKey(key, 0); }
    }
}

const ROOM: usize = 72 << 10;
/// O conexiune, primita sau ceruta de noi (`ask`). Ce vine se descifreaza pe loc, in `raw`: `a..b` e inca incuiat, `p..q` e citet si asteapta.
pub struct Line { s: TcpStream, own: Arc<Own>, ask: bool, known: bool, ctx: SecHandle, head: usize, tail: usize, most: usize, raw: Vec<u8>, a: usize, b: usize, p: usize, q: usize, out: Vec<u8>, over: bool }
fn bad(s: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, s) }
fn buf(kind: u32, p: *mut u8, n: usize) -> SecBuffer { SecBuffer { cbBuffer: n as u32, BufferType: kind, pvBuffer: p as _ } }
fn all(b: &mut [SecBuffer]) -> SecBufferDesc { SecBufferDesc { ulVersion: SECBUFFER_VERSION, cBuffers: b.len() as u32, pBuffers: b.as_mut_ptr() } }
impl Line {
    pub fn new(own: Arc<Own>, s: TcpStream, ask: bool) -> io::Result<Line> {
        let mut l = Line { s, own, ask, known: false, ctx: SecHandle::default(), head: 0, tail: 0, most: 0, raw: vec![0; ROOM], a: 0, b: 0, p: 0, q: 0, out: vec![], over: false };
        unsafe { l.greet()? }
        Ok(l)
    }
    /// Amprenta celuilalt.
    pub fn who(&self) -> String {
        let mut c: *const CERT_CONTEXT = std::ptr::null();
        unsafe {
            if QueryContextAttributesW(&self.ctx, SECPKG_ATTR_REMOTE_CERT_CONTEXT, &mut c as *mut _ as _).is_err() || c.is_null() { return String::new() }
            let m = mark(c);
            let _ = CertFreeCertificateContext(Some(c));
            m
        }
    }
    /// Salutul: schimbam mesaje pana cadem de acord asupra cheilor. Mai tarziu, celalalt poate trimite iar cate ceva de felul asta.
    unsafe fn greet(&mut self) -> io::Result<()> {
        // cine cere vorbeste primul
        let mut first = self.ask && !self.known;
        let mut more = !first && self.a == self.b;
        for _ in 0..64 {
            if more && !self.hear()? { return Err(bad("plecat")) }
            let mut i = [buf(SECBUFFER_TOKEN, self.raw[self.a..].as_mut_ptr(), self.b - self.a), buf(SECBUFFER_EMPTY, std::ptr::null_mut(), 0)];
            let mut o = [buf(SECBUFFER_TOKEN, std::ptr::null_mut(), 0)];
            let (id, mut od, mut got) = (all(&mut i), all(&mut o), 0);
            let old = self.ctx;
            let was = self.known.then_some(&old as *const _);
            let r = if self.ask {
                let want = ISC_REQ_STREAM | ISC_REQ_CONFIDENTIALITY | ISC_REQ_SEQUENCE_DETECT | ISC_REQ_REPLAY_DETECT | ISC_REQ_ALLOCATE_MEMORY | ISC_REQ_MANUAL_CRED_VALIDATION;
                InitializeSecurityContextW(Some(&self.own.out), was, None, want, 0, 0, (!first).then_some(&id as *const _), 0, Some(&mut self.ctx), Some(&mut od), &mut got, None)
            } else {
                let want = ASC_REQ_STREAM | ASC_REQ_CONFIDENTIALITY | ASC_REQ_SEQUENCE_DETECT | ASC_REQ_REPLAY_DETECT | ASC_REQ_ALLOCATE_MEMORY;
                AcceptSecurityContext(Some(&self.own.inn), was, Some(&id), want, 0, Some(&mut self.ctx), Some(&mut od), &mut got, None)
            };
            if r == SEC_E_INCOMPLETE_MESSAGE { more = true; continue }
            self.known |= r.is_ok();
            if !o[0].pvBuffer.is_null() {
                let sent = self.s.write_all(std::slice::from_raw_parts(o[0].pvBuffer as *const u8, o[0].cbBuffer as usize));
                let _ = FreeContextBuffer(o[0].pvBuffer);
                sent?
            }
            if r.is_err() { return Err(bad("salut refuzat")) }
            // cere un certificat de la noi: il chemam din nou cu acelasi mesaj si merge mai departe
            if r == SEC_I_INCOMPLETE_CREDENTIALS { more = false; continue }
            if !first { self.a = if i[1].BufferType == SECBUFFER_EXTRA { self.b - (i[1].cbBuffer as usize).min(self.b - self.a) } else { self.b } }
            first = false;
            if r == S_OK {
                let mut z = SecPkgContext_StreamSizes::default();
                QueryContextAttributesW(&self.ctx, SECPKG_ATTR_STREAM_SIZES, &mut z as *mut _ as _).map_err(|_| bad("marimi"))?;
                (self.head, self.tail, self.most) = (z.cbHeader as usize, z.cbTrailer as usize, z.cbMaximumMessage as usize);
                return Ok(())
            }
            if r != SEC_I_CONTINUE_NEEDED { return Err(bad("salut ciudat")) }
            more = self.a == self.b;
        }
        Err(bad("salut fara sfarsit"))
    }
    /// Mai aduce octeti de pe retea. `false`: celalalt a inchis.
    fn hear(&mut self) -> io::Result<bool> {
        if self.a == self.b { (self.a, self.b) = (0, 0) } else if self.b == ROOM { self.raw.copy_within(self.a..self.b, 0); (self.a, self.b) = (0, self.b - self.a) }
        if self.b == ROOM { return Err(bad("prea mult deodata")) }
        let n = self.s.read(&mut self.raw[self.b..])?;
        self.b += n;
        Ok(n > 0)
    }
    /// Descifreaza urmatoarea bucata. `false`: nu mai vine nimic.
    fn open(&mut self) -> io::Result<bool> {
        loop {
            if self.a < self.b {
                let base = self.raw.as_mut_ptr() as usize;
                let mut v = [buf(SECBUFFER_DATA, (base + self.a) as _, self.b - self.a), buf(0, std::ptr::null_mut(), 0), buf(0, std::ptr::null_mut(), 0), buf(0, std::ptr::null_mut(), 0)];
                let d = all(&mut v);
                let r = unsafe { DecryptMessage(&self.ctx, &d, 0, None) };
                if r == S_OK {
                    let at = |k: u32| v.iter().skip(1).find(|x| x.BufferType == k && !x.pvBuffer.is_null()).map(|x| (x.pvBuffer as usize - base, x.cbBuffer as usize));
                    (self.p, self.q) = at(SECBUFFER_DATA).map_or((0, 0), |x| (x.0, (x.0 + x.1).min(ROOM)));
                    self.a = at(SECBUFFER_EXTRA).map_or(self.b, |x| self.b - x.1.min(self.b - self.a));
                    if self.p < self.q { return Ok(true) }
                    continue
                }
                if r == SEC_I_CONTEXT_EXPIRED { return Ok(false) }
                // nu e pentru noi, e pentru salut: chei noi sau un bilet pentru data viitoare
                if r == SEC_I_RENEGOTIATE {
                    self.a = v.iter().skip(1).find(|x| x.BufferType == SECBUFFER_EXTRA).map_or(self.b, |x| self.b - (x.cbBuffer as usize).min(self.b - self.a));
                    unsafe { self.greet()? }
                    continue
                }
                if r != SEC_E_INCOMPLETE_MESSAGE { return Err(bad("nu se descifreaza")) }
            }
            if !self.hear()? { return Ok(false) }
        }
    }
    /// Celalalt a renuntat cat asteptam noi un raspuns de la om?
    pub fn gone(&self) -> bool {
        let _ = self.s.set_nonblocking(true);
        let r = self.s.peek(&mut [0]);
        let _ = self.s.set_nonblocking(false);
        // cat asteapta raspunsul n-are ce spune: daca vorbeste, isi ia ramas-bun
        !matches!(r, Err(e) if e.kind() == io::ErrorKind::WouldBlock)
    }
}
impl Read for Line {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        if self.p == self.q { if self.over || to.is_empty() { return Ok(0) } if !self.open()? { self.over = true; return Ok(0) } }
        let n = to.len().min(self.q - self.p);
        to[..n].copy_from_slice(&self.raw[self.p..self.p + n]);
        self.p += n;
        Ok(n)
    }
}
impl Write for Line {
    fn write(&mut self, d: &[u8]) -> io::Result<usize> {
        let (h, n) = (self.head, d.len().min(self.most));
        self.out.resize(h + n + self.tail, 0);
        self.out[h..h + n].copy_from_slice(&d[..n]);
        let p = self.out.as_mut_ptr();
        let mut v = unsafe { [buf(SECBUFFER_STREAM_HEADER, p, h), buf(SECBUFFER_DATA, p.add(h), n), buf(SECBUFFER_STREAM_TRAILER, p.add(h + n), self.tail), buf(SECBUFFER_EMPTY, std::ptr::null_mut(), 0)] };
        if unsafe { EncryptMessage(&self.ctx, 0, &all(&mut v), 0) }.is_err() { return Err(bad("nu se cifreaza")) }
        let t = h + n + (v[2].cbBuffer as usize).min(self.tail);
        self.s.write_all(&self.out[..t])?;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}
impl Drop for Line {
    fn drop(&mut self) {
        // un ragaz, ca ultimul raspuns sa ajunga inainte sa se rupa legatura
        let _ = self.s.shutdown(std::net::Shutdown::Write);
        let _ = self.s.set_read_timeout(Some(std::time::Duration::from_millis(600)));
        let mut b = [0; 512];
        for _ in 0..8 { if !matches!(self.s.read(&mut b), Ok(1..)) { break } }
        if self.known { unsafe { let _ = DeleteSecurityContext(&self.ctx); } }
    }
}
