# Remplace pour de vrai l'interface d'un Windows jetable (integration continue), puis verifie le retour.
param([string]$Exe)
$ErrorActionPreference = 'Continue'
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force images | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public class W {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static uint Devant() { uint p = 0; GetWindowThreadProcessId(GetForegroundWindow(), out p); return p; }
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  // PowerShell change $null en texte vide, qui ne trouve que les fenetres sans titre : ici, null reste null.
  public static IntPtr Fen(string c) { return FindWindow(c, null); }
  public static int Explorateurs() { int n = 0; IntPtr h = IntPtr.Zero; while ((h = FindWindowEx(IntPtr.Zero, h, "CabinetWClass", null)) != IntPtr.Zero) n++; return n; }
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
  public static bool Visible(string c) { return IsWindowVisible(FindWindow(c, null)); }
  public static uint Proprio(string c) { uint p = 0; GetWindowThreadProcessId(FindWindow(c, null), out p); return p; }
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr GetProp(IntPtr h, string n);
  [DllImport("shell32.dll", CharSet=CharSet.Unicode)] static extern int SHParseDisplayName(string n, IntPtr b, out IntPtr p, uint a, out uint r);
  [DllImport("shell32.dll")] static extern int SHOpenFolderAndSelectItems(IntPtr p, uint n, IntPtr[] l, uint f);
  public static int Montrer(string c) { IntPtr p; uint r; int e = SHParseDisplayName(c, IntPtr.Zero, out p, 0, out r); return e != 0 ? e : SHOpenFolderAndSelectItems(p, 0, null, 0); }
  public static void Touches(params byte[] k) { foreach (var x in k) keybd_event(x,0,0,UIntPtr.Zero); Array.Reverse(k); foreach (var x in k) keybd_event(x,0,2,UIntPtr.Zero); }
}
'@
$script:rates = 0
function Verifier($nom, $ok) { if ($ok) { Write-Host "OK    $nom" } else { Write-Host "RATE  $nom"; $script:rates++ } }
function Image($n) {
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  try { [System.Drawing.Graphics]::FromImage($i).CopyFromScreen(0, 0, 0, 0, $i.Size); $i.Save("$PWD/images/$n.png") } catch { Write-Host "image $n : $_" }
}
function Attendre($s, $test) { for ($i = 0; $i -lt $s * 4; $i++) { if (& $test) { return $true }; Start-Sleep -Milliseconds 250 }; return $false }
function Barre { $p = [W]::Proprio('Shell_TrayWnd'); if ($p) { (Get-Process -Id $p -ErrorAction SilentlyContinue).ProcessName } }

(Get-CimInstance Win32_OperatingSystem).Caption
if ((Barre) -ne 'explorer') { Start-Process explorer.exe; [void](Attendre 20 { (Barre) -eq 'explorer' }) }
Write-Host "Barre au depart : $(Barre)"; Image '0-avant'
Get-Process explorer -ErrorAction SilentlyContinue | ForEach-Object { "explorer : {0:N1} Mo prives" -f ($_.PrivateMemorySize64 / 1MB) }

$bn = Start-Process notepad -PassThru; Start-Sleep 2
$chemin = (Get-Process notepad | Select-Object -First 1).Path; Get-Process notepad | Stop-Process -Force
New-Item 'HKCU:\Software\Coquille' -Force | Out-Null; Set-ItemProperty 'HKCU:\Software\Coquille' Dock $chemin
$env:COQUILLE_ESSAI = '1'
Start-Process $Exe -ArgumentList '--garde', '--essai'
Verifier 'Coquille prend la barre' (Attendre 20 { (Barre) -eq 'coquille' })
Verifier 'Coquille tient le bureau' (Attendre 5 { $p = [W]::Proprio('Progman'); $p -and (Get-Process -Id $p).ProcessName -eq 'coquille' })
Verifier 'explorer est parti' (-not (Get-Process explorer -ErrorAction SilentlyContinue))
Start-Sleep 3; Image '1-bureau'

$n = New-Object System.Windows.Forms.NotifyIcon
$n.Icon = [System.Drawing.SystemIcons]::Shield; $n.Text = 'Essai de plateau'; $n.Visible = $true
$n.ShowBalloonTip(5000, 'Bonjour', 'Une notification classique, avec des accents : été.', 'Info')
Start-Process notepad; Start-Sleep 3; Start-Process $Exe -ArgumentList '--fichiers', 'C:\Windows'
Start-Sleep 4; Image '2-fenetres'
# Dock : Applications, Fichiers, Bloc-notes (epingle), Terminal, Corbeille. Le Bloc-notes est donc au milieu des icones.
$milieu = [int][W]::GetProp([W]::Fen('CoquilleDock'), 'CoquilleMilieu')
function Cliquer($x, $y) { [void][W]::SetCursorPos($x - 3, $y); Start-Sleep -Milliseconds 200; [void][W]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 700; [W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep 1 }
$ecran = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
[void][W]::SetCursorPos($milieu - 30, $ecran.Height - 40); Start-Sleep -Milliseconds 300
[void][W]::SetCursorPos($milieu, $ecran.Height - 40); Start-Sleep 1; Image '2a-dock'
[W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep 1
[void][W]::SetCursorPos($ecran.Width / 2, 300); Start-Sleep 1; Image '2b-clic'
Write-Host "Devant : $((Get-Process -Id ([W]::Devant())).ProcessName)"
Verifier 'un clic dans le Dock active la fenetre' ((Get-Process -Id ([W]::Devant())).ProcessName -match 'notepad')
[W]::Touches(0x5B, 0x09); Start-Sleep 2; Image '2c-apercu'
Verifier 'Win+Tab montre toutes les fenetres' ([W]::Visible('CoquilleApercu'))
$devant = [W]::GetForegroundWindow()
[W]::Touches(0x27); Start-Sleep -Milliseconds 300; [W]::Touches(0x0D); Start-Sleep 1; Image '2d-choix'
Write-Host "Devant apres le choix : $((Get-Process -Id ([W]::Devant())).ProcessName)"
Verifier 'choisir une miniature active une autre fenetre' (-not [W]::Visible('CoquilleApercu') -and [W]::GetForegroundWindow() -ne $devant -and (Get-Process -Id ([W]::Devant())).ProcessName -notmatch 'notepad')
[W]::Touches(0x5B, 0x09); Start-Sleep 1; [W]::Touches(0x1B); Start-Sleep 1
Verifier 'Echap referme la vue' (-not [W]::Visible('CoquilleApercu'))
[W]::Touches(0x5B); Start-Sleep 2; Image '3-menu'
[System.Windows.Forms.SendKeys]::SendWait('power'); Start-Sleep 1; Image '3b-recherche'
[System.Windows.Forms.SendKeys]::SendWait('{ESC}'); Start-Sleep 1
[W]::Touches(0x5B, 0x41); Start-Sleep 1; Image '3c-centre'
Verifier 'Win+A ouvre le centre de controle' ([W]::Visible('CoquilleCentre'))
[System.Windows.Forms.SendKeys]::SendWait('{ESC}'); Start-Sleep 1
function Memoire($quand) { $q = [W]::Proprio('CoquilleDock'); "session : {0:N1} Mo prives, $quand" -f ((Get-Process -Id $q).PrivateMemorySize64 / 1MB) }
Memoire 'avant la grille'
Cliquer ($milieu - 112) ($ecran.Height - 40); Start-Sleep 2; Image '3d-applis'
Verifier 'le Dock ouvre la grille des applis' ([W]::Visible('CoquilleGrille'))
[System.Windows.Forms.SendKeys]::SendWait('note'); Start-Sleep 1; Image '3e-applis-recherche'
[System.Windows.Forms.SendKeys]::SendWait('{ESC}'); Start-Sleep -Milliseconds 400; [System.Windows.Forms.SendKeys]::SendWait('{ESC}'); Start-Sleep 1
Verifier 'Echap referme la grille' (-not [W]::Visible('CoquilleGrille'))
Memoire 'apres la grille'
Start-Process $Exe -ArgumentList '--reglages', 'programmes'; Start-Sleep 3; Memoire 'un peu plus tard'; Image '3f-reglages'
Start-Process $Exe -ArgumentList '--reglages', 'reseau'; Start-Sleep 2; Image '3g-reseau'

$avant = @(Get-Process coquille).Count
[W]::Touches(0x5B, 0x45)
Verifier 'Win+E ouvre les fichiers' (Attendre 6 { @(Get-Process coquille).Count -gt $avant })
# Personne ne doit voir l'Explorateur : chaque demande doit finir dans une fenetre de Coquille.
function Fermer($c) { foreach ($i in 1..12) { $h = [W]::Fen($c); if ($h -eq [IntPtr]::Zero) { return }; [void][W]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep -Milliseconds 200 } }
function Detour($nom, $classe, $titre, $action) {
  Fermer 'CoquilleFichiers'; Fermer 'CoquilleReglages'
  if ([W]::Fen('CoquilleFichiers') -ne [IntPtr]::Zero) { Write-Host '  des fenetres de fichiers sont restees ouvertes' }
  & $action
  $vu = Attendre 12 { [W]::FindWindow($classe, $titre) -ne [IntPtr]::Zero }
  $parti = Attendre 8 { [W]::Explorateurs() -eq 0 }
  if (-not ($vu -and $parti)) { Write-Host "  notre fenetre : $vu, Explorateur ferme : $parti"; Get-CimInstance Win32_Process -Filter "Name='explorer.exe' or Name='coquille.exe'" | ForEach-Object { "    " + $_.CommandLine } | Write-Host }
  Verifier "detour : $nom" ($vu -and $parti)
}
'x' | Set-Content "$env:TEMP\jete.txt"
Add-Type -AssemblyName Microsoft.VisualBasic
[Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile("$env:TEMP\jete.txt", 'OnlyErrorDialogs', 'SendToRecycleBin')
Detour 'corbeille' 'CoquilleFichiers' 'Corbeille' { Start-Process explorer.exe 'shell:RecycleBinFolder' }
Start-Sleep 1; Image '4-corbeille'
Detour 'dossier' 'CoquilleFichiers' 'System32' { Start-Process explorer.exe 'C:\Windows\System32' }
Detour 'fichier a montrer' 'CoquilleFichiers' 'Windows' { Start-Process explorer.exe '/select,C:\Windows\win.ini' }
Start-Sleep 1; Image '4b-choisi'
$choix = { [int][W]::GetProp([W]::Fen('CoquilleFichiers'), 'CoquilleChoix') -eq 1 }
Verifier 'le fichier a montrer est choisi' (Attendre 4 $choix)
Detour 'montrer dans le dossier, depuis une appli' 'CoquilleFichiers' 'Windows' { Write-Host "  code $([W]::Montrer('C:\Windows\win.ini'))" }
Verifier 'et choisi aussi depuis une appli' (Attendre 4 $choix)
Detour 'ouverture d''un dossier, depuis une appli' 'CoquilleFichiers' 'Fonts' { Start-Process 'C:\Windows\Fonts' }
Cliquer ($milieu - 56) ($ecran.Height - 40); [System.Windows.Forms.SendKeys]::SendWait('^1'); Start-Sleep 3; Image '4c-icones'; [System.Windows.Forms.SendKeys]::SendWait('^2')
Write-Host 'journal du detournement :'; Get-Content "$env:TEMP\coquille-detour.txt" -ErrorAction SilentlyContinue | ForEach-Object { "  > $_" } | Write-Host
Detour 'panneau de configuration' 'CoquilleReglages' 'Réglages' { Start-Process control.exe }
Detour 'programmes installes' 'CoquilleReglages' 'Réglages' { Start-Process appwiz.cpl }
Verifier 'la barre reste a Coquille' ((Barre) -eq 'coquille')
Start-Process 'ms-settings:' -ErrorAction SilentlyContinue; Start-Sleep 5; Image '5-parametres'
Write-Host "Parametres ouverts : $([bool](Get-Process SystemSettings -ErrorAction SilentlyContinue))"

$s = Get-CimInstance Win32_Process -Filter "Name='coquille.exe'" | Where-Object CommandLine -Match '--session'
$p = Get-Process -Id $s.ProcessId; $c = $p.TotalProcessorTime; Start-Sleep 10; $p.Refresh()
"session : {0:N1} Mo prives, {1:N0} ms de processeur en 10 s" -f ($p.PrivateMemorySize64 / 1MB), ($p.TotalProcessorTime - $c).TotalMilliseconds

Stop-Process -Id $s.ProcessId -Force
Verifier 'relance apres un plantage' (Attendre 10 { $q = [W]::Proprio('Shell_TrayWnd'); $q -and $q -ne $s.ProcessId -and (Barre) -eq 'coquille' })
Start-Sleep 1; [W]::Touches(0x11, 0x12, 0x10, 0x45)
Verifier 'le raccourci de secours rend Windows' (Attendre 25 { (Barre) -eq 'explorer' })
Start-Sleep 3; Image '6-retour'
$n.Dispose(); Get-Process coquille, notepad -ErrorAction SilentlyContinue | Stop-Process -Force

$wl = 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon'
Start-Process $Exe '--installer' -Wait
Verifier 'installation' ((Get-ItemProperty $wl).Shell -match 'coquille.exe" --garde' -and (Test-Path "$env:LOCALAPPDATA\Programs\Coquille\coquille.exe"))
Start-Process 'C:\Users'
Verifier 'les dossiers s''ouvrent avec Coquille' (Attendre 6 { Get-Process coquille -ErrorAction SilentlyContinue })
Get-Process coquille -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Process $Exe '--desinstaller' -Wait
Verifier 'desinstallation' (-not (Get-ItemProperty $wl).Shell -and -not (Test-Path 'HKCU:\Software\Classes\Directory\shell\coquille'))
exit $script:rates
