//! La barre des taches : fenetres ouvertes, zone systeme, reseau, son, batterie, horloge.
use crate::{avis::Avis, commun::*, coque, dessin::*, menu, plateau::Plateau, systeme, wifi};
use std::collections::HashMap;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const HAUTEUR: i32 = 44;
pub const BASCULER_MENU: u32 = WM_APP + 1;
const PREMIER_PLAN: u32 = WM_APP + 3;
static FENETRE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Le crochet du Shell oublie certains changements de fenetre active ; celui-ci, non.
unsafe extern "system" fn premier_plan(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    let _ = PostMessageW(HWND(FENETRE.load(std::sync::atomic::Ordering::Relaxed) as *mut _), PREMIER_PLAN, WPARAM(0), LPARAM(h.0 as isize));
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Zone { Demarrer, Fenetre(isize), Plateau(usize), Reseau, Volume, Batterie, Horloge, Bureau }

struct Tache { h: isize, titre: String, icone: isize, appelle: bool }
struct Barre {
    menu: HWND, avis: Avis, taches: Vec<Tache>, icones: HashMap<isize, isize>, plateau: Plateau,
    zones: Vec<(RECT, Zone)>, survol: Option<Zone>, active: isize, crochet: u32,
    volume: Option<(u32, bool)>, batterie: Option<(u8, bool)>, en_ligne: bool, heure: (u16, u16), tours: u32,
    reduites: Vec<isize>, suivi: bool, bas: i32,
}

pub fn ecran() -> RECT { unsafe { cadre(0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) } }

/// Vraie fenetre de programme, celle qui merite un bouton.
fn est_tache(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() { return false; }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
        if ex.contains(WS_EX_APPWINDOW) { return !masquee(h); }
        if ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) { return false; }
        if GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) { return false; }
        GetWindowTextLengthW(h) > 0 && !masquee(h)
    }
}
/// Fenetres « voilees » : applis suspendues ou bureaux virtuels, visibles pour l'API seulement.
fn masquee(h: HWND) -> bool {
    let mut c = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut c as *mut _ as _, 4).is_ok() && c != 0 }
}
unsafe extern "system" fn collecter(h: HWND, l: LPARAM) -> BOOL {
    if est_tache(h) { (*(l.0 as *mut Vec<isize>)).push(h.0 as isize); }
    TRUE
}
fn icone_de(h: HWND) -> isize {
    unsafe {
        for genre in [ICON_BIG, ICON_SMALL2, ICON_SMALL] {
            // Un programme bloque ne doit pas bloquer la barre.
            let mut r = 0usize;
            SendMessageTimeoutW(h, WM_GETICON, WPARAM(genre as usize), LPARAM(0), SMTO_ABORTIFHUNG, 60, Some(&mut r));
            if r != 0 { return r as isize; }
        }
        for g in [GCLP_HICON, GCLP_HICONSM] { let r = GetClassLongPtrW(h, g); if r != 0 { return r as isize; } }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return 0 };
        let mut t = [0u16; 1024];
        let mut n = 1024;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_FORMAT(0), windows::core::PWSTR(t.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        if ok { coque::icone(std::path::Path::new(&etroit(&t)), false, true, false) } else { 0 }
    }
}
pub fn activer(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() { let _ = ShowWindowAsync(h, SW_RESTORE); }
        let _ = SetForegroundWindow(h);
    }
}

impl Barre {
    fn actualiser_taches(&mut self) {
        let mut l: Vec<isize> = vec![];
        unsafe { let _ = EnumWindows(Some(collecter), LPARAM(&mut l as *mut _ as isize)); }
        // Les boutons gardent leur place ; les nouveaux arrivent a droite.
        self.taches.retain(|t| l.contains(&t.h));
        self.icones.retain(|h, _| l.contains(h));
        for h in l.into_iter().rev() {
            if !self.taches.iter().any(|t| t.h == h) { self.taches.push(Tache { h, titre: String::new(), icone: 0, appelle: false }); }
        }
        for t in &mut self.taches {
            let h = HWND(t.h as *mut _);
            let mut b = [0u16; 256];
            unsafe { GetWindowTextW(h, &mut b); }
            t.titre = etroit(&b);
            t.icone = *self.icones.entry(t.h).or_insert_with(|| icone_de(h));
        }
    }
    fn disposer(&mut self, t: &Toile, e: &dyn Fn(i32) -> i32) {
        let h = t.h;
        self.zones.clear();
        self.zones.push((cadre(0, 0, e(52), h), Zone::Demarrer));
        let mut x = t.l;
        let mut droite = |z: &mut Vec<(RECT, Zone)>, l: i32, q: Zone| { x -= l; z.push((cadre(x, 0, l, h), q)); };
        droite(&mut self.zones, e(8), Zone::Bureau);
        droite(&mut self.zones, e(84), Zone::Horloge);
        if self.batterie.is_some() { droite(&mut self.zones, e(76), Zone::Batterie); }
        if self.volume.is_some() { droite(&mut self.zones, e(76), Zone::Volume); }
        droite(&mut self.zones, e(76), Zone::Reseau);
        let ids: Vec<usize> = self.plateau.visibles().map(|(i, _)| i).collect();
        for i in ids.into_iter().rev() { droite(&mut self.zones, e(26), Zone::Plateau(i)); }
        let place = (x - e(60)).max(0);
        let n = self.taches.len() as i32;
        if n > 0 {
            let l = (place / n).min(e(190));
            for (i, q) in self.taches.iter().enumerate() { self.zones.push((cadre(e(56) + i as i32 * l, 0, l, h), Zone::Fenetre(q.h))); }
        }
    }
    fn dessiner(&mut self, t: &Toile, e: &dyn Fn(i32) -> i32) {
        self.disposer(t, e);
        t.plein(cadre(0, 0, t.l, t.h), FOND);
        for (r, z) in &self.zones {
            let dedans = RECT { left: r.left + e(2), top: e(4), right: r.right - e(2), bottom: t.h - e(4) };
            if self.survol == Some(*z) { t.arrondi(dedans, SURVOL, e(8)); }
            let petit = |s: &str, c| t.texte(s, *r, c, e(12), false, CENTRE);
            match z {
                Zone::Demarrer => for (i, (dx, dy)) in [(0, 0), (1, 0), (0, 1), (1, 1)].iter().enumerate() {
                    t.arrondi(cadre(r.left + e(16) + dx * e(11), t.h / 2 - e(10) + dy * e(11), e(9), e(9)), if i == 1 { TEXTE } else { ACCENT }, e(5));
                },
                Zone::Bureau => t.plein(cadre(r.left, e(12), 1, t.h - e(24)), DISCRET),
                Zone::Horloge => {
                    let s = unsafe { GetLocalTime() };
                    t.texte(&format!("{:02}:{:02}", s.wHour, s.wMinute), cadre(r.left, e(5), r.right - r.left, e(18)), TEXTE, e(13), true, CENTRE);
                    t.texte(&format!("{:02}/{:02}/{}", s.wDay, s.wMonth, s.wYear), cadre(r.left, e(22), r.right - r.left, e(17)), DISCRET, e(11), false, CENTRE);
                }
                Zone::Reseau => petit(if self.en_ligne { "Réseau" } else { "Hors ligne" }, if self.en_ligne { DISCRET } else { ALERTE }),
                Zone::Volume => if let Some((v, m)) = self.volume { petit(&if m { "Muet".into() } else { format!("Son {v} %") }, if m { ALERTE } else { DISCRET }) },
                Zone::Batterie => if let Some((p, s)) = self.batterie { petit(&format!("{} {p} %", if s { "Secteur" } else { "Bat." }), if p < 20 && !s { ALERTE } else { DISCRET }) },
                Zone::Plateau(i) => if let Some(q) = self.plateau.icones.get(*i) { t.icone(q.image, r.left + e(5), (t.h - e(16)) / 2, e(16)); },
                Zone::Fenetre(h) => if let Some(q) = self.taches.iter().find(|q| q.h == *h) {
                    let active = self.active == *h;
                    if active { t.arrondi(dedans, CHOISI, e(8)); }
                    if q.appelle { t.arrondi(dedans, ALERTE, e(8)); }
                    t.icone(q.icone, r.left + e(10), (t.h - e(20)) / 2, e(20));
                    t.texte(&q.titre, RECT { left: r.left + e(38), top: 0, right: r.right - e(8), bottom: t.h }, if q.appelle { FOND } else if active { TEXTE } else { DISCRET }, e(13), false, GAUCHE);
                },
            }
        }
    }
    fn mesurer(&mut self) -> bool {
        let n = (systeme::volume(), systeme::batterie(), systeme::en_ligne());
        let change = n != (self.volume, self.batterie, self.en_ligne);
        (self.volume, self.batterie, self.en_ligne) = n;
        change
    }
    /// La barre s'efface devant un jeu ou une video en plein ecran.
    fn laisser_passer(&self, h: HWND) {
        unsafe {
            let f = GetForegroundWindow();
            let mut r = RECT::default();
            let mut c = [0u16; 32];
            GetClassNameW(f, &mut c);
            let e = ecran();
            let plein = !f.is_invalid() && etroit(&c) != "Progman" && GetWindowRect(f, &mut r).is_ok() && r.left <= 0 && r.top <= 0 && r.right >= e.right && r.bottom >= e.bottom;
            let dessus = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32).contains(WS_EX_TOPMOST);
            if plein == dessus { let _ = SetWindowPos(h, if plein { HWND_BOTTOM } else { HWND_TOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
        }
    }
    fn bureau(&mut self) {
        unsafe {
            let ouvertes: Vec<isize> = self.taches.iter().map(|t| t.h).filter(|h| !IsIconic(HWND(*h as *mut _)).as_bool()).collect();
            if ouvertes.is_empty() {
                for h in self.reduites.drain(..) { let _ = ShowWindowAsync(HWND(h as *mut _), SW_SHOWNOACTIVATE); }
            } else {
                for h in &ouvertes { let _ = ShowWindowAsync(HWND(*h as *mut _), SW_MINIMIZE); }
                self.reduites = ouvertes;
            }
        }
    }
    fn info(&self, z: Zone) -> Option<String> {
        Some(match z {
            Zone::Fenetre(h) => self.taches.iter().find(|t| t.h == h)?.titre.clone(),
            Zone::Plateau(i) => self.plateau.icones.get(i)?.bulle.clone(),
            Zone::Volume => "Clic : muet. Molette : volume".into(),
            Zone::Bureau => "Afficher le bureau".into(),
            _ => return None,
        }).filter(|s| !s.is_empty())
    }
}

fn menu_wifi(h: HWND) {
    let r = wifi::reseaux();
    let mut l: Vec<String> = r.iter().take(20).map(|x| format!("{}{}   {} %{}", if x.connecte { "✓ " } else { "" }, x.nom.replace('&', "&&"), x.force, if x.protege { "" } else { "   (ouvert)" })).collect();
    let n = l.len();
    if n > 0 { l.push(String::new()); }
    l.push("Cartes réseau…".into());
    let v: Vec<&str> = l.iter().map(|s| s.as_str()).collect();
    match commun_menu(h, &v) { Some(i) if i < n => wifi::connecter(&r[i], h), Some(_) => { ouvrir("ncpa.cpl", ""); } None => {} }
}
fn commun_menu(h: HWND, l: &[&str]) -> Option<usize> { crate::commun::menu(h, l) }

fn clic_droit(h: HWND, b: &mut Barre, z: Option<Zone>) {
    match z {
        Some(Zone::Fenetre(f)) => {
            let f = HWND(f as *mut _);
            let c = commun_menu(h, &["Restaurer", "Réduire", "Agrandir", "", "Fermer"]);
            unsafe { match c {
                Some(0) => activer(f),
                Some(1) => { let _ = ShowWindowAsync(f, SW_MINIMIZE); }
                Some(2) => { let _ = ShowWindowAsync(f, SW_MAXIMIZE); }
                Some(4) => { let _ = PostMessageW(f, WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)); }
                _ => {}
            } }
        }
        Some(Zone::Plateau(i)) => b.plateau.cliquer(i, WM_RBUTTONUP, souris()),
        Some(Zone::Volume) => match commun_menu(h, &["Mélangeur de volume", "Périphériques audio"]) { Some(0) => { ouvrir("sndvol.exe", ""); } Some(1) => { ouvrir("mmsys.cpl", ""); } _ => {} },
        Some(Zone::Horloge) => if commun_menu(h, &["Régler la date et l’heure"]).is_some() { ouvrir("timedate.cpl", ""); },
        Some(Zone::Batterie) => if commun_menu(h, &["Options d’alimentation"]).is_some() { ouvrir("powercfg.cpl", ""); },
        _ => match commun_menu(h, &["Gestionnaire des tâches", "Fichiers", "Exécuter…", "", "Revenir à l’interface Windows"]) {
            Some(0) => { ouvrir("taskmgr.exe", ""); }
            Some(1) => ouvrir_dossier("".as_ref()),
            Some(2) => systeme::executer_dialogue(),
            Some(4) => crate::session::revenir(h),
            _ => {}
        },
    }
}

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(b) = etat::<Barre>(h) else { return DefWindowProcW(h, m, w, l) };
    let zone = |b: &Barre| { let (x, y) = point(l); b.zones.iter().find(|(r, _)| dans(r, x, y)).map(|z| z.1) };
    let ecr = ecran();
    match m {
        WM_PAINT => { peindre(h, |t| b.dessiner(t, &|v| ech(h, v))); return LRESULT(0); }
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_COPYDATA => {
            let c = &*(l.0 as *const COPYDATASTRUCT);
            if c.dwData != 1 || c.lpData.is_null() { return LRESULT(0); }
            let (ok, avis) = b.plateau.recevoir(std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize));
            if let Some(a) = avis { b.avis.notifier(&a.titre, &a.texte, ecr.right, b.bas); }
            redessiner(h);
            return LRESULT(ok as isize);
        }
        WM_TIMER => {
            b.tours += 1;
            let s = GetLocalTime();
            let mut sale = b.plateau.nettoyer() | ((s.wHour, s.wMinute) != b.heure);
            b.heure = (s.wHour, s.wMinute);
            if b.tours % 2 == 0 { sale |= b.mesurer(); }
            if b.tours % 5 == 0 { b.actualiser_taches(); sale = true; }
            b.laisser_passer(h);
            if sale { redessiner(h); }
        }
        WM_MOUSEMOVE => {
            let z = zone(b);
            if !b.suivi {
                let mut s = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                b.suivi = TrackMouseEvent(&mut s).is_ok();
            }
            if z != b.survol {
                b.survol = z;
                match z.and_then(|z| b.info(z)) { Some(t) => b.avis.bulle(&t, point(l).0, ecr.right, b.bas), None => b.avis.cacher_bulle() }
                redessiner(h);
            }
        }
        WM_MOUSELEAVE => { b.suivi = false; b.survol = None; b.avis.cacher_bulle(); redessiner(h); }
        WM_MOUSEWHEEL => {
            let mut p = POINT { x: point(l).0, y: point(l).1 };
            let _ = ScreenToClient(h, &mut p);
            if b.zones.iter().any(|(r, z)| *z == Zone::Volume && dans(r, p.x, p.y)) { systeme::changer_volume(if (w.0 >> 16) as i16 > 0 { 2 } else { -2 }); b.mesurer(); redessiner(h); }
        }
        WM_LBUTTONUP => match zone(b) {
            Some(Zone::Demarrer) => menu::basculer(b.menu),
            Some(Zone::Fenetre(f)) => {
                let f = HWND(f as *mut _);
                if b.active == f.0 as isize && !IsIconic(f).as_bool() { let _ = ShowWindowAsync(f, SW_MINIMIZE); } else { activer(f); }
            }
            Some(Zone::Plateau(i)) => b.plateau.cliquer(i, WM_LBUTTONUP, souris()),
            Some(Zone::Bureau) => b.bureau(),
            Some(Zone::Volume) => { systeme::basculer_silence(); b.mesurer(); redessiner(h); }
            Some(Zone::Reseau) => menu_wifi(h),
            Some(Zone::Horloge) => { ouvrir("timedate.cpl", ""); }
            Some(Zone::Batterie) => { ouvrir("powercfg.cpl", ""); }
            None => {}
        },
        WM_MBUTTONUP => if let Some(Zone::Fenetre(f)) = zone(b) { let _ = PostMessageW(HWND(f as *mut _), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)); },
        WM_RBUTTONUP => { let z = zone(b); clic_droit(h, b, z); }
        WM_HOTKEY => crate::session::raccourci(w.0 as i32, h, b.menu),
        BASCULER_MENU => menu::basculer(b.menu),
        PREMIER_PLAN => { b.active = l.0; b.laisser_passer(h); b.actualiser_taches(); if let Some(t) = b.taches.iter_mut().find(|t| t.h == l.0) { t.appelle = false; } redessiner(h); }
        crate::session::BUREAU => b.bureau(),
        crate::session::NUMERO => if let Some(t) = b.taches.get(w.0) { activer(HWND(t.h as *mut _)); },
        WM_DISPLAYCHANGE => placer(h, b),
        WM_ENDSESSION => if w.0 != 0 { std::process::exit(0) },
        WM_CLOSE => return LRESULT(0),
        _ if m == b.crochet => {
            // Les codes du crochet : 1 creee, 2 detruite, 4 activee, 6 redessinee, 12 touche multimedia ; 0x8000 : attire l'attention.
            let f = l.0;
            match w.0 as u32 & 0x7fff {
                12 => { match (l.0 >> 16) & 0xfff { 8 => systeme::basculer_silence(), 9 => systeme::changer_volume(-2), 10 => systeme::changer_volume(2), _ => return LRESULT(0) } b.mesurer(); redessiner(h); return LRESULT(1); }
                4 => { b.active = f; b.laisser_passer(h); if let Some(t) = b.taches.iter_mut().find(|t| t.h == f) { t.appelle = false; } }
                6 => { b.icones.remove(&f); if w.0 & 0x8000 != 0 && b.active != f { if let Some(t) = b.taches.iter_mut().find(|t| t.h == f) { t.appelle = true; } } }
                _ => {}
            }
            b.actualiser_taches();
            redessiner(h);
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}
fn placer(h: HWND, b: &mut Barre) {
    let e = ecran();
    let haut = HAUTEUR * unsafe { GetDpiForSystem() } as i32 / 96;
    b.bas = e.bottom - haut;
    unsafe {
        let _ = SetWindowPos(h, HWND_TOPMOST, 0, b.bas, e.right, haut, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        // Les fenetres agrandies s'arretent au-dessus de la barre.
        let mut t = RECT { bottom: b.bas, ..e };
        let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut t as *mut _ as _), SPIF_SENDCHANGE);
    }
    redessiner(h);
}
pub fn creer_barre(menu: HWND) -> HWND {
    unsafe {
        let b = Barre { menu, avis: Avis::creer(), taches: vec![], icones: HashMap::new(), plateau: Plateau::default(), zones: vec![], survol: None, active: GetForegroundWindow().0 as isize,
            crochet: RegisterWindowMessageW(w!("SHELLHOOK")), volume: None, batterie: None, en_ligne: false, heure: (99, 99), tours: 0, reduites: vec![], suivi: false, bas: 0 };
        // Ce nom de classe est celui que les programmes cherchent pour poser leur icone.
        let h = creer(Forme { classe: "Shell_TrayWnd", titre: "", ex: WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, style: WS_POPUP | WS_CLIPCHILDREN, cadre: cadre(0, 0, 10, 10), double_clic: false }, procedure, b);
        // Un programme lance en administrateur doit pouvoir nous parler, et l'inverse.
        let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None);
        let b = etat::<Barre>(h).unwrap();
        b.mesurer(); b.actualiser_taches(); placer(h, b);
        FENETRE.store(h.0 as isize, std::sync::atomic::Ordering::Relaxed);
        // 3 : changement de premier plan. Sans injection dans les autres programmes.
        SetWinEventHook(3, 3, None, Some(premier_plan), 0, 0, 0);
        let _ = RegisterShellHookWindow(h);
        SetTimer(h, 1, 1000, None);
        // Les programmes deja ouverts renvoient alors leur icone.
        let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
        h
    }
}
