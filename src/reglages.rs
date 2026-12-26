//! Les Reglages de Coquille : l'appli Parametres de Windows ne s'affiche pas sans explorer.
use crate::{commun::*, ecran::{self, Mode}, lisse::*, systeme, wifi};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASSE: &str = "CoquilleReglages";
const PAGE: u32 = WM_APP + 1;
const COTE: f32 = 190.0;
const PAGES: [(&str, &str, &str); 8] = [("affichage", "Affichage", ECRAN), ("son", "Son", SON), ("apparence", "Apparence", LUNE), ("reseau", "Réseau", WIFI), ("energie", "Alimentation", PILE), ("programmes", "Programmes", APPLIS), ("outils", "Outils Windows", ENGRENAGE), ("apropos", "À propos", INFO)];
/// Seulement des outils qui ont leur propre fenetre : beaucoup d'autres sont des pages de l'Explorateur deguisees.
const OUTILS: [(&str, &str, &str); 9] = [
    ("Gestionnaire des tâches", "Programmes ouverts et démarrage", "taskmgr.exe"), ("Périphériques", "Pilotes et matériel", "devmgmt.msc"),
    ("Date et heure", "Horloge et fuseau horaire", "timedate.cpl"), ("Langue et région", "Formats et clavier", "intl.cpl"),
    ("Souris", "Vitesse, boutons, pointeur", "main.cpl"), ("Système avancé", "Nom du PC, variables, performances", "sysdm.cpl"), ("Disques", "Partitions et lecteurs", "diskmgmt.msc"),
    ("Services", "Programmes de fond de Windows", "services.msc"), ("Pare-feu", "Règles d’entrée et de sortie", "wf.msc"),
];
const DELAIS: [(u32, &str); 6] = [(300, "5 minutes"), (600, "10 minutes"), (1800, "30 minutes"), (3600, "1 heure"), (10800, "3 heures"), (0, "Jamais")];
#[derive(Clone, PartialEq, Debug)]
enum Action { Aucune, Page(usize), Feu(usize), Resolution(Mode), Garder, Annuler, Volume, Muet, Sortie(String), Sombre, Fond, Wifi(usize), Delai(bool, u32), Retirer(usize), Outil(&'static str) }
enum Ligne { Titre(String), Info(String), Choix(String, String, bool, Action), Bascule(String, String, bool, Action), Lien(String, String, Action), Son(u32, bool), Confirmer(u32) }
struct Reglages { page: usize, lignes: Vec<Ligne>, zones: Vec<((f32, f32, f32, f32), Action)>, survol: Option<usize>, souris: (f32, f32), haut: f32, total: f32, prise: bool, essai: Option<(Mode, u32)>, reseaux: Vec<wifi::Reseau>, programmes: Vec<systeme::Programme>, calque: Option<Calque>, suivi: bool }

impl Reglages {
    fn composer(&mut self) {
        let mut l = vec![];
        match PAGES[self.page].0 {
            "affichage" => {
                if let Some((_, s)) = self.essai { l.push(Ligne::Confirmer(s)); }
                l.push(Ligne::Titre("Résolution".into()));
                let a = ecran::actuel();
                for m in ecran::modes() { let ici = a.is_some_and(|a| (a.l, a.h) == (m.l, m.h)); let hz = if ici { a.unwrap().hz } else { m.hz };
                    // 0 ou 1 : l'ecran (souvent virtuel) n'annonce pas sa frequence.
                    l.push(Ligne::Choix(format!("{} × {}", m.l, m.h), if hz > 1 { format!("{hz} Hz") } else { String::new() }, ici, Action::Resolution(m))); }
            }
            "son" => {
                l.push(Ligne::Titre("Volume".into()));
                match systeme::volume() { Some((v, m)) => l.push(Ligne::Son(v, m)), None => l.push(Ligne::Info("Aucune sortie audio sur ce PC.".into())) }
                let s = systeme::sorties();
                if !s.is_empty() { l.push(Ligne::Titre("Sortie".into())); }
                for s in s { l.push(Ligne::Choix(s.nom, String::new(), s.active, Action::Sortie(s.id))); }
                l.push(Ligne::Titre("Avancé".into()));
                l.push(Ligne::Lien("Volume par application".into(), "Le mélangeur de Windows".into(), Action::Outil("sndvol.exe")));
                l.push(Ligne::Lien("Micros et périphériques".into(), "La fenêtre Son de Windows".into(), Action::Outil("mmsys.cpl")));
            }
            "apparence" => {
                l.push(Ligne::Titre("Applications".into()));
                l.push(Ligne::Bascule("Mode sombre".into(), "Pour les applis qui suivent le réglage de Windows".into(), systeme::sombre(), Action::Sombre));
                l.push(Ligne::Titre("Bureau".into()));
                l.push(Ligne::Lien("Fond d’écran".into(), systeme::fond_ecran().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| "Aucun".into()), Action::Fond));
            }
            "reseau" => {
                l.push(Ligne::Titre("État".into()));
                l.push(Ligne::Info(if systeme::en_ligne() { "Connecté." } else { "Hors ligne." }.into()));
                l.push(Ligne::Titre("Wi-Fi".into()));
                if self.reseaux.is_empty() { l.push(Ligne::Info("Aucun réseau Wi-Fi à portée, ou pas de carte Wi-Fi.".into())); }
                for (i, r) in self.reseaux.iter().enumerate() { l.push(Ligne::Choix(r.nom.clone(), format!("{} %{}", r.force, if r.protege { "" } else { ", ouvert" }), r.connecte, Action::Wifi(i))); }
                let c = systeme::cartes();
                if !c.is_empty() { l.push(Ligne::Titre("Cartes et adresses".into())); }
                for (n, a, active) in c { l.push(Ligne::Choix(n, a, active, Action::Aucune)); }
            }
            "energie" => for (veille, t) in [(false, "Éteindre l’écran après"), (true, "Mettre en veille après")] {
                l.push(Ligne::Titre(t.into()));
                let a = systeme::delai(veille);
                for (s, n) in DELAIS { l.push(Ligne::Choix(n.into(), String::new(), a == Some(s), Action::Delai(veille, s))); }
            },
            "programmes" => {
                if self.programmes.is_empty() { l.push(Ligne::Info("Aucun programme à désinstaller.".into())); }
                for (i, p) in self.programmes.iter().enumerate() { l.push(Ligne::Lien(p.nom.clone(), if p.editeur.is_empty() { p.version.clone() } else { format!("{}   {}", p.editeur, p.version) }, Action::Retirer(i))); }
            }
            "outils" => for (n, d, c) in OUTILS { l.push(Ligne::Lien(n.into(), d.into(), Action::Outil(c))); },
            _ => {
                l.push(Ligne::Titre(format!("Coquille {}", env!("CARGO_PKG_VERSION"))));
                l.push(Ligne::Info("Une interface légère à la place de celle de Windows.".into()));
                l.push(Ligne::Info("Secours à tout moment : Ctrl + Alt + Maj + E".into()));
            }
        }
        self.lignes = l;
    }
    fn dessiner(&mut self, h: HWND) {
        let e = ech(h, 100) as f32 / 100.0;
        let Some(c) = self.calque.take() else { return };
        let (l, ht) = (c.l as f32, c.h as f32);
        c.carre((-20.0, -20.0, l + 40.0, ht + 40.0), 1.0, 0xFF28282B, 0xFF28282B);
        self.zones.clear();
        let (x, w, bas) = ((COTE + 24.0) * e, l - (COTE + 48.0) * e, 56.0 * e);
        let mut y = bas - self.haut;
        let lignes = std::mem::take(&mut self.lignes);
        let vise = |r: &(f32, f32, f32, f32)| self.souris.1 > bas && self.souris.0 >= r.0 && self.souris.0 < r.0 + r.2 && self.souris.1 >= r.1 && self.souris.1 < r.1 + r.3;
        for g in &lignes {
            let pas = match g { Ligne::Titre(_) => 40.0, Ligne::Info(_) => 28.0, Ligne::Choix(..) => 40.0, Ligne::Son(..) => 58.0, Ligne::Confirmer(_) => 64.0, _ => 60.0 } * e;
            let r = (x, y, w, pas - 4.0 * e);
            y += pas;
            if r.1 > ht || r.1 + r.3 < 0.0 { continue; }
            let carte = |r| { let f = if vise(&r) { 0xFF3E3E43 } else { 0xFF333337 }; c.carre(r, 10.0 * e, f, f); };
            let deux = |n: &str, d: &str| { c.ecrire(n, (r.0 + 16.0 * e, r.1 + 8.0 * e, w - 100.0 * e, 20.0 * e), 13.5 * e, true, BLANC, Sens::Gauche); c.ecrire(d, (r.0 + 16.0 * e, r.1 + 28.0 * e, w - 100.0 * e, 18.0 * e), 12.0 * e, false, GRIS, Sens::Gauche); };
            match g {
                Ligne::Titre(s) => c.ecrire(s, (r.0, r.1 + 6.0 * e, w, r.3 - 6.0 * e), 15.0 * e, true, BLANC, Sens::Gauche),
                Ligne::Info(s) => c.ecrire(s, r, 13.0 * e, false, GRIS, Sens::Gauche),
                Ligne::Choix(n, d, ici, a) => {
                    carte(r);
                    if *ici { c.symbole(COCHE, (r.0 + 8.0 * e, r.1, 24.0 * e, r.3), 13.0 * e, 0xFF5CA8FF); }
                    c.ecrire(n, (r.0 + 38.0 * e, r.1, w - 226.0 * e, r.3), 13.5 * e, *ici, BLANC, Sens::Gauche);
                    c.ecrire(d, (r.0 + w - 186.0 * e, r.1, 170.0 * e, r.3), 12.0 * e, false, GRIS, Sens::Droite);
                    self.zones.push((r, a.clone()));
                }
                Ligne::Bascule(n, d, on, a) => {
                    carte(r); deux(n, d);
                    let (bx, by) = (r.0 + w - 58.0 * e, r.1 + (r.3 - 24.0 * e) / 2.0);
                    let f = if *on { 0xFF2F7DF6 } else { 0xFF5A5A60 };
                    c.carre((bx, by, 42.0 * e, 24.0 * e), 12.0 * e, f, f);
                    c.rond(bx + if *on { 30.0 } else { 12.0 } * e, by + 12.0 * e, 19.0 * e, 0xFFFFFFFF);
                    self.zones.push((r, a.clone()));
                }
                Ligne::Lien(n, d, a) => { carte(r); deux(n, d); c.ecrire("›", (r.0 + w - 40.0 * e, r.1, 24.0 * e, r.3), 18.0 * e, false, GRIS, Sens::Droite); self.zones.push((r, a.clone())); }
                Ligne::Son(v, muet) => {
                    let g = (r.0, r.1 + 8.0 * e, w - 70.0 * e, 32.0 * e);
                    self.zones.push(((g.0, g.1, g.3, g.3), Action::Muet)); self.zones.push((g, Action::Volume));
                    c.glissiere(g, if *muet { 0 } else { *v }, if *muet || *v == 0 { MUET } else { SON }, e);
                    c.ecrire(&if *muet { "Muet".into() } else { format!("{v} %") }, (r.0 + w - 64.0 * e, g.1, 60.0 * e, g.3), 13.0 * e, false, GRIS, Sens::Droite);
                }
                Ligne::Confirmer(s) => {
                    c.carre(r, 10.0 * e, 0xFF24497F, 0xFF24497F);
                    c.ecrire(&format!("Garder cet affichage ? Retour dans {s} s"), (r.0 + 16.0 * e, r.1, w - 220.0 * e, r.3), 13.0 * e, true, BLANC, Sens::Gauche);
                    for (i, (n, a)) in [("Annuler", Action::Annuler), ("Garder", Action::Garder)].into_iter().enumerate() {
                        let b = (r.0 + w - (190.0 - i as f32 * 92.0) * e, r.1 + 13.0 * e, 84.0 * e, 34.0 * e);
                        let f = if vise(&b) { 0x60FFFFFF } else { 0x35FFFFFF };
                        c.carre(b, 8.0 * e, f, f); c.ecrire(n, b, 13.0 * e, false, BLANC, Sens::Centre);
                        self.zones.push((b, a));
                    }
                }
            }
        }
        self.lignes = lignes;
        self.total = y + self.haut + 16.0 * e;
        // Le titre et la colonne passent par-dessus la liste qui defile.
        c.carre((COTE * e, -10.0, l, bas + 6.0 * e), 1.0, 0xFF28282B, 0xFF28282B);
        c.carre((-20.0, -20.0, COTE * e + 20.0, ht + 40.0), 1.0, 0xFF1F1F22, 0xFF1F1F22);
        c.ecrire(PAGES[self.page].1, (x, 14.0 * e, w, 30.0 * e), 19.0 * e, true, BLANC, Sens::Gauche);
        let mut fixes = vec![];
        for (i, f) in [0xFFFF5E57u32, 0xFFFEBC2E, 0xFF28C840].into_iter().enumerate() { let cx = (22.0 + i as f32 * 20.0) * e; c.rond(cx, 20.0 * e, 12.5 * e, f); fixes.push(((cx - 10.0 * e, 10.0 * e, 20.0 * e, 20.0 * e), Action::Feu(i))); }
        for (i, (_, n, s)) in PAGES.iter().enumerate() {
            let r = (10.0 * e, (52.0 + i as f32 * 38.0) * e, (COTE - 20.0) * e, 34.0 * e);
            let ici = i == self.page;
            if ici { c.carre(r, 8.0 * e, 0xFF2F7DF6, 0xFF2F7DF6); } else if self.souris.0 >= r.0 && self.souris.0 < r.0 + r.2 && self.souris.1 >= r.1 && self.souris.1 < r.1 + r.3 { c.carre(r, 8.0 * e, 0xFF333337, 0xFF333337); }
            c.symbole(s, (r.0 + 6.0 * e, r.1, 26.0 * e, r.3), 15.0 * e, BLANC);
            c.ecrire(n, (r.0 + 38.0 * e, r.1, r.2 - 40.0 * e, r.3), 13.0 * e, ici, BLANC, Sens::Gauche);
            fixes.push((r, Action::Page(i)));
        }
        // Ce qui est masque par l'en-tete ne doit pas recevoir de clic.
        fixes.push(((COTE * e, 0.0, l, bas - 6.0 * e), Action::Aucune));
        fixes.append(&mut self.zones);
        self.zones = fixes;
        self.calque = Some(c);
    }
    fn sous(&self, x: f32, y: f32) -> Option<usize> { self.zones.iter().position(|(r, _)| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3) }
    fn aller(&mut self, h: HWND, p: usize) {
        self.page = p; self.haut = 0.0;
        if PAGES[p].0 == "reseau" { self.reseaux = wifi::reseaux(); }
        if PAGES[p].0 == "programmes" { self.programmes = systeme::programmes(); }
        self.rafraichir(h);
    }
    fn rafraichir(&mut self, h: HWND) { self.composer(); self.dessiner(h); crate::dessin::redessiner(h); }
    fn volume(&mut self, x: f32) {
        let Some((r, _)) = self.zones.iter().find(|z| z.1 == Action::Volume) else { return };
        let d = r.3 / 2.0;
        systeme::regler_volume((((x - r.0 - d) / (r.2 - 2.0 * d)).clamp(0.0, 1.0) * 100.0).round() as u32);
    }
    fn agir(&mut self, h: HWND, a: Action) {
        unsafe {
            match a {
                Action::Aucune | Action::Volume => return,
                Action::Page(p) => return self.aller(h, p),
                Action::Feu(0) => { if self.essai.take().is_some() { ecran::annuler(); } let _ = DestroyWindow(h); return; }
                Action::Feu(1) => { let _ = ShowWindow(h, SW_MINIMIZE); return; }
                Action::Feu(_) => { let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); return; }
                Action::Resolution(m) => {
                    if ecran::actuel().is_some_and(|a| (a.l, a.h) == (m.l, m.h)) { return; }
                    // Un ecran noir doit se reparer tout seul : sans confirmation, on revient en arriere.
                    if ecran::appliquer(m, false) { self.essai = Some((m, 15)); self.haut = 0.0; SetTimer(h, 1, 1000, None); } else { message(h, "Cet écran a refusé cette résolution.", MB_ICONINFORMATION); }
                }
                Action::Garder => if let Some((m, _)) = self.essai.take() { let _ = KillTimer(h, 1); ecran::appliquer(m, true); },
                Action::Annuler => { self.essai = None; let _ = KillTimer(h, 1); ecran::annuler(); }
                Action::Muet => systeme::basculer_silence(),
                Action::Sortie(id) => systeme::choisir_sortie(&id),
                Action::Sombre => systeme::regler_sombre(!systeme::sombre()),
                Action::Fond => crate::bureau::choisir_fond(h),
                Action::Wifi(i) => { if let Some(r) = self.reseaux.get(i) { wifi::connecter(r, h); } }
                Action::Delai(v, s) => systeme::regler_delai(v, s),
                Action::Retirer(i) => {
                    let Some(p) = self.programmes.get(i).cloned() else { return };
                    if message(h, &format!("Désinstaller « {} » ?", p.nom), MB_YESNO | MB_ICONQUESTION) == IDYES { systeme::lancer_ligne(&p.retrait); }
                }
                Action::Outil(o) => if !ouvrir(o, "") { message(h, "Cet outil n’est pas disponible sur ce Windows.", MB_ICONINFORMATION); },
            }
        }
        self.rafraichir(h);
    }
}
unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(s) = etat::<Reglages>(h) else { return DefWindowProcW(h, m, w, l) };
    let (x, y) = (point(l).0 as f32, point(l).1 as f32);
    if let Some(r) = sans_titre(h, m, w, l, |x, y| y < ech(h, 44) && !matches!(s.sous(x as f32, y as f32).map(|i| &s.zones[i].1), Some(Action::Feu(_)))) { return r; }
    match m {
        WM_PAINT => { let mut p = PAINTSTRUCT::default(); let dc = BeginPaint(h, &mut p); if let Some(c) = &s.calque { c.copier(dc); } let _ = EndPaint(h, &p); }
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE => { let (cx, cy) = point(l); if cx > 0 && cy > 0 { s.calque = Calque::neuf(cx, cy); s.dessiner(h); crate::dessin::redessiner(h); } }
        WM_GETMINMAXINFO => (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: ech(h, 600), y: ech(h, 380) },
        PAGE => { s.aller(h, w.0.min(PAGES.len() - 1)); let _ = ShowWindow(h, SW_SHOWNORMAL); let _ = SetForegroundWindow(h); }
        WM_MOUSEMOVE => {
            s.souris = (x, y);
            if s.prise { s.volume(x); s.rafraichir(h); return LRESULT(0); }
            if !s.suivi { let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; s.suivi = TrackMouseEvent(&mut t).is_ok(); }
            let q = s.sous(x, y);
            if q != s.survol { s.survol = q; s.dessiner(h); crate::dessin::redessiner(h); }
        }
        windows::Win32::UI::Controls::WM_MOUSELEAVE => { s.suivi = false; s.survol = None; s.souris = (-1.0, -1.0); s.dessiner(h); crate::dessin::redessiner(h); }
        WM_LBUTTONDOWN => if s.sous(x, y).is_some_and(|i| s.zones[i].1 == Action::Volume) { s.prise = true; SetCapture(h); s.volume(x); s.rafraichir(h); },
        WM_LBUTTONUP => if s.prise { s.prise = false; let _ = ReleaseCapture(); } else if let Some(i) = s.sous(x, y) { let a = s.zones[i].1.clone(); s.agir(h, a); },
        WM_CAPTURECHANGED => s.prise = false,
        // Au retour d'une desinstallation, la liste doit etre a jour.
        WM_ACTIVATE if w.0 & 0xffff != 0 && PAGES[s.page].0 == "programmes" => { s.programmes = systeme::programmes(); s.rafraichir(h); }
        WM_MOUSEWHEEL => {
            let vu = s.calque.as_ref().map_or(0.0, |c| c.h as f32);
            s.haut = (s.haut - (w.0 >> 16) as i16 as f32 * 0.6).clamp(0.0, (s.total - vu).max(0.0));
            s.dessiner(h); crate::dessin::redessiner(h);
        }
        WM_TIMER => { if let Some((m, n)) = s.essai { if n <= 1 { s.agir(h, Action::Annuler); } else { s.essai = Some((m, n - 1)); s.rafraichir(h); } } }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}
pub fn fenetre(page: &str) {
    let p = PAGES.iter().position(|x| x.0 == page).unwrap_or(0);
    unsafe {
        let _ = windows::Win32::System::Ole::OleInitialize(None);
        let c = large(CLASSE);
        // Une seule fenetre de reglages : la deuxieme demande change de page.
        if let Some(h) = FindWindowW(ptr(&c), None).ok().filter(|h| !h.is_invalid()) { let _ = AllowSetForegroundWindow(ASFW_ANY); let _ = PostMessageW(h, PAGE, WPARAM(p), LPARAM(0)); return; }
        demarrer();
        let s = Reglages { page: p, lignes: vec![], zones: vec![], survol: None, souris: (-1.0, -1.0), haut: 0.0, total: 0.0, prise: false, essai: None, reseaux: vec![], programmes: vec![], calque: None, suivi: false };
        let h = creer(Forme { classe: CLASSE, titre: "Réglages", ex: WINDOW_EX_STYLE(0), style: WS_OVERLAPPEDWINDOW, cadre: RECT { left: 0, top: 0, right: 100, bottom: 100 }, double_clic: false }, procedure, s);
        centrer(h, 780, 540);
        if let Some(s) = etat::<Reglages>(h) { s.aller(h, p); }
        let _ = ShowWindow(h, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(h);
    }
    boucle();
}
