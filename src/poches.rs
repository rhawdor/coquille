//! Les icones des programmes en arriere-plan, rangees derriere la fleche du Dock.
use crate::{barre, commun::*, dock, lisse::*};
use windows::Win32::Foundation::*;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::*;

const CASE: f32 = 42.0;
const PIED: f32 = 24.0;
#[derive(Clone, PartialEq)]
pub struct Poche { pub n: usize, pub icone: isize, pub nom: String }
struct Poches { l: Vec<Poche>, images: Vec<Option<Image>>, survol: Option<usize> }

fn cols(n: usize) -> usize { n.clamp(1, 5) }
fn e() -> f32 { unsafe { GetDpiForSystem() as f32 / 96.0 } }
fn dessiner(h: HWND, p: &Poches) {
    let e = e();
    let (n, k) = (p.l.len(), cols(p.l.len()));
    let (l, ht) = ((k as f32 * CASE + 20.0).max(180.0) * e, (n.div_ceil(k) as f32 * CASE + 20.0 + PIED) * e);
    let Some(c) = Calque::neuf(l as i32, ht as i32) else { return };
    let f = (0.5, 0.5, l - 1.5, ht - 1.5);
    c.vider(); c.carre(f, 16.0 * e, 0xF5323236, 0xF528282C); c.bord(f, 16.0 * e, 0x30FFFFFF, 1.0);
    let marge = (l - k as f32 * CASE * e) / 2.0;
    for (i, m) in p.images.iter().enumerate() {
        let r = (marge + (i % k) as f32 * CASE * e, (10.0 + (i / k) as f32 * CASE) * e, CASE * e, CASE * e);
        if p.survol == Some(i) { c.carre((r.0 + 2.0 * e, r.1 + 2.0 * e, r.2 - 4.0 * e, r.3 - 4.0 * e), 9.0 * e, 0x30FFFFFF, 0x30FFFFFF); }
        if let Some(m) = m { c.image_dans(m, (r.0 + 10.0 * e, r.1 + 10.0 * e, 22.0 * e, 22.0 * e)); }
    }
    let nom = p.survol.and_then(|i| p.l.get(i)).map_or("En arrière-plan", |x| x.nom.lines().next().unwrap_or(""));
    c.ecrire(nom, (8.0 * e, ht - (PIED + 6.0) * e, l - 16.0 * e, PIED * e), 11.5 * e, false, GRIS, Sens::Centre);
    let ecr = barre::ecran();
    let x = (dock::ancre_plateau() - l as i32 / 2).clamp(8, (ecr.right - l as i32 - 8).max(8));
    c.montrer(h, x, ecr.bottom - (dock::RESERVE as f32 * e) as i32 - ht as i32 - 4);
}
fn sous(p: &Poches, l: LPARAM) -> Option<usize> {
    let (e, k) = (e(), cols(p.l.len()));
    let large = (k as f32 * CASE + 20.0).max(180.0) * e;
    let (x, y) = ((point(l).0 as f32 - (large - k as f32 * CASE * e) / 2.0) / (CASE * e), (point(l).1 as f32 - 10.0 * e) / (CASE * e));
    if x < 0.0 || y < 0.0 || x >= k as f32 { return None; }
    Some(y as usize * k + x as usize).filter(|i| *i < p.l.len())
}
fn cacher(h: HWND) { unsafe { let _ = ShowWindow(h, SW_HIDE); } }
pub fn recevoir(h: HWND, l: Vec<Poche>) {
    let Some(p) = etat::<Poches>(h) else { return };
    p.images = l.iter().map(|x| Image::depuis_icone(x.icone, 32)).collect();
    p.l = l; p.survol = None;
    if p.l.is_empty() { cacher(h); } else if visible(h) { dessiner(h, p); }
}
pub fn visible(h: HWND) -> bool { unsafe { IsWindowVisible(h).as_bool() } }
pub fn basculer(h: HWND, l: Vec<Poche>) {
    if visible(h) { return cacher(h); }
    if l.is_empty() { return; }
    recevoir(h, l);
    let Some(p) = etat::<Poches>(h) else { return };
    dessiner(h, p);
    unsafe { let _ = SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW); let _ = SetForegroundWindow(h); }
}
unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(p) = etat::<Poches>(h) else { return DefWindowProcW(h, m, w, l) };
    match m {
        WM_MOUSEMOVE => { let s = sous(p, l); if s != p.survol { p.survol = s; dessiner(h, p); } }
        WM_LBUTTONUP | WM_RBUTTONUP => if let Some(x) = sous(p, l).and_then(|i| p.l.get(i)) { let _ = PostMessageW(barre::poignee(), barre::CLIC_PLATEAU, WPARAM(x.n), LPARAM(m as isize)); },
        WM_KEYDOWN if w.0 == 27 => cacher(h),
        WM_ACTIVATE if w.0 & 0xffff == 0 => cacher(h),
        WM_CLOSE => cacher(h),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}
pub fn creer_poches() -> HWND {
    creer(Forme { classe: "CoquillePoches", titre: "Applications en arrière-plan", ex: WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, style: WS_POPUP, cadre: RECT { right: 10, bottom: 10, ..Default::default() }, double_clic: false }, procedure, Poches { l: vec![], images: vec![], survol: None })
}
