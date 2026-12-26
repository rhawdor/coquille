//! La « barre des taches » : une fenetre jamais montree, que les autres programmes cherchent par son nom.
//! Elle recoit leurs icones, suit les fenetres ouvertes et tient le Dock au courant.
use crate::{apercu, avis::Avis, centre, commun::*, coque, dessin::cadre, detour, dock, menu, plateau::Plateau, poches::{self, Poche}, systeme};
use std::collections::HashMap;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const BASCULER_MENU: u32 = WM_APP + 1;
const PREMIER_PLAN: u32 = WM_APP + 3;
pub const CLIC_PLATEAU: u32 = WM_APP + 4;
pub const POCHES: u32 = WM_APP + 5;
static FENETRE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub fn poignee() -> HWND { HWND(FENETRE.load(std::sync::atomic::Ordering::Relaxed) as *mut _) }
/// Le crochet du Shell oublie certains changements de fenetre active ; celui-ci, non.
unsafe extern "system" fn premier_plan(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    let _ = PostMessageW(HWND(FENETRE.load(std::sync::atomic::Ordering::Relaxed) as *mut _), PREMIER_PLAN, WPARAM(0), LPARAM(h.0 as isize));
}

#[derive(Clone, PartialEq)]
pub struct Tache { pub h: isize, pub titre: String, pub prog: String, pub icone: isize, pub appelle: bool }
struct Barre {
    menu: HWND, dock: HWND, apercu: HWND, centre: HWND, poches: HWND, avis: Avis, taches: Vec<Tache>, icones: HashMap<isize, isize>, plateau: Plateau,
    active: isize, crochet: u32,
    volume: Option<(u32, bool)>, batterie: Option<(u8, bool)>, en_ligne: bool, sans_fil: bool, heure: (u16, u16), tours: u32,
    reduites: Vec<isize>,
}

pub fn ecran() -> RECT { unsafe { cadre(0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) } }

/// Vraie fenetre de programme, celle qui merite un bouton.
fn est_tache(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() || detour::est_fenetre_explorer(h) { return false; }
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
        let p = programme(h);
        if std::path::Path::new(&p).is_absolute() { coque::icone(std::path::Path::new(&p), false, true, false) } else { 0 }
    }
}
/// Chemin du programme d'une fenetre. Les applis du Store partagent un meme hote : chacune compte alors a part.
fn programme(h: HWND) -> String {
    unsafe {
        let mut c = [0u16; 32];
        GetClassNameW(h, &mut c);
        if etroit(&c) == crate::reglages::CLASSE { return dock::REGLAGES.into(); }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let seule = format!("fenetre:{}", h.0 as isize);
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return seule };
        let mut t = [0u16; 1024];
        let mut n = 1024;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_FORMAT(0), windows::core::PWSTR(t.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        let c = etroit(&t);
        if ok && !c.to_lowercase().ends_with("applicationframehost.exe") { c } else { seule }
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
            if !self.taches.iter().any(|t| t.h == h) { self.taches.push(Tache { h, titre: String::new(), prog: programme(HWND(h as *mut _)), icone: 0, appelle: false }); }
        }
        for t in &mut self.taches {
            let h = HWND(t.h as *mut _);
            let mut b = [0u16; 256];
            unsafe { GetWindowTextW(h, &mut b); }
            t.titre = etroit(&b);
            t.icone = *self.icones.entry(t.h).or_insert_with(|| icone_de(h));
        }
        dock::recevoir(self.dock, &self.taches, self.active);
    }
    fn poches(&self) -> Vec<Poche> { self.plateau.visibles().map(|(n, i)| Poche { n, icone: i.image, nom: i.bulle.clone() }).collect() }
    /// Tient a jour la partie droite du Dock : son, reseau, batterie, heure.
    fn publier(&mut self) {
        const JOURS: [&str; 7] = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."];
        const MOIS: [&str; 12] = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
        let s = unsafe { GetLocalTime() };
        let p = self.poches();
        dock::recevoir_etat(self.dock, dock::Etat { volume: self.volume, batterie: self.batterie, en_ligne: self.en_ligne, sans_fil: self.sans_fil, plateau: !p.is_empty(),
            heure: format!("{:02}:{:02}", s.wHour, s.wMinute), date: format!("{} {} {}", JOURS[s.wDayOfWeek as usize % 7], s.wDay, MOIS[(s.wMonth as usize + 11) % 12]) });
        if poches::visible(self.poches) { poches::recevoir(self.poches, p); }
    }
    fn mesurer(&mut self) -> bool {
        let n = (systeme::volume(), systeme::batterie(), systeme::en_ligne());
        let change = n != (self.volume, self.batterie, self.en_ligne);
        (self.volume, self.batterie, self.en_ligne) = n;
        change
    }
    /// Le Dock s'efface devant un jeu ou une video en plein ecran.
    fn laisser_passer(&self) {
        unsafe {
            let f = GetForegroundWindow();
            let mut r = RECT::default();
            let mut c = [0u16; 32];
            GetClassNameW(f, &mut c);
            let e = ecran();
            let plein = !f.is_invalid() && f != GetDesktopWindow() && !["Progman", "WorkerW", "#32769", "CoquilleApercu", "CoquilleGrille"].contains(&etroit(&c).as_str()) && GetWindowRect(f, &mut r).is_ok() && r.left <= 0 && r.top <= 0 && r.right >= e.right && r.bottom >= e.bottom;
            if plein == IsWindowVisible(self.dock).as_bool() { let _ = SetWindowPos(self.dock, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | if plein { SWP_HIDEWINDOW } else { SWP_SHOWWINDOW }); }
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
}

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(b) = etat::<Barre>(h) else { return DefWindowProcW(h, m, w, l) };
    let ecr = ecran();
    match m {
        WM_COPYDATA => {
            let c = &*(l.0 as *const COPYDATASTRUCT);
            if c.dwData != 1 || c.lpData.is_null() { return LRESULT(0); }
            let (ok, avis) = b.plateau.recevoir(std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize));
            if let Some(a) = avis { b.avis.notifier(&a.titre, &a.texte, ecr.right, 0); }
            b.publier();
            return LRESULT(ok as isize);
        }
        WM_TIMER => {
            b.tours += 1;
            let s = GetLocalTime();
            let mut sale = b.plateau.nettoyer() | ((s.wHour, s.wMinute) != b.heure);
            b.heure = (s.wHour, s.wMinute);
            if b.tours % 2 == 0 { sale |= b.mesurer(); }
            if b.tours % 5 == 0 { b.actualiser_taches(); }
            b.laisser_passer();
            if sale { b.publier(); }
        }
        WM_HOTKEY => crate::session::raccourci(w.0 as i32, h, b.menu),
        CLIC_PLATEAU => b.plateau.cliquer(w.0, l.0 as u32, souris()),
        POCHES => { let p = b.poches(); poches::basculer(b.poches, p); }
        BASCULER_MENU => menu::basculer(b.menu),
        PREMIER_PLAN => {
            // Nos propres menus prennent le premier plan un instant : le programme actif reste celui d'avant.
            let mut pid = 0;
            GetWindowThreadProcessId(HWND(l.0 as *mut _), Some(&mut pid));
            let mut c = [0u16; 32];
            GetClassNameW(HWND(l.0 as *mut _), &mut c);
            if pid == std::process::id() && etroit(&c) != "Progman" { return LRESULT(0); }
            b.active = l.0; b.laisser_passer(); b.actualiser_taches(); if let Some(t) = b.taches.iter_mut().find(|t| t.h == l.0) { t.appelle = false; } }
        crate::session::BUREAU => b.bureau(),
        crate::session::CENTRE => centre::basculer(b.centre),
        crate::session::APERCU => { b.actualiser_taches(); apercu::basculer(b.apercu, &b.taches, b.active); }
        crate::session::NUMERO => { let _ = PostMessageW(b.dock, m, w, l); }
        WM_DISPLAYCHANGE => placer(h),
        WM_ENDSESSION => if w.0 != 0 { std::process::exit(0) },
        WM_CLOSE => return LRESULT(0),
        _ if m == b.crochet => {
            // Les codes du crochet : 1 creee, 2 detruite, 4 activee, 6 redessinee, 12 touche multimedia ; 0x8000 : attire l'attention.
            let f = l.0;
            match w.0 as u32 & 0x7fff {
                12 => { match (l.0 >> 16) & 0xfff { 8 => systeme::basculer_silence(), 9 => systeme::changer_volume(-2), 10 => systeme::changer_volume(2), _ => return LRESULT(0) } b.mesurer(); b.publier(); return LRESULT(1); }
                4 => { b.laisser_passer(); if let Some(t) = b.taches.iter_mut().find(|t| t.h == f) { t.appelle = false; } }
                6 => { b.icones.remove(&f); if w.0 & 0x8000 != 0 && b.active != f { if let Some(t) = b.taches.iter_mut().find(|t| t.h == f) { t.appelle = true; } } }
                _ => {}
            }
            b.actualiser_taches();
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}
fn placer(h: HWND) {
    let e = ecran();
    let r = dock::RESERVE * unsafe { GetDpiForSystem() } as i32 / 96;
    unsafe {
        // Jamais montree : elle est la ou les programmes cherchent la barre des taches, derriere le Dock.
        let _ = SetWindowPos(h, None, 0, e.bottom - r, e.right, r, SWP_NOACTIVATE | SWP_NOZORDER);
        // Les fenetres agrandies s'arretent au Dock.
        let mut t = RECT { bottom: e.bottom - r, ..e };
        let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut t as *mut _ as _), SPIF_SENDCHANGE);
    }
}
pub fn creer_barre(menu: HWND) -> HWND {
    unsafe {
        let b = Barre { menu, dock: dock::creer_dock(menu), apercu: apercu::creer_apercu(), centre: centre::creer_centre(), poches: poches::creer_poches(), avis: Avis::creer(), taches: vec![], icones: HashMap::new(), plateau: Plateau::default(), active: GetForegroundWindow().0 as isize,
            crochet: RegisterWindowMessageW(w!("SHELLHOOK")), volume: None, batterie: None, en_ligne: false, sans_fil: crate::wifi::presente(), heure: (99, 99), tours: 0, reduites: vec![] };
        // Ce nom de classe est celui que les programmes cherchent pour poser leur icone.
        let h = creer(Forme { classe: "Shell_TrayWnd", titre: "", ex: WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, style: WS_POPUP | WS_CLIPCHILDREN, cadre: cadre(0, 0, 10, 10), double_clic: false }, procedure, b);
        // Un programme lance en administrateur doit pouvoir nous parler, et l'inverse.
        let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None);
        let b = etat::<Barre>(h).unwrap();
        b.mesurer(); b.actualiser_taches(); b.publier(); placer(h);
        FENETRE.store(h.0 as isize, std::sync::atomic::Ordering::Relaxed);
        // 3 : changement de premier plan. Sans injection dans les autres programmes.
        SetWinEventHook(3, 3, None, Some(premier_plan), 0, 0, 0);
        // 0x8000 : une fenetre vient de naitre. Celles de l'Explorateur sont detournees avant d'apparaitre.
        SetWinEventHook(0x8000, 0x8000, None, Some(detour::creation), 0, 0, 2);
        let _ = RegisterShellHookWindow(h);
        SetTimer(h, 1, 1000, None);
        // Les programmes deja ouverts renvoient alors leur icone.
        let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
        h
    }
}
