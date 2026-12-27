# Progreso e insignias que los programas ponen en su botón de la barra (ITaskbarList3): con
# programas de 64 y 32 bits y de menos y más privilegio, encima de Explorer y como shell.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')

$source = @"
using System; using System.Drawing; using System.Diagnostics; using System.Runtime.InteropServices; using System.Windows.Forms;
[ComImport, Guid("ea1afb91-9e28-4b86-90e9-9e9f8a5eefaf"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface ITaskbarList3 {
    [PreserveSig] int HrInit(); [PreserveSig] int AddTab(IntPtr h); [PreserveSig] int DeleteTab(IntPtr h); [PreserveSig] int ActivateTab(IntPtr h); [PreserveSig] int SetActiveAlt(IntPtr h);
    [PreserveSig] int MarkFullscreenWindow(IntPtr h, bool full);
    [PreserveSig] int SetProgressValue(IntPtr h, ulong done, ulong total); [PreserveSig] int SetProgressState(IntPtr h, int state);
    [PreserveSig] int RegisterTab(IntPtr t, IntPtr h); [PreserveSig] int UnregisterTab(IntPtr t); [PreserveSig] int SetTabOrder(IntPtr t, IntPtr b); [PreserveSig] int SetTabActive(IntPtr t, IntPtr h, uint r);
    [PreserveSig] int ThumbBarAddButtons(IntPtr h, uint n, IntPtr b); [PreserveSig] int ThumbBarUpdateButtons(IntPtr h, uint n, IntPtr b); [PreserveSig] int ThumbBarSetImageList(IntPtr h, IntPtr l);
    [PreserveSig] int SetOverlayIcon(IntPtr h, IntPtr icon, [MarshalAs(UnmanagedType.LPWStr)] string text);
}
class App : Form {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int RegisterWindowMessageW(string n);
    [DllImport("user32.dll")] static extern bool DestroyIcon(IntPtr h);
    static int created = RegisterWindowMessageW("TaskbarButtonCreated");
    int buttons; bool auto; ITaskbarList3 bar;
    static ITaskbarList3 Make() { var b = (ITaskbarList3)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("56FDF344-FD6D-11d0-958A-006097C9A090"))); b.HrInit(); return b; }
    int Overlay(Color color, string text) {
        // El icono se destruye en cuanto vuelve la llamada, como permite Windows.
        using (var bmp = new Bitmap(32, 32)) { using (var g = Graphics.FromImage(bmp)) { g.Clear(Color.Transparent); g.FillEllipse(new SolidBrush(color), 1, 1, 29, 29); }
            IntPtr icon = bmp.GetHicon(); int r = bar.SetOverlayIcon(Handle, icon, text); DestroyIcon(icon); return r; }
    }
    protected override void WndProc(ref Message m) {
        if (m.Msg == created) { buttons++; if (auto) { bar.SetProgressState(Handle, 2); bar.SetProgressValue(Handle, 77, 100); } }
        if (m.Msg == 0x8001) { int a = (int)m.LParam; int r = -1; try { switch ((int)m.WParam) {
            case 0: r = buttons; break;
            case 1: r = bar.SetProgressValue(Handle, (ulong)a, 100); break;
            case 2: r = bar.SetProgressState(Handle, a); break;
            case 3: r = Overlay(a == 1 ? Color.Lime : Color.Red, "Mensajes sin leer"); break;
            case 4: r = bar.SetOverlayIcon(Handle, IntPtr.Zero, null); break;
            case 5: var w = Stopwatch.StartNew(); for (int i = 1; i <= a; i++) bar.SetProgressValue(Handle, (ulong)i, (ulong)a * 2); r = (int)w.ElapsedMilliseconds; break;
            case 6: for (int i = 0; i < a; i++) r = Overlay(Color.Red, "Mensaje " + i); break;
            case 7: bar = Make(); r = 0; break;
            case 8: r = bar.SetProgressValue(Handle, 3000000000UL, 4000000000UL); break;
        } } catch (Exception e) { r = Marshal.GetHRForException(e); } m.Result = (IntPtr)r; return; }
        base.WndProc(ref m);
    }
    [STAThread] static void Main(string[] a) { Application.EnableVisualStyles(); var f = new App { Text = a[0], auto = a.Length > 3, Left = int.Parse(a[1]), Top = int.Parse(a[2]), Width = 420, Height = 200, StartPosition = FormStartPosition.Manual }; f.bar = Make();
        f.Controls.Add(new Label { Text = a[0] + " (" + IntPtr.Size * 8 + " bits)", Dock = DockStyle.Fill }); Application.Run(f); }
}
"@
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class P {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string t);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h, uint m, IntPtr w, IntPtr l, uint f, uint t, out IntPtr r);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr GetPropW(IntPtr h, string n);
    [DllImport("user32.dll")] static extern bool IsWindow(IntPtr h);
    public static int Do(string title, int what, int arg) { IntPtr r; IntPtr h = FindWindowW(null, title); if (h == IntPtr.Zero) return -99; if (SendMessageTimeoutW(h, 0x8001, (IntPtr)what, (IntPtr)arg, 0, 30000, out r) == IntPtr.Zero) return -98; return (int)(long)r; }
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint a, bool i, int pid);
    [DllImport("advapi32.dll")] static extern bool OpenProcessToken(IntPtr p, uint a, out IntPtr t);
    [DllImport("advapi32.dll")] static extern bool GetTokenInformation(IntPtr t, int c, IntPtr b, int n, out int used);
    [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthority(IntPtr sid, int n);
    // 0x1000 bajo, 0x2000 medio, 0x3000 alto.
    public static string Level(int pid) { IntPtr t; int n; if (!OpenProcessToken(OpenProcess(0x1000, false, pid), 8, out t)) return "?"; IntPtr b = Marshal.AllocHGlobal(256); return GetTokenInformation(t, 25, b, 256, out n) ? "0x" + Marshal.ReadInt32(GetSidSubAuthority(Marshal.ReadIntPtr(b), 0)).ToString("x") : "?"; }
    public static string Band() { IntPtr t = FindWindowW("Shell_TrayWnd", null); IntPtr b = GetPropW(t, "TaskbandHWND"); return "bandeja " + t.ToString("x") + " → " + b.ToString("x") + (IsWindow(b) ? " (viva)" : " (muerta)"); }
}
"@
$app64 = BuildApp 'progreso64' $source @('/platform:x64')
$app32 = BuildApp 'progreso32' $source @('/platform:x86')
# Los de menos privilegio tienen que poder leer y escribir aquí.
& icacls.exe $Out /grant '*S-1-1-0:(OI)(CI)F' /T /Q | Out-Null
$own = @()
function App([string]$path, [string]$title, [int]$x, [string]$extra = '') {
    # Sin pasar por el shell: a un programa de nivel bajo le pondría delante un aviso de seguridad.
    $start = New-Object System.Diagnostics.ProcessStartInfo $path, "`"$title`" $x 700 $extra"; $start.UseShellExecute = $false
    $script:own += [System.Diagnostics.Process]::Start($start); [void](WaitFor { [T]::Seen($title) } 15); Start-Sleep -Milliseconds 400
}
function Mark([string]$title) { $h = [int64][T]::ByTitle($title); (State).shell.windows.marks | Where-Object { $_.hwnd -eq $h } }
function Show($m) { if ($m) { $m | Select-Object progress, badge | ConvertTo-Json -Compress -Depth 5 } else { 'nada' } }
# Lo que enseña la barra de Explorer: el progreso y el texto de la insignia salen en la ayuda de cada botón.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
function Buttons() {
    $tray = [System.Windows.Automation.AutomationElement]::FromHandle([T]::ByClass('Shell_TrayWnd'))
    @($tray.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object { $_.Current } | Where-Object { $_.Name -match '^progreso' } | ForEach-Object { "{0} [{1}]" -f ($_.Name -replace ' - .*'), $_.HelpText }) -join ' | '
}
# Hace algo en el programa y espera a que LightDesktop lo cuente.
function Step([string]$name, [string]$title, [int]$what, [int]$arg, [scriptblock]$want) {
    $hr = [P]::Do($title, $what, $arg); $script:m = $null
    $ok = WaitFor { $script:m = Mark $title; & $want $script:m } 4
    Check $name $ok ("0x{0:x} · {1}" -f $hr, (Show $script:m))
}
function Battery([string]$how, [string]$title) {
    Step "$how-valor" $title 1 42 { param($m) $m.progress.kind -eq 'normal' -and $m.progress.percent -eq 42 }
    Step "$how-pausa" $title 2 8 { param($m) $m.progress.kind -eq 'paused' -and $m.progress.percent -eq 42 }
    Step "$how-error" $title 2 4 { param($m) $m.progress.kind -eq 'error' -and $m.progress.percent -eq 42 }
    Step "$how-indeterminado" $title 2 1 { param($m) $m.progress.kind -eq 'busy' }
    Step "$how-insignia" $title 3 0 { param($m) $m.badge.size -eq 32 -and $m.badge.center -eq 'ff0000' -and $m.progress.kind -eq 'busy' }
    Step "$how-otra-insignia" $title 3 1 { param($m) $m.badge.center -eq '00ff00' }
    Step "$how-quitar-progreso" $title 2 0 { param($m) $m -and -not $m.progress -and $m.badge }
    Step "$how-quitar-insignia" $title 4 0 { param($m) -not $m }
    Step "$how-numeros-grandes" $title 8 0 { param($m) $m.progress.percent -eq 75 }
    Step "$how-cien" $title 1 100 { param($m) $m.progress.percent -eq 100 }
    [void][P]::Do($title, 2, 0)
}

# ---- Antes de LightDesktop: programas que ya hablaban con Explorer.
App $app64 'Progreso 64' 100; App $app32 'Progreso 32' 600
Dato 'Explorer solo' ([P]::Band())
Dato 'avisos de botón con Explorer solo' ([P]::Do('Progreso 64', 0, 0))
[void][P]::Do('Progreso 64', 1, 30); [void][P]::Do('Progreso 64', 3, 1); Start-Sleep -Seconds 1
# Cómo está la barra de Windows antes de que LightDesktop haga nada: si aquí no hay botones, no es cosa suya.
function Bar() {
    $h = [T]::ByClass('Shell_TrayWnd'); $e = Get-Process explorer -ErrorAction SilentlyContinue | Sort-Object StartTime | Select-Object -First 1
    $inside = try { [System.Windows.Automation.AutomationElement]::FromHandle($h).FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition).Count } catch { "$_" }
    $stuck = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StuckRects3' -ErrorAction SilentlyContinue).Settings
    [ordered]@{ a_la_vista = [T]::IsShown('Shell_TrayWnd'); elementos = $inside; guardado = "$($stuck[8])"; trabajo = "$([System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea)"; explorer = "$(@(Get-Process explorer -ErrorAction SilentlyContinue).Count), hace $([int]((Get-Date) - $e.StartTime).TotalSeconds) s" }
}
Dato 'barra de Windows, sin LightDesktop' (Bar); Shot '0-explorer-solo'
Dato 'botones de Explorer' (Buttons); [void][P]::Do('Progreso 64', 2, 0); [void][P]::Do('Progreso 64', 4, 0)

# ---- Encima de Explorer, con la bandeja propia.
StartLightDesktop @{ bar = @{ tray = $true } }
[void](WaitFor { (State).tray.active } 15); Start-Sleep -Seconds 1
Dato 'con bandeja propia' ([P]::Band())
Check 'explorer-avisa-a-los-abiertos' ([P]::Do('Progreso 64', 0, 0) -ge 2) ("avisos: {0}" -f [P]::Do('Progreso 64', 0, 0))
# El objeto ITaskbarList3 recuerda la ventana que encontró: los programas abiertos de antes siguen
# hablando con Explorer hasta que crean otro.
[void][P]::Do('Progreso 64', 1, 42); Start-Sleep -Milliseconds 600; Dato 'con el objeto de antes (sigue con Explorer)' (Show (Mark 'Progreso 64'))
[void][P]::Do('Progreso 64', 2, 0); [void][P]::Do('Progreso 64', 7, 0); [void][P]::Do('Progreso 32', 7, 0)
Battery 'explorer-64' 'Progreso 64'
Battery 'explorer-32' 'Progreso 32'
App $app64 'Progreso nuevo' 1100 'auto'
Check 'explorer-ventana-nueva' (WaitFor { (Mark 'Progreso nuevo').progress.percent -eq 77 } 5) ("avisos: {0} · {1}" -f [P]::Do('Progreso nuevo', 0, 0), (Show (Mark 'Progreso nuevo')))
# Menos privilegio que LightDesktop (que aquí va con todos).
$low = Join-Path $Out 'progresobajo.exe'; Copy-Item $app64 $low; & icacls.exe $low /setintegritylevel L | Out-Null
App $low 'Progreso bajo' 1500
Check 'nivel-del-programa' ([P]::Level($own[-1].Id) -eq '0x1000') ("programa {0}, LightDesktop {1}, UAC {2}" -f [P]::Level($own[-1].Id), [P]::Level((Get-Process LightDesktop)[0].Id), (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System').EnableLUA)
Battery 'explorer-menos-privilegio' 'Progreso bajo'

# Un programa que no para de mandar valores.
$ld = Get-Process LightDesktop | Sort-Object WorkingSet64 -Descending | Select-Object -First 1
# Lo que gasta en reposo en el mismo rato, para comparar.
$cpu = $ld.TotalProcessorTime.TotalMilliseconds; $null = State; Start-Sleep -Milliseconds 800; $ld.Refresh(); $idle = $ld.TotalProcessorTime.TotalMilliseconds - $cpu
$frames = (State).ui.frames; $cpu = $ld.TotalProcessorTime.TotalMilliseconds; $ms = [P]::Do('Progreso 64', 5, 5000); Start-Sleep -Milliseconds 600; $ld.Refresh()
$after = State
Check 'inundacion' ((Mark 'Progreso 64').progress.percent -eq 50) ("5000 valores en {0} ms, {1} repintados de la barra, {2:n0} ms de procesador ({4:n0} en reposo) · {3}" -f $ms, ($after.ui.frames - $frames), ($ld.TotalProcessorTime.TotalMilliseconds - $cpu), (Show (Mark 'Progreso 64')), $idle)
$handles = $ld.HandleCount; $hr = [P]::Do('Progreso 64', 6, 300); Start-Sleep -Milliseconds 500; $ld.Refresh()
Dato 'identificadores abiertos tras 300 insignias con texto' ("{0} → {1} (0x{2:x}); Explorer: {3}" -f $handles, $ld.HandleCount, $hr, (Get-Process explorer | Measure-Object HandleCount -Sum).Sum)
Check 'insignias-sin-fugas' ($ld.HandleCount -lt $handles + 100)
Shot '1-encima-de-explorer'

# Caída sin despedirse, con un progreso y una insignia puestos: Explorer tiene que seguir como si nada.
[void][P]::Do('Progreso 32', 1, 60); [void][P]::Do('Progreso 32', 2, 4); [void][P]::Do('Progreso 32', 3, 1)
CloseLightDesktop; Start-Sleep -Seconds 1
Dato 'tras la caída' ([P]::Band())
Check 'caida-explorer-recupera-lo-suyo' ([P]::Band() -match 'viva') ''
Start-Process $Exe -ArgumentList '--restore' -Wait; Start-Sleep -Seconds 2
Check 'caida-explorer-tenia-lo-reenviado' (WaitFor { $script:buttons = Buttons; $script:buttons -match 'progreso32 \[[^\]]*(60|59\.9)[^\]]*Mensajes sin leer' } 6) $buttons
# El mismo objeto que hablaba con LightDesktop vuelve a encontrar a Explorer.
$hr = [P]::Do('Progreso 32', 1, 80), [P]::Do('Progreso 32', 4, 0), [P]::Do('Progreso 64', 3, 1); 
$got = WaitFor { $script:buttons = Buttons; $script:buttons -match 'progreso32 \[[^\]]*(80|79\.9)' -and $script:buttons -match 'progreso64 \[[^\]]*Mensajes' } 6
Check 'caida-explorer-recibe' $got ("{0} · {1}" -f ($hr -join ','), $buttons); Shot '2-explorer-despues'
[void][P]::Do('Progreso 64', 4, 0)

# LightDesktop con menos privilegio que los programas.
$lower = Join-Path $Out 'medio'; New-Item -ItemType Directory -Force $lower | Out-Null; Copy-Item $Exe $lower; $lower = Join-Path $lower 'LightDesktop.exe'
& icacls.exe $lower /setintegritylevel M | Out-Null
$full = $Exe; $Exe = $lower
StartLightDesktop @{ bar = @{ tray = $true } }
[void](WaitFor { (State).tray.active } 15); Start-Sleep -Seconds 1
Check 'nivel-de-lightdesktop' ([P]::Level((Get-Process LightDesktop)[0].Id) -eq '0x2000') ("LightDesktop {0}, programa {1}" -f [P]::Level((Get-Process LightDesktop)[0].Id), [P]::Level($own[0].Id))
[void][P]::Do('Progreso 64', 7, 0); Battery 'explorer-mas-privilegio' 'Progreso 64'
Dato 'avisos al de más privilegio' ([P]::Do('Progreso 64', 0, 0))
$Exe = $full

# ---- Como shell, con los programas ya abiertos.
$before = [P]::Do('Progreso 32', 0, 0)
StartLightDesktop @{ bar = @{ tray = $true } } -Shell
[void](WaitFor { (State).tray.active } 15); Start-Sleep -Seconds 1
Dato 'como shell' ([P]::Band())
Check 'shell-avisa-a-los-abiertos' ([P]::Do('Progreso 32', 0, 0) -gt $before) ("avisos: {0} → {1}" -f $before, [P]::Do('Progreso 32', 0, 0))
Check 'shell-recupera-el-automatico' ((Mark 'Progreso nuevo').progress.percent -eq 77) (Show (Mark 'Progreso nuevo'))
Battery 'shell-64' 'Progreso 64'
Battery 'shell-32' 'Progreso 32'
if ([T]::Seen('Progreso bajo')) { Battery 'shell-menos-privilegio' 'Progreso bajo' }
App $app32 'Progreso tardio' 1100 'auto'
Check 'shell-ventana-nueva' (WaitFor { (Mark 'Progreso tardio').progress.percent -eq 77 } 5) ("avisos: {0} · {1}" -f [P]::Do('Progreso tardio', 0, 0), (Show (Mark 'Progreso tardio')))
Shot '4-como-shell'
$left = @((State).shell.windows.marks).Count
Stop-Process -Id $own[-1].Id -Force; Start-Sleep -Milliseconds 900
Check 'cerrada-se-olvida' (@((State).shell.windows.marks).Count -eq $left - 1) ("{0} → {1}" -f $left, @((State).shell.windows.marks).Count)

# Apps de la Store: ¿hay forma oficial de leer sus insignias?
Dato 'avisos de apps que Windows deja leer' (& powershell.exe -NoProfile -Command "[Windows.UI.Notifications.NotificationKinds,Windows.UI.Notifications,ContentType=WindowsRuntime] | Out-Null; [Enum]::GetNames([Windows.UI.Notifications.NotificationKinds]) -join ','" | Out-String).Trim()

$own | ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
Get-Process progreso64, progreso32, progresobajo -ErrorAction SilentlyContinue | Stop-Process -Force
Finish
