# Coquille

Remplace l'interface de Windows 10 et 11 (`explorer.exe`) : bureau, Dock (heure, centre de contrôle et programmes en arrière-plan compris), réglages, recherche, notifications classiques et gestionnaire de fichiers. L'organisation de l'écran est inspirée de macOS ; les dessins sont originaux. Un seul programme de moins de 1 Mo, en Rust et Win32, sans navigateur embarqué ni publicité.

## Utiliser
Double-cliquer sur `coquille.exe` : **Essayer** (rien n'est installé), **Installer** (compte courant, à la prochaine connexion) ou **Désinstaller**.

**Secours : `Ctrl + Alt + Maj + E`** rend l'interface de Windows, même si Coquille est figée. Après trois plantages en une minute, c'est automatique. Si l'écran reste vide : `Ctrl + Maj + Échap`, puis exécuter `coquille.exe --desinstaller` et `explorer.exe`.

| Touche | Effet |
|---|---|
| Win+A | Centre de contrôle : réseau, son, luminosité, mode sombre, arrêt |
| Win+I | Réglages |
| Win, Win+S | Recherche : applis, calculs, commandes |
| Win+Tab | Toutes les fenêtres en miniature ; clic, ou flèches puis Entrée |
| Win+E / Win+R / Win+D | Fichiers / Exécuter / Bureau |
| Win+flèches / Win+1…9 | Ranger la fenêtre / activer la n-ième icône du Dock |
| Clic droit dans le Dock | Garder ou retirer un programme, choisir une fenêtre |
| Fichiers : Ctrl+1 / Ctrl+2 | Grandes icônes / liste |
| Fichiers : taper | Filtrer ; Échap enlève le filtre |
| Fichiers : Ctrl+T, W, L, H | Onglet, fermer, chemin, fichiers cachés |

## L'Explorateur
Coquille n'ouvre jamais `explorer.exe`, sauf pour rendre l'interface de Windows quand on la redemande. Si un autre programme l'ouvre, sa fenêtre est rendue invisible, fermée, et le même dossier s'affiche dans Coquille. Limite : une fenêtre de l'Explorateur lancée en administrateur ne peut pas être détournée.

## Compiler
`cargo build --release` sous Windows. Depuis Linux : `--target x86_64-pc-windows-gnu` avec `gcc-mingw-w64-x86-64`.

`cargo test` lance les essais unitaires. `outils/essai_reel.ps1` remplace vraiment l'interface : à réserver à une machine jetable (c'est ce que fait l'intégration continue).

## Organisation
`session.rs` gardien et raccourcis · `barre.rs` suivi des fenêtres et icônes reçues · `detour.rs` détournement de l'Explorateur · `centre.rs` centre de contrôle · `reglages.rs` réglages · `grille.rs` grille des applis · `poches.rs` programmes en arrière-plan · `dock.rs` Dock · `apercu.rs` vue des fenêtres · `lisse.rs` dessin transparent · `plateau.rs` zone système · `menu.rs` recherche · `bureau.rs` bureau · `fichiers.rs` fichiers · `coque.rs` fonctions du Shell Windows · `systeme.rs` démarrage, son, alimentation, installation · `wifi.rs` Wi-Fi.

## Licence
[MIT](LICENSE).
