//! Resolution de l'ecran principal.
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mode { pub l: u32, pub h: u32, pub hz: u32 }

fn lire(n: ENUM_DISPLAY_SETTINGS_MODE) -> Option<(Mode, DEVMODEW)> {
    let mut d = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
    unsafe { EnumDisplaySettingsW(PCWSTR::null(), n, &mut d).as_bool() }.then(|| (Mode { l: d.dmPelsWidth, h: d.dmPelsHeight, hz: d.dmDisplayFrequency }, d))
}
pub fn actuel() -> Option<Mode> { lire(ENUM_CURRENT_SETTINGS).map(|x| x.0) }
/// Une ligne par taille, a la meilleure frequence, de la plus grande a la plus petite.
pub fn trier(mut v: Vec<Mode>) -> Vec<Mode> {
    v.retain(|m| m.l >= 800 && m.h >= 600);
    v.sort_by_key(|m| std::cmp::Reverse((m.l, m.h, m.hz)));
    v.dedup_by_key(|m| (m.l, m.h));
    v
}
pub fn modes() -> Vec<Mode> { trier((0..).map_while(|i| lire(ENUM_DISPLAY_SETTINGS_MODE(i)).map(|x| x.0)).collect()) }
/// `garder` ecrit le choix ; sinon il disparait au prochain `annuler` ou a la deconnexion.
pub fn appliquer(m: Mode, garder: bool) -> bool {
    let d = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, dmPelsWidth: m.l, dmPelsHeight: m.h, dmDisplayFrequency: m.hz, dmFields: DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY, ..Default::default() };
    unsafe { ChangeDisplaySettingsExW(PCWSTR::null(), Some(&d), HWND::default(), if garder { CDS_UPDATEREGISTRY } else { CDS_TYPE(0) }, None) == DISP_CHANGE_SUCCESSFUL }
}
pub fn annuler() { unsafe { ChangeDisplaySettingsExW(PCWSTR::null(), None, HWND::default(), CDS_TYPE(0), None); } }
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tri() {
        let m = |l, h, hz| Mode { l, h, hz };
        assert_eq!(trier(vec![m(1280, 720, 60), m(1920, 1080, 60), m(640, 480, 60), m(1920, 1080, 144)]), [m(1920, 1080, 144), m(1280, 720, 60)]);
    }
}
