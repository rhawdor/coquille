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
  public static uint Devant() { uint p = 0; GetWindowThreadProcessId(GetForegroundWindow(), out p); return p; }
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  public static bool Visible(string c) { return IsWindowVisible(FindWindow(c, null)); }
  public static uint Proprio(string c) { uint p = 0; GetWindowThreadProcessId(FindWindow(c, null), out p); return p; }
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
# Dock : Applications, Fichiers, Bloc-notes (epingle), Terminal, Corbeille. Le Bloc-notes est donc au centre.
$ecran = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
[void][W]::SetCursorPos($ecran.Width / 2 - 30, $ecran.Height - 40); Start-Sleep -Milliseconds 300
[void][W]::SetCursorPos($ecran.Width / 2, $ecran.Height - 40); Start-Sleep 1; Image '2a-dock'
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
[void][W]::SetCursorPos(25, 14); [W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep 1; Image '3c-menu'
[System.Windows.Forms.SendKeys]::SendWait('{ESC}'); Start-Sleep 1

$avant = @(Get-Process coquille).Count
[W]::Touches(0x5B, 0x45)
Verifier 'Win+E ouvre les fichiers' (Attendre 6 { @(Get-Process coquille).Count -gt $avant })
Start-Process explorer.exe 'shell:RecycleBinFolder'; Start-Sleep 5; Image '4-corbeille'
Verifier 'la corbeille ne reprend pas la barre' ((Barre) -eq 'coquille')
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
