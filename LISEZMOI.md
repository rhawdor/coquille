# Coquille

Remplace l'interface de Windows 10 et 11 (`explorer.exe`) : bureau, barre des tâches, zone système, menu, notifications classiques et gestionnaire de fichiers. Un seul programme de moins de 1 Mo, en Rust et Win32, sans navigateur embarqué ni publicité.

## Utiliser
Double-cliquer sur `coquille.exe` : **Essayer** (rien n'est installé), **Installer** (compte courant, à la prochaine connexion) ou **Désinstaller**.

**Secours : `Ctrl + Alt + Maj + E`** rend l'interface de Windows, même si Coquille est figée. Après trois plantages en une minute, c'est automatique. Si l'écran reste vide : `Ctrl + Maj + Échap`, puis exécuter `coquille.exe --desinstaller` et `explorer.exe`.

| Touche | Effet |
|---|---|
| Win, Win+S | Menu : applis, calculs, commandes |
| Win+E / Win+R / Win+D | Fichiers / Exécuter / Bureau |
| Win+flèches / Win+1…9 | Ranger la fenêtre / activer la n-ième |
| Fichiers : taper | Filtrer ; Échap enlève le filtre |
| Fichiers : Ctrl+T, W, L, H | Onglet, fermer, chemin, fichiers cachés |

## Compiler
`cargo build --release` sous Windows. Depuis Linux : `--target x86_64-pc-windows-gnu` avec `gcc-mingw-w64-x86-64`.

`cargo test` lance les essais unitaires. `outils/essai_reel.ps1` remplace vraiment l'interface : à réserver à une machine jetable (c'est ce que fait l'intégration continue).

## Organisation
`session.rs` gardien et raccourcis · `barre.rs` barre · `plateau.rs` zone système · `menu.rs` menu · `bureau.rs` bureau · `fichiers.rs` fichiers · `coque.rs` fonctions du Shell Windows · `systeme.rs` démarrage, son, alimentation, installation · `wifi.rs` Wi-Fi.
