//! Double-clic sur coquille.exe : essayer, installer ou enlever.
use crate::{commun::*, dessin::*, systeme};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Accueil { choix: Option<usize>, installe: bool }
fn options(i: bool) -> [(&'static str, &'static str); 3] {
    [("Essayer", "Ferme l’interface de Windows et ses fenêtres de dossiers, sans rien installer."),
     if i { ("Mettre à jour", "Remplace la version installée sur ce compte.") } else { ("Installer", "Coquille s’ouvrira à la prochaine connexion, pour ce compte seulement.") },
     ("Désinstaller", "Remet l’interface de Windows à la prochaine connexion.")]
}
fn zone(h: HWND, i: i32, l: i32) -> RECT { cadre(ech(h, 20), ech(h, 96 + i * 72), l - ech(h, 40), ech(h, 62)) }

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(a) = etat::<Accueil>(h) else { return DefWindowProcW(h, m, w, l) };
    let mut r = RECT::default();
    let _ = GetClientRect(h, &mut r);
    let sous = || { let (x, y) = point(l); (0..3).find(|i| dans(&zone(h, *i, r.right), x, y)).map(|i| i as usize) };
    match m {
        WM_PAINT => peindre(h, |t| {
            let e = |v| ech(h, v);
            t.plein(cadre(0, 0, t.l, t.h), PANNEAU);
            t.texte("Coquille", cadre(e(20), e(16), t.l - e(40), e(34)), TEXTE, e(24), true, GAUCHE);
            t.texte("Une interface légère à la place de celle de Windows.", cadre(e(20), e(52), t.l - e(40), e(24)), DISCRET, e(13), false, GAUCHE);
            for (i, (n, d)) in options(a.installe).iter().enumerate() {
                let z = zone(h, i as i32, t.l);
                t.arrondi(z, if a.choix == Some(i) { CHOISI } else { SURVOL }, e(10));
                t.texte(n, cadre(z.left + e(16), z.top + e(8), z.right - z.left - e(32), e(24)), TEXTE, e(15), true, GAUCHE);
                t.texte(d, cadre(z.left + e(16), z.top + e(32), z.right - z.left - e(32), e(20)), DISCRET, e(12), false, GAUCHE);
            }
            t.texte("Secours à tout moment : Ctrl + Alt + Maj + E", cadre(e(20), t.h - e(40), t.l - e(40), e(24)), ACCENT, e(13), false, CENTRE);
        }),
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => { let s = sous(); if s != a.choix { a.choix = s; redessiner(h); } }
        WM_LBUTTONUP => match sous() {
            Some(0) => { ouvrir_moi(&["--garde".as_ref(), "--essai".as_ref()]); let _ = DestroyWindow(h); }
            Some(1) => match systeme::installer() {
                Ok(()) => { a.installe = true; redessiner(h); message(h, "C’est installé. Déconnectez-vous puis reconnectez-vous pour démarrer sur Coquille.", MB_ICONINFORMATION); }
                Err(e) => { message(h, &format!("Installation impossible : {e}"), MB_ICONWARNING); }
            },
            Some(_) => { systeme::desinstaller(); a.installe = false; redessiner(h); message(h, "C’est enlevé. L’interface de Windows reviendra à la prochaine connexion.", MB_ICONINFORMATION); }
            None => {}
        },
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}
pub fn accueil() {
    unsafe {
        let h = creer(Forme { classe: "CoquilleAccueil", titre: "Coquille", ex: WINDOW_EX_STYLE(0), style: WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, cadre: cadre(200, 150, 540, 400), double_clic: false }, procedure, Accueil { choix: None, installe: systeme::installe() });
        let _ = SetWindowPos(h, None, 0, 0, ech(h, 540), ech(h, 400), SWP_NOMOVE | SWP_NOZORDER);
        habiller(h);
        let _ = ShowWindow(h, SW_SHOW);
    }
    boucle();
}
