# El escritorio como el de Windows: elegir, cambiar nombres, borrar y deshacer, copiar y pegar, el
# menú de Windows y arrastrar en los dos sentidos. Con ratón y teclado de verdad, y solo con archivos
# creados aquí (empiezan por «LDp»), que se recogen al acabar.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public static class E {
    public delegate bool Each(IntPtr h, IntPtr l);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern int GetMenuItemCount(IntPtr m);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetMenuStringW(IntPtr m, uint i, StringBuilder s, int n, uint f);
    [DllImport("user32.dll")] static extern bool GetMenuItemRect(IntPtr h, IntPtr m, uint i, out RECT r);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(POINT p);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint f);
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] static extern uint MapVirtualKeyW(uint c, uint t);
    static string Class(IntPtr h) { var s = new StringBuilder(200); GetClassNameW(h, s, 200); return s.ToString(); }
    public static string Title(IntPtr h) { var s = new StringBuilder(300); GetWindowTextW(h, s, 300); return s.ToString(); }
    public static List<IntPtr> Find(string cls, uint pid) {
        var found = new List<IntPtr>();
        EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (IsWindowVisible(h) && (pid == 0 || p == pid) && Class(h) == cls) found.Add(h); return true; }, IntPtr.Zero);
        return found;
    }
    static IntPtr Handle(IntPtr popup) { return SendMessageW(popup, 0x01E1, IntPtr.Zero, IntPtr.Zero); }
    public static string[] Items(IntPtr popup) {
        IntPtr m = Handle(popup); var all = new List<string>();
        for (uint i = 0; i < GetMenuItemCount(m); i++) { var s = new StringBuilder(200); GetMenuStringW(m, i, s, 200, 0x400); all.Add(s.ToString()); }
        return all.ToArray();
    }
    public static int[] ItemAt(IntPtr popup, int i) { RECT r; return GetMenuItemRect(IntPtr.Zero, Handle(popup), (uint)i, out r) ? new[] { (r.L + r.R) / 2, (r.T + r.B) / 2 } : null; }
    public static IntPtr Under(int x, int y) { POINT p; p.X = x; p.Y = y; return GetAncestor(WindowFromPoint(p), 2); }
    public static void Close(IntPtr h) { PostMessageW(h, 0x10, IntPtr.Zero, IntPtr.Zero); }
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int how);
    public static uint Owner(IntPtr h) { uint p; GetWindowThreadProcessId(h, out p); return p; }
    // Ventanas corrientes de otros programas: se apartan al empezar y vuelven al acabar.
    static List<IntPtr> aside = new List<IntPtr>();
    public static string PutAside() {
        var names = new List<string>();
        EnumWindows((h, l) => { string c = Class(h); if (IsWindowVisible(h) && Title(h) != "" && c != "Progman" && c != "WorkerW" && c != "Shell_TrayWnd" && !c.StartsWith("Windows.UI") && c != "ApplicationFrameWindow" && (GetWindowLongW(h, -20) & 0x80) == 0) { aside.Add(h); names.Add(c); } return true; }, IntPtr.Zero);
        foreach (var h in aside) ShowWindow(h, 7);
        return string.Join(" ", names);
    }
    public static void PutBack() { foreach (var h in aside) ShowWindow(h, 4); }
    [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr h, int i);
    static uint Extended(byte vk) { return (vk >= 0x21 && vk <= 0x28) || vk == 0x2D || vk == 0x2E || vk == 0x5D ? 1u : 0u; }
    public static void Down(byte vk) { keybd_event(vk, (byte)MapVirtualKeyW(vk, 0), Extended(vk), UIntPtr.Zero); Thread.Sleep(50); }
    public static void Up(byte vk) { keybd_event(vk, (byte)MapVirtualKeyW(vk, 0), Extended(vk) | 2u, UIntPtr.Zero); Thread.Sleep(50); }
    public static void Key(byte vk) { Down(vk); Up(vk); Thread.Sleep(80); }
    public static void With(byte held, byte vk) { Down(held); Key(vk); Up(held); Thread.Sleep(80); }
}
"@
# El programa que lleva la máquina de pruebas tiene su consola encima del escritorio, y un Ctrl+C en
# ella lo cierra. Se aparta, y antes de cada clic o tecla se mira a quién le va a llegar.
Dato 'apartadas' ([E]::PutAside())
$script:mine = @()
function Mine([IntPtr]$window, [string]$what) {
    if ([E]::Owner($window) -in $script:mine) { return }
    Check 'a-su-sitio' $false "$what iba a otra ventana: «$([E]::Title($window))»"; Shot 'otra-ventana'; End
}
function End() { Get-Process otra -ErrorAction SilentlyContinue | Stop-Process -Force; CloseLightDesktop; Clean; [E]::PutBack(); Finish }
function Click([int]$x, [int]$y) { Mine ([E]::Under($x, $y)) 'un clic'; [T]::Click($x, $y) }
function RightClick([int]$x, [int]$y) { Mine ([E]::Under($x, $y)) 'un clic derecho'; [T]::RightClick($x, $y) }
function Press([int]$x, [int]$y) { Mine ([E]::Under($x, $y)) 'un arrastre'; [T]::Press($x, $y) }
# Las teclas, solo para LightDesktop: si las tiene otra ventana no se mandan, y se dice.
function Ours([string]$what) {
    # Las ventanas de progreso de Windows lo toman un momento, y lo devuelven.
    if (WaitFor { $script:front = [T]::GetForegroundWindow(); (Front) -like 'LightDesktop Desktop*' -or (([E]::Owner($front) -eq $script:ld) -and ((Dialogs) -contains $front -or (Menus).Count)) } 4) { return $true }
    Check 'teclado' $false "$what iba a «$([E]::Title($front))» · $((Drawn).last)"; $false
}
function Key([byte]$vk) { if (Ours 'una tecla') { [E]::Key($vk) } }
function With([byte]$held, [byte]$vk) { if (Ours 'una tecla') { [E]::With($held, $vk) } }
# Con reloj: preguntar el estado también tarda.
function WaitFor([scriptblock]$condition, [int]$seconds = 20) {
    $until = [Diagnostics.Stopwatch]::StartNew()
    do { if (& $condition) { return $true }; Start-Sleep -Milliseconds 100 } while ($until.Elapsed.TotalSeconds -lt $seconds)
    return $false
}
$ctrl = 0x11; $mayus = 0x10; $intro = 0x0D; $esc = 0x1B; $supr = 0x2E; $f2 = 0x71; $f5 = 0x74
# Otra aplicación: recibe archivos por arriba y, pulsando abajo, los arrastra ella.
$other = @'
using System; using System.Drawing; using System.IO; using System.Windows.Forms;
static class P {
    [STAThread] static void Main(string[] a) {
        Form f = new Form { Text = "otra app", StartPosition = FormStartPosition.Manual, Location = new Point(1010, 620), Size = new Size(360, 300), AllowDrop = true, BackColor = Color.SteelBlue };
        f.DragEnter += (s, e) => { e.Effect = DragDropEffects.Copy; };
        f.DragDrop += (s, e) => { foreach (string file in (string[])e.Data.GetData(DataFormats.FileDrop)) File.AppendAllText(a[1], "recibe " + Path.GetFileName(file) + "\n"); };
        f.MouseDown += (s, e) => {
            DragDropEffects end = f.DoDragDrop(new DataObject(DataFormats.FileDrop, new string[] { File.ReadAllText(a[0]).Trim() }), DragDropEffects.Copy | DragDropEffects.Move | DragDropEffects.Link);
            File.AppendAllText(a[1], "suelta " + end + "\n");
        };
        Application.Run(f);
    }
}
'@
$app = BuildApp 'otra' $other
$carry = Join-Path $Out 'que-arrastrar.txt'; $log = Join-Path $Out 'recibido.txt'; Set-Content $log '' -NoNewline; Set-Content $carry 'nada'
$desk = [Environment]::GetFolderPath('Desktop'); $public = [Environment]::GetFolderPath('CommonDesktopDirectory')
$store = Join-Path $Out 'almacen'; New-Item -ItemType Directory -Force $store | Out-Null
$shell = New-Object -ComObject Shell.Application
function Clean() { Get-ChildItem $desk, $public -Filter 'LDp*' -Force -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue }
function InBin([string]$name) { @($shell.Namespace(10).Items() | Where-Object { $_.Name -like "$name*" }).Count }
# Si algo no ha vuelto solo, lo de después se prueba igual.
function Back([string]$name) { if (-not (Here $name)) { Set-Content (Join-Path $desk $name) 'x' }; [void](WaitFor { $null -ne (Icon $name) } 5) }
# Un trozo de escritorio sin iconos ni ventanas.
$empty = @(720, 900)
function Drawn() { (State).shell.desktop.drawn }
function Icon([string]$name) { @((Drawn).icons) | Where-Object { $_.name -eq $name } | Select-Object -First 1 }
function At([string]$name) { $r = (Icon $name).rect; if (-not $r) { Dato 'no está a la vista' $name; return , $empty }; , @([int](($r[0] + $r[2]) / 2), [int]($r[1] + 28)) }
function Chosen() { (@((Drawn).icons) | Where-Object { $_.selected } | ForEach-Object { $_.name }) -join ' ' }
function Pick([string]$name) { $p = At $name; Click $p[0] $p[1]; [void](WaitFor { (Chosen) -eq $name } 4) }
function Here([string]$name) { Test-Path (Join-Path $desk $name) }
function LdPid() { [uint32](Get-CimInstance Win32_Process -Filter "Name='LightDesktop.exe'" | Where-Object { $_.CommandLine -notmatch 'shell-guard' } | Select-Object -First 1).ProcessId }
function Dialogs() { @([E]::Find('#32770', $ld)) + @([E]::Find('OperationStatusWindow', $ld)) }
# Espera a que Windows pregunte y tenga el teclado.
function Asked() { $yes = WaitFor { (Dialogs).Count -gt 0 -and [T]::GetForegroundWindow() -in (Dialogs) } 8; Start-Sleep -Milliseconds 300; $yes }
function Menus() { @([E]::Find('#32768', $ld)) }
function Front() { [E]::Title([T]::GetForegroundWindow()) }
function Say([string]$text) { if (Ours 'un texto') { [System.Windows.Forms.SendKeys]::SendWait($text) }; Start-Sleep -Milliseconds 300 }
function CloseMenus() { for ($i = 0; $i -lt 5 -and (Menus).Count; $i++) { Key $esc } }
function OpenMenu([string]$name) { $p = At $name; RightClick $p[0] $p[1]; $up = WaitFor { (Menus).Count -ge 1 } 12; Start-Sleep -Milliseconds 400; $up }
function PickMenu([string]$like) {
    $popup = (Menus)[0]; $items = [E]::Items($popup)
    for ($i = 0; $i -lt $items.Count; $i++) { if ($items[$i] -replace '&', '' -like $like) { $r = [E]::ItemAt($popup, $i); if ([E]::Under($r[0], $r[1]) -ne $popup) { Dato 'el menú no está ahí' "$like $($r -join ',')" }; Click $r[0] $r[1]; return $true } }
    return $false
}
Clean
foreach ($n in 'a', 'b', 'c', 'd') { Set-Content (Join-Path $desk "LDp-$n.txt") "archivo $n" }
New-Item -ItemType Directory -Force (Join-Path $desk 'LDp-carpeta') | Out-Null
StartLightDesktop
$ld = LdPid; $script:mine = @($ld)
# Por el shell: con Start-Process heredaría la salida de la prueba, que no acabaría hasta cerrarla.
$shell.ShellExecute($app, "`"$carry`" `"$log`""); [void](WaitFor { [T]::Seen('otra app') } 10)
$form = [T]::ByTitle('otra app'); $script:mine += [E]::Owner($form)

# --- Avisos de Windows: aparecen solos ---
$clock = [Diagnostics.Stopwatch]::StartNew(); Set-Content (Join-Path $public 'LDp-publico.txt') 'x'
$seen = WaitFor { $null -ne (Icon 'LDp-publico.txt') } 10; $came = $clock.ElapsedMilliseconds
$clock.Restart(); Remove-Item (Join-Path $public 'LDp-publico.txt')
$left = WaitFor { $null -eq (Icon 'LDp-publico.txt') } 10
Check 'avisos' ($seen -and $left) "el del escritorio público aparece en $came ms y se va en $($clock.ElapsedMilliseconds) ms"
$frames = (State).ui.desktop_frames; Start-Sleep -Seconds 3; Dato 'dibujos del escritorio en 3 s de reposo' ((State).ui.desktop_frames - $frames)
Dato 'iconos' ((@((Drawn).icons) | ForEach-Object { $_.name }) -join ' | ')

# --- Elegir ---
Pick 'LDp-a.txt'; $one = Chosen
$c = At 'LDp-c.txt'; [void](Ours 'Ctrl'); [E]::Down($ctrl); Click $c[0] $c[1]; [E]::Up($ctrl); $two = WaitFor { (Chosen) -eq 'LDp-a.txt LDp-c.txt' } 4; $with = Chosen
Pick 'LDp-a.txt'; [E]::Down($mayus); Click $c[0] $c[1]; [E]::Up($mayus); $range = WaitFor { (Chosen) -eq 'LDp-a.txt LDp-b.txt LDp-c.txt' } 4
Check 'clics' ($one -eq 'LDp-a.txt' -and $two -and $range) "clic: $one · Ctrl: $two ($with) · Mayús: $range"
$a = (Icon 'LDp-a.txt').rect; $b = (Icon 'LDp-b.txt').rect
Press $empty[0] $empty[1]; [T]::Glide($empty[0], $empty[1], ($a[0] + 20), ($a[1] + 20)); Start-Sleep -Milliseconds 300; Shot 'recuadro'; [T]::Release()
$boxed = Chosen
With $ctrl 0x41; $all = WaitFor { (Drawn).selected -ge 5 } 4
Click $empty[0] $empty[1]; $none = WaitFor { (Drawn).selected -eq 0 } 4
Check 'recuadro-y-todo' ($boxed -match 'LDp-a.txt' -and $boxed -match 'LDp-b.txt' -and $all -and $none) "recuadro: $boxed · Ctrl+A: $all · el fondo lo quita: $none"
Pick 'LDp-a.txt'
$center = [E]::Under(1190, 760)
Check 'sigue-al-fondo' ((Front) -like 'LightDesktop Desktop*' -and $center -eq $form) "tiene el teclado: $(Front) · la otra ventana sigue encima: $($center -eq $form)"

# --- Cambiar el nombre ---
Key $f2; $editing = WaitFor { (Drawn).renaming } 4; Say 'LDp-uno'; Shot 'cambiar-nombre'; Key $intro
$kept = WaitFor { Here 'LDp-uno.txt' } 6; $follow = WaitFor { (Chosen) -eq 'LDp-uno.txt' } 5
With $ctrl 0x5A; $undone = WaitFor { (Here 'LDp-a.txt') -and -not (Here 'LDp-uno.txt') } 8
Check 'nombre' ($editing -and $kept -and $follow -and $undone) "F2: $editing · conserva la extensión: $kept · sigue elegido: $follow · Ctrl+Z: $undone · $((Drawn).last) · a.txt: $(Here 'LDp-a.txt') · uno.txt: $(Here 'LDp-uno.txt')"
Back 'LDp-a.txt'; Pick 'LDp-a.txt'; Start-Sleep -Milliseconds 900
$r = (Icon 'LDp-a.txt').rect; Click (($r[0] + $r[2]) / 2) ($r[1] + 62); $slow = WaitFor { (Drawn).renaming } 4; Key $esc
$left = WaitFor { -not (Drawn).renaming } 3
Check 'segundo-clic' ($slow -and $left -and (Here 'LDp-a.txt')) "escribe: $slow · Esc lo deja: $left"
Key $f2; [void](WaitFor { (Drawn).renaming } 4); Say '{HOME}+{END}LDp-a.bat'; Key $intro
$asked = Asked; Shot 'aviso-extension'
Dato 'aviso al cambiar la extensión' ("{0} · {1}" -f $asked, ((Dialogs | ForEach-Object { [E]::Title($_) }) -join ' | '))
if ($asked) { Say 'n'; [void](WaitFor { (Dialogs).Count -eq 0 } 4) }
Check 'extension' ($asked -and (Here 'LDp-a.txt') -and -not (Here 'LDp-a.bat')) "Windows avisa: $asked · al decir que no, se queda como estaba"

# --- Borrar y deshacer ---
Dato 'antes de borrar' "$(Chosen) · $((Drawn).last) · Papelera: $(@($shell.Namespace(10).Items() | ForEach-Object { $_.Name }) -join ' | ') · $((Drawn).bin) · delante: $(Front)"
$bin0 = @($shell.Namespace(10).Items()).Count; $state0 = (Drawn).bin
Pick 'LDp-d.txt'; Key $supr; $gone = WaitFor { -not (Here 'LDp-d.txt') } 8; $binned = InBin 'LDp-d'
$full = WaitFor { (Drawn).bin -eq 'full' } 6; $quiet = (Dialogs).Count -eq 0
With $ctrl 0x5A; $back = WaitFor { Here 'LDp-d.txt' } 8
Check 'supr' ($gone -and $binned -eq 1 -and $full -and $back) "a la Papelera: $gone ($binned) · sin preguntar: $quiet · se llena el icono: $full (antes $state0, tras deshacer $((Drawn).bin)) · Ctrl+Z: $back · delante: $(Front) · $((Drawn).last) · deshacer: $((Drawn).can_undo)"
Back 'LDp-d.txt'; Pick 'LDp-d.txt'
With $mayus $supr; $asks = Asked; Shot 'borrar-del-todo'; Key $esc; [void](WaitFor { (Dialogs).Count -eq 0 } 4); $stays = Here 'LDp-d.txt'
Pick 'LDp-d.txt'; With $mayus $supr; [void](Asked); Key $intro
$erased = WaitFor { -not (Here 'LDp-d.txt') } 8
Check 'mayus-supr' ($asks -and $stays -and $erased -and (InBin 'LDp-d') -eq 0) "Windows pregunta: $asks · No lo deja: $stays · Sí lo borra: $erased · en la Papelera: $(InBin 'LDp-d')"

# --- Copiar, cortar y pegar con el resto de Windows ---
Pick 'LDp-b.txt'; With $ctrl 0x43; [void](WaitFor { [System.Windows.Forms.Clipboard]::ContainsFileDropList() } 5)
$listed = @([System.Windows.Forms.Clipboard]::GetFileDropList()) -join ' '
$shell.Namespace($store).Self.InvokeVerb('paste'); $copied = WaitFor { Test-Path (Join-Path $store 'LDp-b.txt') } 8
Check 'copiar' ($listed -eq (Join-Path $desk 'LDp-b.txt') -and $copied -and (Here 'LDp-b.txt')) "portapapeles: $listed · Windows lo pega en otra carpeta: $copied"
Pick 'LDp-c.txt'; With $ctrl 0x58; $faded = WaitFor { (Drawn).cut -eq 1 } 5
$shell.Namespace($store).Self.InvokeVerb('paste'); $moved = WaitFor { (Test-Path (Join-Path $store 'LDp-c.txt')) -and -not (Here 'LDp-c.txt') } 8
Check 'cortar' ($faded -and $moved) "se apaga: $faded · Windows lo mueve: $moved"
function Clip([string[]]$files, [int]$effect) {
    $list = New-Object System.Collections.Specialized.StringCollection; $files | ForEach-Object { [void]$list.Add($_) }
    $data = New-Object System.Windows.Forms.DataObject; $data.SetFileDropList($list)
    $data.SetData('Preferred DropEffect', (New-Object System.IO.MemoryStream (, [BitConverter]::GetBytes($effect)))); [System.Windows.Forms.Clipboard]::SetDataObject($data, $true)
}
Set-Content (Join-Path $store 'LDp-copiado.txt') 'x'; Set-Content (Join-Path $store 'LDp-cortado.txt') 'x'
Clip (Join-Path $store 'LDp-copiado.txt') 5; Click $empty[0] $empty[1]; With $ctrl 0x56
$in = WaitFor { Here 'LDp-copiado.txt' } 8; $picked = WaitFor { (Chosen) -eq 'LDp-copiado.txt' } 5
Clip (Join-Path $store 'LDp-cortado.txt') 2; With $ctrl 0x56
$cut = WaitFor { (Here 'LDp-cortado.txt') -and -not (Test-Path (Join-Path $store 'LDp-cortado.txt')) } 8
Check 'pegar' ($in -and $picked -and (Test-Path (Join-Path $store 'LDp-copiado.txt')) -and $cut) "copia: $in, y queda elegido: $picked · mueve lo cortado: $cut (llega: $(Here 'LDp-cortado.txt'), queda: $(Test-Path (Join-Path $store 'LDp-cortado.txt'))) · $((Drawn).last) · deshacer: $((Drawn).can_undo)"

# --- El menú de Windows ---
$clock.Restart(); $open = OpenMenu 'LDp-b.txt'; $took = $clock.ElapsedMilliseconds
$items = if ($open) { [E]::Items((Menus)[0]) } else { @() }
Dato 'menú de un archivo' ($items -join ' | ')
Set-Content (Join-Path $desk 'LDp-entretanto.txt') 'x'; $alive = WaitFor { $null -ne (Icon 'LDp-entretanto.txt') } 6; Remove-Item (Join-Path $desk 'LDp-entretanto.txt')
$subs = @{}
foreach ($sub in 'Open with*', 'Send to*') {
    for ($i = 0; $i -lt $items.Count; $i++) { if (($items[$i] -replace '&', '') -like $sub) { $p = [E]::ItemAt((Menus)[0], $i); [T]::Move($p[0], $p[1]); [T]::Move($p[0] + 4, $p[1]); [void](WaitFor { (Menus).Count -ge 2 } 6); if ((Menus).Count -ge 2) { $inside = Menus | ForEach-Object { , [E]::Items($_) } | Where-Object { "$_" -ne "$items" } | Select-Object -First 1; $subs[$sub] = @($inside).Count; Dato "submenú $sub" ("$($inside -join ' | ')"); Shot "menu-$($sub.Substring(0, 4))" } } }
}
CloseMenus; $closed = (Menus).Count -eq 0
Check 'menu' ($open -and $items.Count -ge 8 -and $subs.Count -ge 1 -and $alive -and $closed) "abre en $took ms con $($items.Count) líneas · submenús: $($subs.Count) · el escritorio sigue dibujando: $alive · Esc lo cierra: $closed · teclado: $(Front)"
[void](WaitFor { $null -eq (Icon 'LDp-entretanto.txt') } 5); [void](OpenMenu 'LDp-b.txt'); $found = PickMenu 'P*roperties*'
$props = WaitFor { @(Dialogs | Where-Object { [E]::Title($_) -like 'LDp-b*' }).Count } 10; Shot 'propiedades'
Dialogs | ForEach-Object { [E]::Close($_) }; [void](WaitFor { (Dialogs).Count -eq 0 } 5)
[void](OpenMenu 'LDp-b.txt'); $renames = (PickMenu 'Rename*') -and (WaitFor { (Drawn).renaming } 5); Key $esc
Check 'menu-ordenes' ($found -and $props -and $renames) "Propiedades: $props · Cambiar nombre, en su sitio: $renames · $((Drawn).last) · deshacer: $((Drawn).can_undo)"

# --- Arrastrar ---
function Drag([int[]]$from, [int[]]$to, [string]$shot = '') { Press $from[0] $from[1]; [T]::Glide($from[0], $from[1], $to[0], $to[1]); Start-Sleep -Milliseconds 700; $script:over = (Drawn).over; if ($shot) { Shot $shot }; [T]::Release(); Start-Sleep -Milliseconds 300 }
$onApp = @(1190, 760)
[void](WaitFor { $null -ne (Icon 'LDp-b.txt') } 5)
Drag (At 'LDp-b.txt') $onApp 'arrastrar-fuera'
$sale = WaitFor { (Get-Content $log -Raw) -match 'recibe LDp-b.txt' } 6
Check 'arrastrar-fuera' ($sale -and (Here 'LDp-b.txt')) "la otra aplicación recibe: $((Get-Content $log) -join ' / ') · elegido: $(Chosen) · $((Drawn).last) · deshacer: $((Drawn).can_undo)"
Drag (At 'LDp-b.txt') $empty; Start-Sleep -Seconds 1
Check 'arrastrar-al-fondo' ((Here 'LDp-b.txt') -and @(Get-ChildItem $desk -Filter 'LDp-b*').Count -eq 1 -and -not (Drawn).carrying) 'mover un icono dentro del escritorio no toca el archivo'
Drag (At 'LDp-b.txt') (At 'LDp-carpeta') 'sobre-carpeta'; $hover = $over
$into = WaitFor { (Test-Path (Join-Path $desk 'LDp-carpeta\LDp-b.txt')) -and -not (Here 'LDp-b.txt') } 8
Check 'soltar-en-carpeta' ($hover -eq 'LDp-carpeta' -and $into) "la carpeta se marca: $hover · entra: $into · $((Drawn).last) · deshacer: $((Drawn).can_undo)"
Set-Content (Join-Path $store 'LDp-de-fuera.txt') 'x'; Set-Content $carry (Join-Path $store 'LDp-de-fuera.txt'); Set-Content $log '' -NoNewline
Drag $onApp $empty 'soltar-dentro'
$in = WaitFor { Here 'LDp-de-fuera.txt' } 8; $picked = WaitFor { (Chosen) -eq 'LDp-de-fuera.txt' } 5
$kept = Test-Path (Join-Path $store 'LDp-de-fuera.txt'); $same = (Split-Path -Qualifier $store) -eq (Split-Path -Qualifier $desk)
Check 'soltar-dentro' ($in -and $picked -and $kept -eq (-not $same)) "llega: $in · elegido: $picked · mismo disco: $same, queda el original: $kept · $((Get-Content $log) -join ' / ') · $((Drawn).last) · deshacer: $((Drawn).can_undo)"
$bin = @((Drawn).icons) | Select-Object -First 1
Drag (At 'LDp-de-fuera.txt') @([int](($bin.rect[0] + $bin.rect[2]) / 2), ($bin.rect[1] + 28)) 'sobre-papelera'
$thrown = WaitFor { -not (Here 'LDp-de-fuera.txt') -and (InBin 'LDp-de-fuera') -eq 1 } 8
Check 'soltar-en-papelera' $thrown "$($bin.name) · $((Drawn).last) · deshacer: $((Drawn).can_undo)"

# --- El menú del fondo ---
function Background([int]$dx, [int]$dy) { RightClick $empty[0] ($empty[1] - 380); Start-Sleep -Milliseconds 900; Click ($empty[0] + $dx) ($empty[1] - 380 + $dy) }
Background 40 20; Start-Sleep -Milliseconds 700; [T]::Move($empty[0] + 60, $empty[1] - 360); Start-Sleep -Milliseconds 600; Shot 'menu-fondo'
Click ($empty[0] + 270) ($empty[1] - 360)
$made = WaitFor { (Drawn).renaming -eq 'Nueva carpeta' } 8; if ($made) { Say 'LDp-nueva'; Key $intro }
$named = WaitFor { Test-Path (Join-Path $desk 'LDp-nueva') -PathType Container } 6
Check 'nueva-carpeta' ($made -and $named) "se crea y pide nombre: $made · con el suyo: $named · $((Drawn).last) · deshacer: $((Drawn).can_undo)"
if (-not $named) { Key $esc; Get-ChildItem $desk -Filter 'Nueva carpeta*' | Remove-Item -ErrorAction SilentlyContinue }

# --- Abrir ---
[void](WaitFor { $null -ne (Icon 'LDp-carpeta') } 5); Pick 'LDp-carpeta'; Key $intro; $folder = WaitFor { @($shell.Windows() | Where-Object { $_.LocationName -eq 'LDp-carpeta' }).Count } 25
$shell.Windows() | Where-Object { $_.LocationName -eq 'LDp-carpeta' } | ForEach-Object { $_.Quit() }
Check 'abrir' $folder "$((Drawn).last)"

# --- La Papelera: su menú y vaciarla (solo si no había nada que no fuera de aquí) ---
$bin = @((Drawn).icons) | Select-Object -First 1
[void](OpenMenu $bin.name); $menu = if ((Menus).Count) { [E]::Items((Menus)[0]) } else { @() }; Dato 'menú de la Papelera' ($menu -join ' | '); Shot 'menu-papelera'
if ($bin0 -eq 0) {
    $was = (Drawn).bin; $sent = PickMenu 'Empty*'; $asks = Asked; Shot 'vaciar'; Key $intro
    $clear = WaitFor { (Drawn).bin -eq 'empty' } 12
    Check 'vaciar' ($was -eq 'full' -and $sent -and $clear -and @($shell.Namespace(10).Items()).Count -eq 0) "Windows pregunta: $asks · icono: $was a $((Drawn).bin) · quedan: $(@($shell.Namespace(10).Items()).Count) · en disco: $(@(Get-ChildItem -Force -Recurse C:\`$Recycle.Bin, D:\`$Recycle.Bin -ErrorAction SilentlyContinue | Where-Object { $_.Name -like '`$I*' } | ForEach-Object { $_.FullName }) -join ' ') · $((Drawn).last)"
    if (-not $clear) { Set-Content (Join-Path $desk 'LDp-otra.txt') 'x'; [void](WaitFor { $null -ne (Icon 'LDp-otra.txt') } 5); Dato 'icono al releer' (Drawn).bin }
} else { CloseMenus; Dato 'vaciar' "había $bin0 cosas de antes: no se toca" }

# --- Lo mismo como shell, lo justo ---
foreach ($n in 'x', 'y') { Set-Content (Join-Path $desk "LDp-$n.txt") 'x' }
StartLightDesktop -Shell; $ld = LdPid; $script:mine += $ld
[void](WaitFor { $null -ne (Icon 'LDp-x.txt') } 10)
Pick 'LDp-x.txt'; Key $supr; $gone = WaitFor { -not (Here 'LDp-x.txt') } 8
With $ctrl 0x5A; $back = WaitFor { Here 'LDp-x.txt' } 8
Check 'shell-supr' ($gone -and $back) "a la Papelera: $gone · Ctrl+Z: $back · delante: $(Front) · $((Drawn).last) · deshacer: $((Drawn).can_undo)"
$open = OpenMenu 'LDp-y.txt'; $items = if ($open) { [E]::Items((Menus)[0]) } else { @() }; Shot 'shell-menu'; CloseMenus
Check 'shell-menu' ($items.Count -ge 8) "$($items.Count) líneas"
Set-Content (Join-Path $store 'LDp-shell.txt') 'x'; Set-Content $carry (Join-Path $store 'LDp-shell.txt'); Set-Content $log '' -NoNewline
Drag $onApp $empty; $in = WaitFor { Here 'LDp-shell.txt' } 8; [void](WaitFor { $null -ne (Icon 'LDp-shell.txt') } 5)
Drag (At 'LDp-y.txt') $onApp; $sale = WaitFor { (Get-Content $log -Raw) -match 'recibe LDp-y.txt' } 6
Check 'shell-arrastrar' ($in -and $sale) "entra: $in · sale: $sale ($((Get-Content $log) -join ' / ')) · $((Drawn).last) · deshacer: $((Drawn).can_undo)"
[void][T]::SetForegroundWindow($form); Start-Sleep -Milliseconds 400; Pick 'LDp-y.txt'
Check 'shell-al-fondo' ([E]::Under(1190, 760) -eq $form) "teclado: $(Front)"

End
