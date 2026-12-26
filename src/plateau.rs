//! Zone systeme : les programmes parlent a la fenetre « Shell_TrayWnd » par WM_COPYDATA.
//! Le format n'est pas documente ; les poignees y tiennent sur 32 bits, meme en 64 bits.
use crate::commun::etroit;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const SIGNATURE: u32 = 0x3475_3423;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Icone { pub fenetre: isize, pub id: u32, guid: [u8; 16], pub rappel: u32, pub image: isize, pub bulle: String, pub cachee: bool, pub version: u32 }
#[derive(Debug, PartialEq)]
pub struct Avis { pub titre: String, pub texte: String }
#[derive(Default)]
pub struct Plateau { pub icones: Vec<Icone>, clic: Option<(isize, u32, std::time::Instant)> }

fn u32_a(d: &[u8], i: usize) -> u32 { d.get(i..i + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap())) }
fn texte_a(d: &[u8], i: usize, n: usize) -> String {
    let t: Vec<u16> = d.get(i..(i + n * 2).min(d.len())).unwrap_or(&[]).chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    etroit(&t)
}

impl Plateau {
    /// Traite un message Shell_NotifyIcon. Rend (accepte, avis a montrer).
    pub fn recevoir(&mut self, d: &[u8]) -> (bool, Option<Avis>) {
        if d.len() < 32 || u32_a(d, 0) != SIGNATURE { return (false, None); }
        let (ordre, n) = (u32_a(d, 4), &d[8..]);
        // Les anciens programmes envoient une structure plus courte : cbSize dit ce qui est valable.
        let n = &n[..n.len().min((u32_a(n, 0) as usize).max(24))];
        // Les poignees sont etendues avec leur signe, comme le fait Windows entre 32 et 64 bits.
        let (fen, id, f) = (u32_a(n, 4) as i32 as isize, u32_a(n, 8), u32_a(n, 12));
        let mut guid = [0u8; 16];
        if f & 0x20 != 0 { if let Some(g) = n.get(936..952) { guid.copy_from_slice(g); } }
        let trouve = self.icones.iter().position(|i| if guid != [0; 16] { i.guid == guid } else { i.fenetre == fen && i.id == id });
        match ordre {
            2 => { if let Some(p) = trouve { liberer(self.icones.remove(p).image); } (trouve.is_some(), None) }
            4 => { if let Some(p) = trouve { self.icones[p].version = u32_a(n, 800); } (trouve.is_some(), None) }
            0 | 1 => {
                let p = match (ordre, trouve) {
                    (0, Some(_)) | (1, None) => return (false, None),
                    (0, None) => { self.icones.push(Icone { fenetre: fen, id, guid, ..Default::default() }); self.icones.len() - 1 }
                    (_, Some(p)) => p,
                    _ => return (false, None),
                };
                let i = &mut self.icones[p];
                if f & 1 != 0 { i.rappel = u32_a(n, 16); }
                if f & 2 != 0 {
                    // Une copie : le programme peut detruire la sienne juste apres.
                    let copie = unsafe { CopyIcon(HICON(u32_a(n, 20) as i32 as isize as *mut _)) }.map_or(0, |c| c.0 as isize);
                    liberer(std::mem::replace(&mut i.image, copie));
                }
                if f & 4 != 0 { i.bulle = texte_a(n, 24, 128); }
                if f & 8 != 0 && u32_a(n, 284) & 1 != 0 { i.cachee = u32_a(n, 280) & 1 != 0; }
                let avis = (f & 0x10 != 0).then(|| Avis { titre: texte_a(n, 804, 64), texte: texte_a(n, 288, 256) }).filter(|a| !a.texte.is_empty() || !a.titre.is_empty());
                (true, avis)
            }
            3 => (true, None),
            _ => (false, None),
        }
    }
    /// Oublie les icones des programmes fermes sans prevenir.
    pub fn nettoyer(&mut self) -> bool {
        let n = self.icones.len();
        self.icones.retain(|i| { let v = unsafe { IsWindow(HWND(i.fenetre as *mut _)).as_bool() }; if !v { liberer(i.image); } v });
        n != self.icones.len()
    }
    pub fn visibles(&self) -> impl Iterator<Item = (usize, &Icone)> { self.icones.iter().enumerate().filter(|(_, i)| !i.cachee && i.image != 0) }

    /// Transmet un clic au programme. `m` est WM_LBUTTONUP ou WM_RBUTTONUP.
    pub fn cliquer(&mut self, n: usize, m: u32, p: POINT) {
        let Some(i) = self.icones.get(n) else { return };
        let (h, bas) = (HWND(i.fenetre as *mut _), m - 1);
        let envoi = |e: u32| unsafe {
            let (w, l) = if i.version >= 4 { (((p.y as u16 as usize) << 16) | p.x as u16 as usize, (e as usize & 0xffff) | ((i.id as usize & 0xffff) << 16)) } else { (i.id as usize, e as usize) };
            let _ = SendNotifyMessageW(h, i.rappel, WPARAM(w), LPARAM(l as isize));
        };
        unsafe {
            // Sans cette permission, le menu du programme s'ouvre derriere ou reste colle a l'ecran.
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
            let double = m == WM_LBUTTONUP && self.clic.is_some_and(|(f, id, t)| f == i.fenetre && id == i.id && t.elapsed().as_millis() < GetDoubleClickTime() as u128);
            envoi(if double { WM_LBUTTONDBLCLK } else { bas });
            envoi(m);
            if i.version >= 3 {
                if m == WM_RBUTTONUP { envoi(WM_CONTEXTMENU); } else if !double { envoi(WM_USER); }
            }
            self.clic = (m == WM_LBUTTONUP && !double).then(|| (i.fenetre, i.id, std::time::Instant::now()));
        }
    }
}
fn liberer(i: isize) { if i != 0 { unsafe { let _ = DestroyIcon(HICON(i as *mut _)); } } }

#[cfg(test)]
mod tests {
    use super::*;
    fn paquet(ordre: u32, drapeaux: u32, bulle: &str, info: &str) -> Vec<u8> {
        let mut d = vec![0u8; 8 + 956];
        let mut met = |i: usize, v: u32| d[i..i + 4].copy_from_slice(&v.to_le_bytes());
        met(0, SIGNATURE); met(4, ordre); met(8, 956); met(12, 0x1234); met(16, 7); met(20, drapeaux); met(24, 0x8001);
        for (o, t) in [(32, bulle), (8 + 288, info)] { for (k, c) in t.encode_utf16().enumerate() { d[o + k * 2..o + k * 2 + 2].copy_from_slice(&c.to_le_bytes()); } }
        d
    }
    #[test]
    fn vie_d_une_icone() {
        let mut p = Plateau::default();
        assert!(!p.recevoir(&paquet(1, 4, "x", "")).0, "modifier avant d'ajouter");
        assert!(p.recevoir(&paquet(0, 5, "Été", "")).0);
        assert_eq!((p.icones[0].bulle.as_str(), p.icones[0].rappel, p.icones[0].id), ("Été", 0x8001, 7));
        assert_eq!(p.recevoir(&paquet(1, 0x10, "", "Fini")).1.unwrap().texte, "Fini");
        assert_eq!(p.icones[0].bulle, "Été");
        assert!(p.recevoir(&paquet(2, 0, "", "")).0 && p.icones.is_empty());
        assert!(!p.recevoir(&[0; 40]).0 && !p.recevoir(&[1]).0);
    }
}
