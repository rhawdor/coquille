//! Choix du reseau Wi-Fi : le panneau de Windows disparait avec explorer.exe.
use crate::commun::*;
use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::WiFi::*;

pub struct Reseau { pub nom: String, pub force: u32, pub protege: bool, pub connecte: bool, profil: String, carte: windows::core::GUID }

struct Client(HANDLE);
impl Client {
    fn ouvrir() -> Option<Client> {
        let (mut v, mut h) = (0u32, HANDLE::default());
        (unsafe { WlanOpenHandle(2, None, &mut v, &mut h) } == 0).then_some(Client(h))
    }
}
impl Drop for Client { fn drop(&mut self) { unsafe { WlanCloseHandle(self.0, None); } } }

/// Y a-t-il une carte Wi-Fi ?
pub fn presente() -> bool {
    let Some(c) = Client::ouvrir() else { return false };
    let mut l = std::ptr::null_mut();
    unsafe { let r = WlanEnumInterfaces(c.0, None, &mut l) == 0 && !l.is_null() && (*l).dwNumberOfItems > 0; if !l.is_null() { WlanFreeMemory(l as _); } r }
}
pub fn reseaux() -> Vec<Reseau> {
    if crate::systeme::demo() { return [("Maison", 88, true, true), ("Freebox-4521", 61, true, false), ("Gare gratuit", 34, false, false)].map(|(n, force, protege, connecte)| Reseau { nom: n.into(), force, protege, connecte, profil: String::new(), carte: Default::default() }).into(); }
    let mut r: Vec<Reseau> = vec![];
    let Some(c) = Client::ouvrir() else { return r };
    unsafe {
        let mut cartes = std::ptr::null_mut();
        if WlanEnumInterfaces(c.0, None, &mut cartes) != 0 || cartes.is_null() { return r; }
        for i in 0..(*cartes).dwNumberOfItems as usize {
            let g = (*(*cartes).InterfaceInfo.as_ptr().add(i)).InterfaceGuid;
            let mut l = std::ptr::null_mut();
            if WlanGetAvailableNetworkList(c.0, &g, 0, None, &mut l) != 0 || l.is_null() { continue; }
            for j in 0..(*l).dwNumberOfItems as usize {
                let n = &*(*l).Network.as_ptr().add(j);
                let ssid = String::from_utf8_lossy(&n.dot11Ssid.ucSSID[..(n.dot11Ssid.uSSIDLength as usize).min(32)]).into_owned();
                if ssid.is_empty() { continue; }
                let profil = etroit(&n.strProfileName);
                let nouveau = Reseau { nom: ssid, force: n.wlanSignalQuality, protege: n.bSecurityEnabled.as_bool(), connecte: n.dwFlags & 1 != 0, profil, carte: g };
                // Windows liste deux fois un reseau connu : on garde l'entree qui a un profil.
                match r.iter_mut().find(|x| x.nom == nouveau.nom) {
                    Some(x) => if x.profil.is_empty() && !nouveau.profil.is_empty() { *x = nouveau },
                    None => r.push(nouveau),
                }
            }
            WlanFreeMemory(l as _);
        }
        WlanFreeMemory(cartes as _);
    }
    r.sort_by_key(|x| (!x.connecte, std::cmp::Reverse(x.force)));
    r
}
fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
pub fn profil_xml(nom: &str, cle: Option<&str>) -> String {
    let n = xml(nom);
    let securite = match cle {
        Some(c) => format!("<authEncryption><authentication>WPA2PSK</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", xml(c)),
        None => "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".into(),
    };
    format!("<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{n}</name><SSIDConfig><SSID><name>{n}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security>{securite}</security></MSM></WLANProfile>")
}
pub fn connecter(r: &Reseau, h: HWND) {
    let Some(c) = Client::ouvrir() else { return };
    let mut profil = r.profil.clone();
    unsafe {
        if profil.is_empty() {
            let cle = if r.protege { match crate::saisie::demander(&format!("Mot de passe de « {} »", r.nom), true) { Some(k) if !k.is_empty() => Some(k), _ => return } } else { None };
            let x = large(profil_xml(&r.nom, cle.as_deref()));
            let mut raison = 0u32;
            if WlanSetProfile(c.0, &r.carte, 0, ptr(&x), PCWSTR::null(), true, None, &mut raison) != 0 {
                message(h, "Windows a refusé ce mot de passe ou ce type de réseau. Les réseaux d’entreprise se règlent dans le Panneau de configuration.", windows::Win32::UI::WindowsAndMessaging::MB_ICONWARNING);
                return;
            }
            profil = r.nom.clone();
        }
        let p = large(&profil);
        let k = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: ptr(&p), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        WlanConnect(c.0, &r.carte, &k, None);
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn caracteres_du_mot_de_passe() {
        let x = super::profil_xml("Chez <moi> & toi", Some("a\"b&c"));
        assert!(x.contains("<name>Chez &lt;moi&gt; &amp; toi</name>") && x.contains("<keyMaterial>a&quot;b&amp;c</keyMaterial>"));
    }
}
