//! Cand o aplicatie cere un fisier, Windows ii deschide propria ferestruica. O citim, o ascundem, alegi in fereastra
//! noastra, iar raspunsul il scriem tot in a lui: aplicatia primeste fisierul de la Windows, ca intotdeauna.
use super::*;
use view::{w, FAINT, INK};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, IUIAutomationSelectionPattern, TreeScope_Descendants, UIA_ControlTypePropertyId, UIA_ListControlTypeId, UIA_SelectionPatternId};

pub const MARK: PCWSTR = w!("AburAlege");
pub const FOOT: f32 = 62.;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Open, Save, Dir }
#[derive(Clone)]
pub struct Asked {
    dlg: HWND, own: HWND, pub kind: Kind, yes: String,
    edit: HWND, list: HWND, types: Vec<(String, Vec<String>)>, at: usize, was: usize,
    pub name: String, pub dir: Option<PathBuf>, many: bool,
    /// butonul pus de aplicatie pe langa cele obisnuite (Edge: „Upload from mobile”)
    more: Option<(HWND, String)>,
    /// raspunsul a plecat; de cand asteptam
    sent: Option<std::time::Instant>, no: bool,
    /// bara ei de adresa si folderul cerut: pana nu ajunge in el, nu-l poate da aplicatiei
    bar: Option<HWND>, goal: Option<PathBuf>,
}

// ---------- ferestruica Windows ----------
/// Fereastra altui program poate fi blocata: nu asteptam la nesfarsit dupa ea.
unsafe fn say(h: HWND, m: u32, a: usize, b: isize) -> Option<isize> { let mut o = 0; (SendMessageTimeoutW(h, m, WPARAM(a), LPARAM(b), SMTO_ABORTIFHUNG, 1500, Some(&mut o)).0 != 0).then_some(o as isize) }
unsafe fn words(h: HWND) -> String {
    let mut b = [0u16; 2048];
    let n = say(h, WM_GETTEXT, b.len(), b.as_mut_ptr() as isize).unwrap_or(0) as usize;
    String::from_utf16_lossy(&b[..n.min(b.len())])
}
unsafe fn kids(h: HWND) -> Vec<(HWND, String, i32)> {
    unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL { (*(l.0 as *mut Vec<HWND>)).push(h); true.into() }
    let mut v: Vec<HWND> = vec![];
    let _ = EnumChildWindows(Some(h), Some(add), LPARAM(&mut v as *mut _ as isize));
    v.into_iter().map(|h| (h, sys::class_of(h), GetDlgCtrlID(h))).collect()
}
/// O fereastra de intrebari la care nu ne-am uitat inca. Daca e de ales fisiere aflam abia cand e gata.
pub fn wanted(h: HWND) -> bool { unsafe { sys::class_of(h) == "#32770" && GetPropW(h, MARK).is_invalid() } }
unsafe fn ours(h: HWND) -> bool { FindWindowExW(Some(h), None, w!("DUIViewWndClassName"), None).is_ok() }
unsafe fn built(h: HWND) -> bool { ours(h) && kids(h).iter().any(|k| k.1 == "SHELLDLL_DefView" && IsWindowVisible(k.0).as_bool()) }
/// „Pictures (*.jpg;*.png)” -> .jpg, .png. Nimic = orice fisier.
fn tails(s: &str) -> Vec<String> {
    let Some(p) = s.rfind('(').map(|i| s[i + 1..].trim_end_matches(')')) else { return vec![] };
    let v: Vec<String> = p.split([';', ',']).map(|x| x.trim().to_lowercase()).filter(|x| x.starts_with('*')).collect();
    if v.iter().any(|x| x == "*" || x == "*.*") { return vec![] }
    v.iter().map(|x| x.trim_start_matches('*').to_string()).filter(|x| !x.contains(['*', '?'])).collect()
}
/// Browserele insira zeci de terminatii: ajunge numele.
fn short(s: &str) -> &str { if s.chars().count() > 34 { s.rfind(" (").map_or(s, |i| &s[..i]) } else { s } }
/// Folderul scris in bara ei de adresa: „Address: C:\Poze”, sau doar numele, la cele cunoscute de Windows.
fn place_of(s: &str) -> Option<PathBuf> {
    let t = s.split_once(": ").map_or(s, |x| x.1).trim();
    if t.contains(":\\") || t.starts_with("\\\\") { let p = PathBuf::from(t); return p.is_dir().then_some(p) }
    if let Some(i) = t.rfind('(') { let d = t[i + 1..].trim_end_matches(')'); if d.len() == 2 && d.ends_with(':') { return Some(PathBuf::from(format!("{d}\\"))) } }
    [&FOLDERID_Profile, &FOLDERID_Desktop, &FOLDERID_Downloads, &FOLDERID_Documents, &FOLDERID_Pictures, &FOLDERID_Videos, &FOLDERID_Music].into_iter().map(|k| sys::folder(k)).find(|p| {
        let shown = unsafe { ops::shell_item(p).and_then(|i| i.GetDisplayName(SIGDN_NORMALDISPLAY)) }.ok().map(|n| unsafe { let s = n.to_string().unwrap_or_default(); windows::Win32::System::Com::CoTaskMemFree(Some(n.0 as _)); s });
        shown.is_some_and(|n| n == t)
    })
}
/// Nu se mai vede, dar Windows o crede inca pe ecran: asa raspunde la tot ce o intrebam.
unsafe fn veil(h: HWND, on: bool) {
    let s = GetWindowLongPtrW(h, GWL_EXSTYLE);
    if on { SetWindowLongPtrW(h, GWL_EXSTYLE, s | WS_EX_LAYERED.0 as isize); let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA); }
    else if s & WS_EX_LAYERED.0 as isize != 0 { let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA); SetWindowLongPtrW(h, GWL_EXSTYLE, s & !(WS_EX_LAYERED.0 as isize)); }
}
/// Citeste ferestruica si o ascunde. Un buton in plus il punem si la noi; daca are altceva (o lista, o bifa a aplicatiei),
/// ramane cea Windows, ca sa nu lipseasca nimic.
pub fn read(d: HWND) -> Option<Asked> {
    unsafe {
        if !built(d) { return None }
        let v: Vec<_> = kids(d).into_iter().filter(|k| IsWindowVisible(k.0).as_bool()).collect();
        let of = |c: &str, id: i32| v.iter().find(|k| k.1 == c && k.2 == id).map(|k| k.0);
        let (ok, _) = (of("Button", 1)?, of("Button", 2)?);
        let view = v.iter().find(|k| k.1 == "SHELLDLL_DefView")?.0;
        let (kind, edit) = if let Some(e) = of("Edit", 1148) { (Kind::Open, e) } else if let Some(e) = of("Edit", 1152) { (Kind::Dir, e) } else { (Kind::Save, of("Edit", 1001)?) };
        // listele ei: cea cu numele o tinem minte prin randul de scris, cealalta e cu tipurile
        let name = GetParent(edit).unwrap_or_default();
        let lists: Vec<HWND> = v.iter().filter(|k| k.1 == "ComboBox" && k.0 != name).map(|k| k.0).collect();
        let plus: Vec<HWND> = v.iter().filter(|k| k.1 == "Button" && !matches!(k.2, 1 | 2)).map(|k| k.0).collect();
        // stilul 0 = buton simplu, nu bifa
        if lists.len() > 1 || plus.len() > 1 || plus.iter().any(|b| GetWindowLongPtrW(*b, GWL_STYLE) & 15 != 0) || v.iter().any(|k| k.1 == "Edit" && k.0 != edit || k.1 == "#32770") { return None }
        let list = lists.first().copied().unwrap_or_default();
        let mut types = vec![];
        for i in 0..say(list, CB_GETCOUNT, 0, 0).unwrap_or(0).clamp(0, 200) as usize {
            if say(list, CB_GETLBTEXTLEN, i, 0).is_none_or(|n| !(0..2000).contains(&n)) { return None }
            let mut b = [0u16; 2048];
            let n = say(list, CB_GETLBTEXT, i, b.as_mut_ptr() as isize)?.max(0) as usize;
            let s = String::from_utf16_lossy(&b[..n.min(2047)]);
            types.push((s.clone(), tails(&s)));
        }
        let at = (say(list, CB_GETCURSEL, 0, 0).unwrap_or(0).max(0) as usize).min(types.len().saturating_sub(1));
        let bar = v.iter().filter(|k| k.1 == "ToolbarWindow32").find(|k| GetParent(k.0).is_ok_and(|p| sys::class_of(p) == "Breadcrumb Parent")).map(|k| k.0);
        veil(d, true);
        // ramane pe ecran, nevazuta si activa, pana apare fereastra noastra: aplicatia e blocata cat intreaba, iar daca i-am
        // ascunde-o acum, Windows ar aduce in fata alt program
        let many = kind == Kind::Open && several(d);
        // folderul ei vine putin dupa fereastra
        let t = std::time::Instant::now();
        let mut dir = None;
        while let Some(b) = bar { let s = words(b); if !s.is_empty() && (say(view, WM_NULL, 0, 0).is_some()) { dir = place_of(&s); if dir.is_some() { break } } if t.elapsed().as_millis() > 300 { break } std::thread::sleep(std::time::Duration::from_millis(20)) }
        let own = GetWindow(d, GW_OWNER).unwrap_or_default();
        let more = plus.first().map(|b| (*b, words(*b).replace('&', "").trim().to_string()));
        let name = if kind == Kind::Save { words(edit) } else { String::new() };
        Some(Asked { dlg: d, own, kind, yes: words(ok).replace('&', ""), edit, list, types, at, was: at, name, dir, many, more, sent: None, no: false, bar, goal: None })
    }
}
/// Intrebarea deschisa peste ferestruica („fisierul exista, il inlocuiesti?”). Cat e ascunsa, Windows nu i-o mai tine minte.
unsafe fn question(d: HWND) -> Option<HWND> {
    unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL { (*(l.0 as *mut Vec<HWND>)).push(h); true.into() }
    let mut v: Vec<HWND> = vec![];
    let _ = EnumThreadWindows(GetWindowThreadProcessId(d, None), Some(add), LPARAM(&mut v as *mut _ as isize));
    v.into_iter().find(|h| *h != d && IsWindowVisible(*h).as_bool() && IsWindowEnabled(*h).as_bool() && sys::class_of(*h) == "#32770")
}
/// Aplicatia primeste un singur fisier sau mai multe? Doar Windows stie.
unsafe fn several(d: HWND) -> bool {
    let go = || -> Result<bool> {
        let a: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let c = a.CreatePropertyCondition(UIA_ControlTypePropertyId, &windows::Win32::System::Variant::VARIANT::from(UIA_ListControlTypeId.0))?;
        let v = kids(d).into_iter().find(|k| k.1 == "SHELLDLL_DefView").map(|k| k.0).unwrap_or_default();
        let p: IUIAutomationSelectionPattern = a.ElementFromHandle(v)?.FindFirst(TreeScope_Descendants, &c)?.GetCurrentPatternAs(UIA_SelectionPatternId)?;
        Ok(p.CurrentCanSelectMultiple()?.as_bool())
    };
    go().unwrap_or(true)
}
/// Cat traieste alegerea noastra, Abur pazeste ferestruica ascunsa: daca noi am murit, ea trebuie sa se vada iar,
/// altfel aplicatia ar astepta la nesfarsit.
pub fn start(d: HWND) {
    // la programele pornite ca administrator nu avem voie
    if unsafe { SetPropW(d, MARK, Some(HANDLE(1 as _))) }.is_err() { return }
    let d = d.0 as isize;
    let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(move || unsafe {
        let h = HWND(d as _);
        // Windows o anunta inainte s-o umple
        let t = std::time::Instant::now();
        let mut hid = false;
        while !built(h) {
            if !hid && ours(h) { veil(h, true); hid = true }
            if t.elapsed().as_secs() > 2 || !IsWindow(Some(h)).as_bool() { if hid { veil(h, false) } return }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        if let Ok(mut c) = sys::me(&["--alege".into(), d.to_string()]).spawn() { let _ = c.wait(); }
        if IsWindow(Some(h)).as_bool() { back(h) }
    });
}
unsafe fn back(h: HWND) { veil(h, false); let _ = ShowWindowAsync(h, SW_SHOW); let _ = SetForegroundWindow(h); }
/// Ai dat clic pe aplicatia care asteapta: in fata vine alegerea, ca la orice intrebare a ei.
pub fn above(h: HWND) -> Option<HWND> { let p = HWND(unsafe { GetPropW(h, MARK) }.0); (!p.is_invalid() && p.0 as usize > 1 && unsafe { IsWindowVisible(p) }.as_bool()).then_some(p) }

impl Asked {
    /// Pe mijlocul ferestruicii ei.
    pub fn spot(&self) -> Option<[i32; 4]> {
        unsafe {
            let mut q = RECT::default();
            GetWindowRect(self.dlg, &mut q).ok()?;
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let m = MonitorFromRect(&q, MONITOR_DEFAULTTONEAREST);
            if !GetMonitorInfoW(m, &mut i).as_bool() { return None }
            let (mut x, mut y) = (96, 96);
            let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(m, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut x, &mut y);
            let (s, a) = (x as f32 / 96., i.rcWork);
            let (w, h) = (((1010. * s) as i32).min(a.right - a.left - 20), ((650. * s) as i32).min(a.bottom - a.top - 20));
            Some([((q.left + q.right - w) / 2).clamp(a.left + 10, a.right - w - 10), ((q.top + q.bottom - h) / 2).clamp(a.top + 10, a.bottom - h - 10), w, h])
        }
    }
    pub fn bind(&self, h: HWND) { unsafe { if !self.own.is_invalid() { let _ = SetPropW(self.own, MARK, Some(HANDLE(h.0))); } } }
    fn unbind(&self) { unsafe { if !self.own.is_invalid() { let _ = RemovePropW(self.own, MARK); } } }
    pub fn fits(&self, e: &Ent) -> bool {
        if e.dir { return true }
        if self.kind == Kind::Dir { return false }
        let n = e.name.to_lowercase();
        self.types.get(self.at).is_none_or(|t| t.1.is_empty() || t.1.iter().any(|x| n.ends_with(x.as_str()))) || n.ends_with(".lnk")
    }
    /// Ferestruica ei arata chiar folderul asta?
    fn at_dir(&self, d: &Path) -> bool { self.bar.and_then(|b| place_of(&unsafe { words(b) })).is_some_and(|p| sys::same(&p.to_string_lossy(), &d.to_string_lossy())) }
    unsafe fn send(&mut self, text: &str) -> bool {
        if self.at != self.was {
            let to = GetParent(self.list).unwrap_or_default();
            say(self.list, CB_SETCURSEL, self.at, 0);
            say(to, WM_COMMAND, (CBN_SELCHANGE as usize) << 16 | (GetDlgCtrlID(self.list) as usize & 0xffff), self.list.0 as isize);
            self.was = self.at;
        }
        let t = sys::wide(text);
        if say(self.edit, WM_SETTEXT, 0, t.as_ptr() as isize).is_none() { return false }
        PostMessageW(Some(self.dlg), WM_COMMAND, WPARAM(1), LPARAM(0)).is_ok()
    }
}

// ---------- in fereastra noastra ----------
impl Files {
    pub fn foot_box(&self) -> R { let l = self.lay(); r(l.x - 14., self.gl.h - 10. - 52., l.w + 28., 52.) }
    fn yes_w(&self) -> f32 { self.ask.as_ref().map_or(0., |a| (self.g.measure(&a.yes, 13.5, 600) + 40.).clamp(92., 200.)) }
    fn kinds_w(&self) -> f32 { self.ask.as_ref().filter(|a| !a.types.is_empty()).map_or(0., |a| (self.g.measure(short(&a.types[a.at].0), 13., 450) + 44.).min((self.foot_box().w * 0.34).min(250.))) }
    fn more_w(&self) -> f32 { self.ask.as_ref().and_then(|a| a.more.as_ref()).map_or(0., |m| (self.g.measure(&m.1, 13., 450) + 28.).min(self.foot_box().w * 0.24)) }
    /// Randul in care se scrie numele, la salvare.
    pub fn called_box(&self) -> R { let b = self.foot_box(); let w: f32 = [self.kinds_w(), self.more_w()].into_iter().filter(|w| *w > 0.).map(|w| w + 8.).sum(); r(b.x + 9., b.y + 8., b.w - 18. - self.yes_w() - 92. - 16. - w, 36.) }
    pub fn v_foot(&self, c: &Ctx) {
        let Some(a) = &self.ask else { return };
        let b = self.foot_box();
        c.fill(b, 17., rgb(0x000000, 0.24)); c.line(b.inset(0.5), 16.5, 1., w(0.08));
        let y = b.y + 8.;
        let yes = r(b.x + b.w - 8. - self.yes_w(), y, self.yes_w(), 36.);
        let no = r(yes.x - 8. - 84., y, 84., 36.);
        let live = self.ready();
        let h = c.hit(yes, Act::F(F::Yes)) && live;
        c.fill(yes, 12., if !live { w(0.1) } else if h { lit() } else { acc() });
        c.text(&a.yes, r(yes.x, yes.y - 0.5, yes.w, yes.h), 13.5, 600, if live { rgb(0x0d1a2b, 1.) } else { w(0.45) }, Al::C);
        let h = c.hit(no, Act::F(F::Close));
        c.fill(no, 12., w(if h { 0.17 } else { 0.1 }));
        c.text("Cancel", r(no.x, no.y - 0.5, no.w, no.h), 13.5, 500, WHITE, Al::C);
        let k = self.kinds_w();
        if k > 0. {
            let q = r(no.x - 8. - k, y, k, 36.);
            let h = c.hit(q, Act::F(F::Kinds));
            c.fill(q, 12., w(if h { 0.15 } else { 0.07 }));
            c.text(short(&a.types[a.at].0), r(q.x + 13., q.y, q.w - 42., q.h - 1.), 13., 450, INK, Al::L);
            c.icon('\u{E70D}', r(q.x + q.w - 28., q.y, 18., q.h), 9., FAINT);
        }
        if let Some(m) = &a.more {
            let l = self.more_w();
            let q = r(no.x - 8. - l - if k > 0. { k + 8. } else { 0. }, y, l, 36.);
            let h = c.hit(q, Act::F(F::Plus));
            c.fill(q, 12., w(if h { 0.15 } else { 0.07 }));
            c.text(&m.1, r(q.x + 8., q.y, q.w - 16., q.h - 1.), 13., 450, INK, Al::C);
        }
        let f = self.called_box();
        let t = r(f.x + 12., f.y, f.w - 24., f.h - 1.);
        if a.kind == Kind::Save {
            let on = self.focus == Focus::Called;
            let h = c.hit(f, Act::F(F::Called));
            c.fill(f, 12., rgb(0x000000, if on { 0.34 } else { 0.24 }));
            c.line(f.inset(0.5), 11.5, if on { 1.5 } else { 1. }, if on { Col { a: 0.8, ..acc() } } else { w(if h { 0.16 } else { 0.08 }) });
            if on { self.v_edit(c, t, "File name") } else if a.name.is_empty() { c.text("File name", t, 14., 400, FAINT, Al::L) } else { c.text(&a.name, t, 14., 500, INK, Al::L) }
            return;
        }
        let v: Vec<&Ent> = self.ents.iter().zip(&self.sel).filter(|x| *x.1).map(|x| x.0).collect();
        let (s, on) = match (&v[..], a.kind) {
            ([e], _) => (e.name.clone(), true), ([], Kind::Dir) if !self.pc() => (self.name_of(self.dir()), true), ([], Kind::Dir) => ("Choose a folder".into(), false), ([], _) => ("Choose a file".into(), false), (v, _) => (format!("{} selected", view::many(v.len())), true),
        };
        c.text(&s, t, 14., if on { 500 } else { 400 }, if on { INK } else { FAINT }, Al::L);
    }
    fn ready(&self) -> bool {
        let Some(a) = &self.ask else { return false };
        match a.kind { Kind::Save => !a.name.trim().is_empty() && !self.pc(), Kind::Dir => self.count() == 1 || self.count() == 0 && !self.pc(), Kind::Open => self.count() > 0 }
    }
    pub fn foot_fit(&mut self) { if self.ask.is_some() { let b = self.foot_box(); self.chrome(Some(b)) } }
    /// Ai ales un fisier care exista deja: numele lui trece in rand, ca sa-l poti inlocui.
    pub fn name_taken(&mut self) {
        let one = (self.count() == 1).then(|| self.ents[self.sel.iter().position(|s| *s).unwrap()].clone()).filter(|e| !e.dir);
        if let (Some(a), Some(e)) = (self.ask.as_mut().filter(|a| a.kind == Kind::Save), one) { a.name = e.name }
        self.foot_fit()
    }
    pub fn called_open(&mut self) {
        let Some(n) = self.ask.as_ref().filter(|a| a.kind == Kind::Save).map(|a| a.name.clone()) else { return };
        self.ed.clear(); self.ed.paste(&n); self.ed.set(0, false);
        self.ed.set(n.rfind('.').filter(|i| *i > 0).unwrap_or(n.len()), true);
        self.start_edit(Focus::Called);
    }
    /// Gata: raspunsul pleaca spre aplicatie.
    pub fn accept(&mut self) {
        if !self.ready() { return }
        let (v, d) = (self.chosen(), self.dir().to_path_buf());
        let Some(k) = self.ask.as_ref().map(|a| a.kind) else { return };
        let text = match k {
            Kind::Save => {
                let n = self.ask.as_ref().unwrap().name.trim().trim_matches('"').to_string();
                let p = d.join(&n);
                if p.is_dir() { if let Some(a) = &mut self.ask { a.name.clear() } self.leave(false); return self.open_dir(p) }
                p.to_string_lossy().to_string()
            }
            Kind::Dir => v.first().cloned().unwrap_or(d).to_string_lossy().to_string(),
            Kind::Open => {
                if let ([p], true) = (&v[..], v[0].is_dir()) { return self.open_dir(p.clone()) }
                let v: Vec<PathBuf> = v.into_iter().filter(|p| !p.is_dir()).collect();
                if v.is_empty() { return }
                if v.len() > 1 && !self.ask.as_ref().unwrap().many { return self.tell("This app takes only one file.".into(), false) }
                if let [p] = &v[..] { p.to_string_lossy().to_string() } else { v.iter().map(|p| format!("\"{}\"", p.display())).collect::<Vec<_>>().join(" ") }
            }
        };
        self.leave(false);
        self.make_way();
        // e deja in folderul cerut: nu mai scriem nimic, il da pe cel deschis
        let here = k == Kind::Dir && self.ask.as_ref().unwrap().at_dir(Path::new(&text));
        if let (Kind::Dir, false, Some(a)) = (k, here, &mut self.ask) { a.goal = Some(PathBuf::from(&text)) }
        let ok = unsafe { self.ask.as_mut().unwrap().send(if here { "" } else { &text }) };
        if ok { self.hide_till(false) } else { self.tell("The app isn't answering. Try again.".into(), false) }
    }
    /// Locul din fata trece la ferestruica ei, tot nevazuta: cand se inchide, Windows il da aplicatiei, nu altui program.
    fn make_way(&self) {
        let Some(a) = &self.ask else { return };
        unsafe {
            let _ = ShowWindowAsync(a.dlg, SW_SHOWNA);
            let t = std::time::Instant::now();
            while !IsWindowVisible(a.dlg).as_bool() && t.elapsed().as_millis() < 200 { std::thread::sleep(std::time::Duration::from_millis(3)) }
            if GetForegroundWindow() == self.h { let _ = SetForegroundWindow(a.dlg); }
        }
    }
    /// Ne ascundem si asteptam sa se inchida ferestruica ei; daca intreaba ceva (fisierul exista), raspunzi acolo.
    fn hide_till(&mut self, no: bool) {
        let Some(a) = &mut self.ask else { return };
        a.sent = Some(std::time::Instant::now()); a.no = no;
        unsafe { let _ = ShowWindow(self.h, SW_HIDE); SetTimer(Some(self.h), T_ASK, 30, None); }
    }
    /// „Cancel”, Esc sau X. Spune daca fereastra noastra se poate inchide pe loc.
    pub fn refuse(&mut self) -> bool {
        let Some(a) = &self.ask else { return true };
        if a.sent.is_none() { self.make_way(); unsafe { let _ = PostMessageW(Some(a.dlg), WM_COMMAND, WPARAM(2), LPARAM(0)); } self.hide_till(true) }
        false
    }
    /// Butonul aplicatiei deschide ceva de-al ei: ii dam inapoi fereastra si apasam acolo.
    pub fn more(&mut self) {
        let Some((b, _)) = self.ask.as_ref().and_then(|a| a.more.clone()) else { return };
        let a = self.ask.take().unwrap();
        a.unbind();
        unsafe { back(a.dlg); let _ = PostMessageW(Some(b), BM_CLICK, WPARAM(0), LPARAM(0)); let _ = KillTimer(Some(self.h), T_ASK); let _ = PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0)); }
    }
    pub fn ask_tick(&mut self) {
        unsafe {
            let Some(a) = &mut self.ask else { return };
            if !IsWindow(Some(a.dlg)).as_bool() {
                // aplicatia si-a primit raspunsul, sau s-a inchis ea
                a.unbind();
                let own = a.own;
                self.ask = None;
                let _ = KillTimer(Some(self.h), T_ASK);
                if !own.is_invalid() { let _ = SetForegroundWindow(own); }
                let _ = PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0));
                return;
            }
            let Some(t) = a.sent else {
                // acum suntem noi in fata; abia pornita, se poate arata singura inca o data
                if IsWindowVisible(a.dlg).as_bool() && IsWindowVisible(self.h).as_bool() { if GetForegroundWindow() == a.dlg { sys::front(self.h) } let _ = ShowWindowAsync(a.dlg, SW_HIDE); }
                return;
            };
            // intreaba ceva: asteptam oricat raspunsul tau; intrebarea vine in fata o singura data
            let pop = question(a.dlg);
            if pop.is_some() || !IsWindowEnabled(a.dlg).as_bool() {
                a.sent = Some(std::time::Instant::now());
                if let Some(p) = pop.filter(|p| GetPropW(*p, MARK).is_invalid()) { let _ = SetPropW(p, MARK, Some(HANDLE(1 as _))); if GetForegroundWindow() != p { let _ = SetForegroundWindow(p); } }
                return;
            }
            // la un folder, Windows intai intra in el si abia la a doua apasare il da aplicatiei
            if let (Some(g), false) = (&a.goal, a.no) {
                let there = t.elapsed().as_millis() > 60 && a.at_dir(g);
                if there { a.goal = None; a.sent = Some(std::time::Instant::now()); let _ = PostMessageW(Some(a.dlg), WM_COMMAND, WPARAM(1), LPARAM(0)); return }
                if t.elapsed().as_millis() < 2500 { return }
            }
            if t.elapsed().as_millis() < 700 { return }
            if a.no { a.unbind(); let d = a.dlg; self.ask = None; back(d); let _ = PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0)); return }
            // n-a fost multumita: alegi din nou
            a.sent = None;
            SetTimer(Some(self.h), T_ASK, 100, None);
            self.refresh();
            sys::front(self.h);
        }
    }
    pub fn kinds_menu(&mut self) -> Option<(HWND, Vec<Row>)> { let a = self.ask.as_ref()?; Some((self.h, a.types.iter().enumerate().map(|(i, t)| Row { on: i == a.at, ..row(i, short(&t.0), ' ', "") }).collect())) }
    pub fn kind_set(&mut self, i: usize) { if let Some(a) = &mut self.ask { a.at = i } self.chrome(None); self.refresh() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kinds() {
        assert_eq!(tails("Pictures (*.jpg; *.PNG)"), [".jpg", ".png"]);
        for s in ["All files (*.*)", "All", "Report (final)", "Any (*)"] { assert!(tails(s).is_empty(), "{s}") }
        assert_eq!(short("Image files (*.tif;*.jfif;*.pjp;*.apng;*.xbm)"), "Image files");
        assert_eq!(short("Text (*.txt)"), "Text (*.txt)");
        assert_eq!(tails("A (b) (*.tar.gz)"), [".tar.gz"]);
    }
    #[test]
    fn places() {
        assert_eq!(place_of("Address: C:\\Windows"), Some("C:\\Windows".into()));
        assert_eq!(place_of("Adres\u{103}: Windows (C:)"), Some("C:\\".into()));
        assert_eq!(place_of("Address: nicaieri"), None);
    }
}
