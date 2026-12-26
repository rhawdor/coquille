//! Notifications, en haut a droite.
use crate::{commun::*, dessin::*};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{DT_EDITCONTROL, DT_NOPREFIX, DT_WORDBREAK};
use windows::Win32::UI::WindowsAndMessaging::*;

struct Carte { titre: String, texte: String }

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => if let Some(c) = etat::<Carte>(h) {
            let e = |v| ech(h, v);
            peindre(h, |t| {
                t.plein(cadre(0, 0, t.l, t.h), SURVOL);
                t.plein(cadre(0, 0, e(4), t.h), ACCENT);
                t.texte(&c.titre, cadre(e(16), e(10), t.l - e(28), e(20)), TEXTE, e(14), true, GAUCHE);
                t.ecrire(&c.texte, cadre(e(16), e(34), t.l - e(28), t.h - e(42)), DISCRET, e(13), false, DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX);
            });
            return LRESULT(0);
        },
        WM_TIMER | WM_LBUTTONUP => { let _ = KillTimer(h, 1); let _ = ShowWindow(h, SW_HIDE); }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}
fn fenetre(classe: &str) -> HWND {
    creer(Forme { classe, titre: "", ex: WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, style: WS_POPUP, cadre: cadre(0, 0, 10, 10), double_clic: false }, procedure, Carte { titre: String::new(), texte: String::new() })
}
static SILENCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn silence() -> bool { SILENCE.load(std::sync::atomic::Ordering::Relaxed) }
pub fn regler_silence(s: bool) { SILENCE.store(s, std::sync::atomic::Ordering::Relaxed); }
#[derive(Clone, Copy)]
pub struct Avis { note: HWND }
impl Avis {
    pub fn creer() -> Avis {
        let a = Avis { note: fenetre("CoquilleNote") };
        habiller(a.note);
        a
    }
    /// `haut` : bas de la barre, sous laquelle tout s'affiche.
    pub fn notifier(&self, titre: &str, texte: &str, droite: i32, haut: i32) {
        if silence() { return; }
        let e = |v| ech(self.note, v);
        let titre = if titre.is_empty() { "Notification" } else { titre };
        self.montrer(self.note, titre, texte, cadre(droite - e(352), haut + e(12), e(340), e(100)), 6000);
    }
    fn montrer(&self, h: HWND, titre: &str, texte: &str, r: RECT, ms: u32) {
        let Some(c) = etat::<Carte>(h) else { return };
        c.titre = titre.into(); c.texte = texte.into();
        unsafe {
            let _ = SetWindowPos(h, HWND_TOPMOST, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            SetTimer(h, 1, ms, None);
        }
        redessiner(h);
    }
}
