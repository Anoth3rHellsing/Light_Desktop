# Atajos, idioma del teclado, historial del portapapeles y captura de una zona. Primero con Explorer
# debajo (la tecla Windows sola, como opción) y luego como shell. De lo copiado solo se enseñan cuentas.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.Diagnostics; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public static class K {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool paint);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] static extern IntPtr GetKeyboardLayout(uint thread);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr LoadKeyboardLayoutW(string id, uint flags);
    [DllImport("user32.dll")] public static extern bool UnloadKeyboardLayout(IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string t);
    delegate bool Each(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Each f, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageW")] static extern IntPtr SendText(IntPtr h, uint m, IntPtr w, StringBuilder s);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageW")] static extern IntPtr SetText(IntPtr h, uint m, IntPtr w, string s);
    public static int[] Rect(IntPtr h) { RECT r; GetWindowRect(h, out r); return new int[] { r.L, r.T, r.R, r.B }; }
    public static string FrontExe() { uint pid; GetWindowThreadProcessId(GetForegroundWindow(), out pid); try { return Process.GetProcessById((int)pid).ProcessName; } catch { return "?"; } }
    public static string Layout() { uint pid; return GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), out pid)).ToInt64().ToString("X"); }
    public static IntPtr Load(string id) { return LoadKeyboardLayoutW(id, 0x80); }
    public static void WinTap(int ms) { keybd_event(0x5B, 0, 0, UIntPtr.Zero); Thread.Sleep(ms); keybd_event(0x5B, 0, 2, UIntPtr.Zero); }
    public static void Combo(byte[] keys) { foreach (byte k in keys) { keybd_event(k, 0, 0, UIntPtr.Zero); Thread.Sleep(50); } Array.Reverse(keys); foreach (byte k in keys) { keybd_event(k, 0, 2, UIntPtr.Zero); Thread.Sleep(30); } }
    static IntPtr Edit(IntPtr top) {
        IntPtr found = IntPtr.Zero;
        EnumChildWindows(top, (h, l) => { var c = new StringBuilder(128); GetClassNameW(h, c, 128); if (c.ToString().Contains("EDIT")) { found = h; return false; } return true; }, IntPtr.Zero);
        return found;
    }
    public static string Read(IntPtr top) { var s = new StringBuilder(4096); SendText(Edit(top), 0x0D, (IntPtr)4096, s); return s.ToString(); }
    public static void Clear(IntPtr top) { SetText(Edit(top), 0x0C, IntPtr.Zero, ""); }
}
"@
# Quien ha copiado tiene que atender a Windows cuando otro pide el portapapeles: esperando a secas, esta
# prueba lo dejaría cogido, cosa que una aplicación normal no hace.
function WaitFor([scriptblock]$condition, [int]$seconds = 20) {
    for ($i = 0; $i -lt $seconds * 20; $i++) { [System.Windows.Forms.Application]::DoEvents(); if ($i % 5 -eq 0 -and (& $condition)) { return $true }; Start-Sleep -Milliseconds 50 }
    return $false
}
# Un clic en el Director, y a esperar a que lo haya dibujado: sin gráfica cada dibujo tarda, y dos clics
# en el mismo fotograma son uno.
function ClickUi([int]$x, [int]$y) {
    $f = (State).ui.director_frames; [T]::Move($x - 5, $y); [T]::Click($x, $y)
    [void](WaitFor { (State).ui.director_frames -gt $f + 2 } 4); Rest 700
}
function Rest([int]$ms) { for ($i = 0; $i -lt $ms / 50; $i++) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 50 } }
$clips = [System.Windows.Forms.Clipboard]
$text = 'Texto de prueba'; $director = 'LightDesktop Director'; $history = 'LightDesktop Portapapeles'; $capture = 'LightDesktop Captura'
$WIN = 0x5B; $SHIFT = 0x10
function Win([string]$title) { [T]::ByTitle($title) }
function IsFront([string]$title) { (Win $title) -ne [IntPtr]::Zero -and [T]::GetForegroundWindow() -eq (Win $title) }
function Front([string]$title, [int]$seconds = 5) { WaitFor { IsFront $title } $seconds }
function ToFront([string]$title) { [void][T]::SetForegroundWindow((Win $title)); [void](Front $title 3); Start-Sleep -Milliseconds 300 }
function Press([byte[]]$keys) { [K]::Combo($keys) }
function Gone([string]$title, [int]$seconds = 5) { WaitFor { -not [T]::Seen($title) } $seconds }
function StartMenu() { [K]::FrontExe() -match 'SearchHost|StartMenuExperienceHost|SearchApp' }
function Key([string]$id) { @((State).shell.hotkeys | Where-Object { $_.id -eq $id })[0] }
function Clips() { (State).clipboard }
# Copia y espera a que el historial llegue a tener eso.
function Copied([scriptblock]$copy, [int]$items) { & $copy; $ok = WaitFor { (Clips).items -eq $items } 5; Rest 300; return ($ok -and (Clips).items -eq $items) }
function OpenHistory() { ToFront $text; Press $WIN, 0x56; $ok = (WaitFor { [T]::Seen($history) } 8) -and (Front $history); Start-Sleep -Milliseconds 500; return $ok }

$app = BuildApp 'TextoLD' 'using System.Windows.Forms; static class V { [System.STAThread] static void Main(string[] a) { var f = new Form { Text = a.Length > 0 ? a[0] : "Texto de prueba", StartPosition = FormStartPosition.Manual, Left = a.Length > 0 ? 500 : 300, Top = 200, Width = 800, Height = 500 }; f.Controls.Add(new TextBox { Multiline = true, Dock = DockStyle.Fill }); Application.Run(f); } }'
$other = Join-Path $Out 'OtraLD.exe'; Copy-Item $app $other
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Texto LD.lnk'
$s = (New-Object -ComObject WScript.Shell).CreateShortcut($link); $s.TargetPath = $app; $s.Save()
$shots = Join-Path ([Environment]::GetFolderPath('MyPictures')) 'Screenshots'; $shotsBefore = @(Get-ChildItem $shots -ErrorAction SilentlyContinue | ForEach-Object FullName)
$shotsWas = Test-Path $shots
$es = [K]::Load('0000040A')
Start-Service Audiosrv -ErrorAction SilentlyContinue
$w = Start-Process $app -PassThru; Start-Sleep -Seconds 2

# --- Con Explorer: la tecla Windows sola abre el Director ---
StartLightDesktop @{ keyboard = @{ win_opens_director = $true; language_in_bar = $true } }
Check 'explorer-registrada' ((Key 'win').registered -and @((State).shell.hotkeys).Count -eq 2) (@((State).shell.hotkeys | ForEach-Object { "$($_.keys)=$($_.registered)" }) -join ' ')
$bad = @()
foreach ($ms in 25, 60, 120, 40) {
    ToFront $text; [K]::WinTap($ms)
    $open = WaitFor { [T]::Seen($director) } 5; Start-Sleep -Milliseconds 700
    if (-not $open -or (StartMenu)) { $bad += "$ms ms: director $open, delante $([K]::FrontExe())" }
    if ($ms -eq 25) { Shot 'teclado-explorer-win' }
    [K]::WinTap($ms); if (-not (Gone $director) -or (StartMenu)) { $bad += "$ms ms: no se cierra; delante $([K]::FrontExe())" }
    Start-Sleep -Milliseconds 500
}
Check 'explorer-win-sola' ($bad.Count -eq 0) "4 veces, abrir y cerrar. $($bad -join ' · ')"
ToFront $text; Press $WIN, 0x52; $run = WaitFor { [T]::Seen('Run') } 5; Start-Sleep -Milliseconds 500
Check 'explorer-win-r' ($run -and -not [T]::Seen($director)) "Ejecutar: $run · Director: $([T]::Seen($director))"
[T]::Tap(0x1B); Start-Sleep -Milliseconds 500
ToFront $text; $a = [K]::Layout(); Press $WIN, 0x20; $moved = WaitFor { [K]::Layout() -ne $a } 4; $b = [K]::Layout()
Check 'explorer-win-espacio' ($moved -and -not [T]::Seen($director)) "Windows cambia el idioma: $a a $b"
# El indicador de la barra dice el de la ventana de delante, y con un clic pasa al siguiente.
function LanguageCell([string]$name, [int]$x) {
    ToFront $text; Start-Sleep -Milliseconds 600
    $codes = @{ '40A040A' = 'ESP'; '4090409' = 'ENG' }
    $a = [K]::Layout(); $said = (State).keyboard.language.code
    [T]::Move($x - 6, 22); [T]::Click($x, 22)
    $moved = WaitFor { [K]::Layout() -ne $a } 4; Start-Sleep -Milliseconds 600; $b = [K]::Layout(); $after = (State).keyboard.language.code
    Check $name ($moved -and $said -eq $codes[$a] -and $after -eq $codes[$b] -and $said -ne $after) "$a dice $said · tras el clic, $b dice $after"
}
LanguageCell 'explorer-idioma-en-la-barra' 1810
Shot 'teclado-explorer-idioma'
# Apagada desde Ajustes, sin reiniciar: vuelve el menú Inicio.
ToFront $text; [K]::WinTap(60); [void](WaitFor { [T]::Seen($director) } 5); Start-Sleep -Seconds 1
ClickUi 1302 38; ClickUi 190 264; Shot 'teclado-explorer-ajustes'
ClickUi 363 180; $off = WaitFor { $null -eq (Key 'win') } 5
[T]::Tap(0x1B); [void](Gone $director); ToFront $text; [K]::WinTap(60); $start = WaitFor { StartMenu } 5
Check 'explorer-se-apaga' ($off -and $start -and -not [T]::Seen($director)) "quitado: $off · sale Inicio: $start"
# Con el menú Inicio abierto Windows no deja poner nada delante, y sin Explorer ya no hay quien lo cierre.
for ($i = 0; $i -lt 5 -and [K]::FrontExe() -match 'SearchHost|StartMenu'; $i++) { [T]::Tap(0x1B); Start-Sleep -Milliseconds 700; ToFront $text }
Dato 'menú Inicio' "cerrado con $i intentos, delante: $([K]::FrontExe())"
Stop-Process -Id $w.Id -Force; Start-Sleep -Milliseconds 500

# --- Como shell ---
StartLightDesktop @{ keyboard = @{ clipboard_history = $true }; apps = @{ pinned = @('app:texto-ld') } } -Shell
$keys = @((State).shell.hotkeys); $missing = @($keys | Where-Object { -not $_.registered -and $_.id -ne 'lock' } | ForEach-Object keys)
Check 'shell-atajos' ($keys.Count -ge 17 -and $missing.Count -eq 0) "$($keys.Count) atajos · cogidos por otro: $($missing -join ', ')"

# Win+número: el primero es la fijada; después, los botones de ventana.
$clock = [Diagnostics.Stopwatch]::StartNew(); Press $WIN, 0x31; $opened = Front $text 15
Check 'win-1-abre' $opened "la aplicación fijada, en $($clock.ElapsedMilliseconds) ms · procesos: $(@(Get-Process TextoLD -ErrorAction SilentlyContinue).Count) · delante: $([K]::FrontExe())"
Start-Sleep -Seconds 1
Press $WIN, 0x31; $min = WaitFor { [K]::IsIconic((Win $text)) } 4; Start-Sleep -Milliseconds 700
Press $WIN, 0x31; $back = (Front $text) -and -not [K]::IsIconic((Win $text))
Check 'win-1-minimiza-y-trae' ($min -and $back) "minimizada: $min · de vuelta: $back"
$two = Start-Process $app -ArgumentList 'TextoDos' -PassThru; [void](Front 'TextoDos' 10); $o = Start-Process $other -ArgumentList 'OtraVentana' -PassThru; [void](Front 'OtraVentana' 10); Start-Sleep -Seconds 2
$seen = @(); foreach ($n in 1..3) { Press $WIN, 0x31; Start-Sleep -Milliseconds 900; $seen += $(if (IsFront $text) { 'uno' } elseif (IsFront 'TextoDos') { 'dos' } else { [K]::FrontExe() }) }
Check 'win-1-pasa-por-sus-ventanas' (($seen -join ' ') -eq 'dos uno dos') ($seen -join ' ')
$buttons = @((State).shell.taskbar.buttons); $at = 0; for ($i = 0; $i -lt $buttons.Count; $i++) { if ($buttons[$i].exe -eq 'OtraLD.exe') { $at = $i + 2 } }
Press $WIN, (0x30 + $at); $ok = Front 'OtraVentana'
Check 'win-numero-de-un-boton' ($at -gt 0 -and $ok) "Win+$at, de $($buttons.Count) botones: $(@($buttons | ForEach-Object exe) -join ' ')"
Stop-Process -Id $two.Id, $o.Id -Force; Start-Sleep -Seconds 1

# Las flechas comparten camino con la tecla sola y con el espacio.
ToFront $text; $was = [K]::Rect((Win $text)); Press $WIN, 0x25; Start-Sleep -Milliseconds 700; $half = [K]::Rect((Win $text)); Press $WIN, 0x28; Start-Sleep -Milliseconds 700; $now = [K]::Rect((Win $text))
Check 'win-flechas' ($half[0] -le 0 -and [math]::Abs($half[2] - 960) -lt 12 -and -not [T]::Seen($director)) "de $($was -join ',') a $($half -join ',') y, hacia abajo, $($now -join ',')"
[void][K]::MoveWindow((Win $text), 300, 200, 800, 500, $true)

# Idioma: sin Explorer, Win+Espacio no lo atendía nadie.
$bad = @(); foreach ($n in 1..4) { ToFront $text; $a = [K]::Layout(); Press $WIN, 0x20; if (-not (WaitFor { [K]::Layout() -ne $a } 4)) { $bad += $n }; Start-Sleep -Milliseconds 900 }
Check 'shell-win-espacio' ($bad.Count -eq 0 -and -not [T]::Seen($director)) "4 cambios, fallan: $($bad -join ' ')"
LanguageCell 'shell-idioma-en-la-barra' $(if ($null -eq (State).shell.quick.volume) { 1776 } else { 1716 })
Shot 'teclado-shell-idioma'

# --- Portapapeles ---
$secret = 'secreto-' + [guid]::NewGuid().ToString('N')
Check 'copia-texto' ((Copied { $clips::SetText('uno') } 1) -and (Copied { $clips::SetText("dos`r`nrenglones") } 2) -and (Copied { $clips::SetText($secret) } 3)) (Clips | ConvertTo-Json -Compress)
Check 'copia-repetida' ((Copied { $clips::SetText('uno') } 3)) 'sube, no se repite'
$bmp = New-Object System.Drawing.Bitmap 320, 200; $g = [System.Drawing.Graphics]::FromImage($bmp); $g.Clear([System.Drawing.Color]::Teal); $g.Dispose()
Check 'copia-imagen' ((Copied { $clips::SetImage($bmp) } 4) -and (Clips).images -eq 1) (Clips | ConvertTo-Json -Compress)
# Lo que hacen los gestores de contraseñas, de las tres formas.
$private = (Clips).private
foreach ($mark in @(@('ExcludeClipboardContentFromMonitorProcessing', 0), @('CanIncludeInClipboardHistory', 0), @('Clipboard Viewer Ignore', 1))) {
    $d = New-Object System.Windows.Forms.DataObject; $d.SetText("clave-$($mark[0])"); $d.SetData($mark[0], (New-Object System.IO.MemoryStream (, [BitConverter]::GetBytes([int]$mark[1]))))
    $clips::SetDataObject($d, $true); $noticed = WaitFor { (Clips).private -gt $private } 5; Start-Sleep -Milliseconds 400
    Check "privado-$($mark[0])" ($noticed -and (Clips).items -eq 4) (Clips | ConvertTo-Json -Compress); $private = (Clips).private
}
$d = New-Object System.Windows.Forms.DataObject; $d.SetText('permitido'); $d.SetData('CanIncludeInClipboardHistory', (New-Object System.IO.MemoryStream (, [BitConverter]::GetBytes([int]1))))
Check 'permitido-si-se-guarda' (Copied { $clips::SetDataObject($d, $true) } 5) (Clips | ConvertTo-Json -Compress)
$clips::SetText('x' * 600000); $big = WaitFor { (Clips).too_big -ge 1 } 5
Check 'demasiado-grande' ($big -and (Clips).items -eq 5) (Clips | ConvertTo-Json -Compress)
Check 'nada-sale-por-la-api' (-not ((State | ConvertTo-Json -Depth 12) -match "$secret|permitido|clave-")) 'solo cuentas'

# Ventana: el orden es permitido, imagen, uno, secreto, dos. Con el teclado se elige y se pega en la de antes.
[K]::Clear((Win $text))
$open = OpenHistory; $r = [K]::Rect((Win $history)); $t = [K]::Rect((Win $text)); Shot 'teclado-portapapeles'
Check 'win-v-abre' $open "a $($r -join ',') · delante $([K]::FrontExe()) · $((Clips).closed) · la ventana de texto, a $($t -join ',')"
Check 'win-v-junto-al-cursor' ([math]::Abs($r[0] - $t[0]) -lt 40 -and $r[1] -gt $t[1] -and $r[1] -lt $t[1] + 90) 'debajo de donde se escribe'
[T]::Tap(0x28); [T]::Tap(0x28); [T]::Tap(0x0D)
$pasted = WaitFor { [K]::Read((Win $text)) -ceq 'uno' } 5
Check 'pega-con-el-teclado' ($pasted -and (IsFront $text) -and -not [T]::Seen($history)) "pegado: $pasted · largo $([K]::Read((Win $text)).Length)"
# Ahora «uno» es el primero. Con el ratón, el segundo («permitido»).
[K]::Clear((Win $text)); $open = OpenHistory; $r = [K]::Rect((Win $history)); [T]::Move($r[0] + 90, $r[1] + 95); [T]::Click($r[0] + 100, $r[1] + 97)
$pasted = WaitFor { [K]::Read((Win $text)) -ceq 'permitido' } 5
Check 'pega-con-el-raton' ($open -and $pasted -and (IsFront $text)) "largo $([K]::Read((Win $text)).Length)"
# La imagen (tercera) vuelve al portapapeles como era.
$open = OpenHistory; [T]::Tap(0x28); [T]::Tap(0x28); [T]::Tap(0x0D)
Rest 1500; $same = $clips::ContainsImage(); $img = $clips::GetImage()
Check 'devuelve-la-imagen' ($open -and $same -and $img.Width -eq 320 -and $img.Height -eq 200 -and $img.GetPixel(100, 100).ToArgb() -eq [System.Drawing.Color]::Teal.ToArgb()) "$($img.Width)x$($img.Height)"
# Cerrar sin pegar: Esc, otra vez Win+V y un clic fuera. Después, borrar uno y todo.
$open = OpenHistory; [T]::Tap(0x1B); $esc = (Gone $history) -and (Front $text)
$again = OpenHistory; Press $WIN, 0x56; $twice = (Gone $history) -and (Front $text)
$third = OpenHistory; [T]::Click(1500, 900); $out1 = Gone $history
Check 'se-cierra' ($open -and $esc -and $again -and $twice -and $third -and $out1) "Esc: $esc · Win+V: $twice · abre: $third, clic fuera: $out1 · $((Clips).closed)"
$n = (Clips).items; $open = OpenHistory; [T]::Tap(0x2E); $one = WaitFor { (Clips).items -eq $n - 1 } 4
[T]::Tap(0x09); [T]::Tap(0x0D); $all = WaitFor { (Clips).items -eq 0 } 4; Start-Sleep -Milliseconds 600; Shot 'teclado-portapapeles-vacio'
Check 'borra-uno-y-todo' ($open -and $one -and $all) "de $n a $($n - 1), y a $((Clips).items)"
[T]::Tap(0x1B); [void](Gone $history)
$found = @(Get-ChildItem $env:LIGHTDESKTOP_DATA_DIR -Recurse -File | Where-Object { Select-String -Path $_.FullName -SimpleMatch $secret -Quiet })
Check 'nada-en-disco' ($found.Count -eq 0) "$(@(Get-ChildItem $env:LIGHTDESKTOP_DATA_DIR -Recurse -File).Count) ficheros mirados"

# --- Captura de una zona ---
ToFront $text; Press $WIN, $SHIFT, 0x53; $up = WaitFor { [T]::Seen($capture) } 6; Start-Sleep -Milliseconds 500; Shot 'teclado-captura'
[T]::Tap(0x1B); $cancel = Gone $capture; $files = @(Get-ChildItem $shots -ErrorAction SilentlyContinue | Where-Object { $shotsBefore -notcontains $_.FullName })
Check 'captura-esc' ($up -and $cancel -and $files.Count -eq 0 -and (Front $text)) "sale: $up · se cancela: $cancel"
$clips::Clear(); Press $WIN, $SHIFT, 0x53; [void](WaitFor { [T]::Seen($capture) } 6); Start-Sleep -Milliseconds 500
[T]::Press(400, 300); [T]::Glide(400, 300, 700, 500); Start-Sleep -Milliseconds 200; Shot 'teclado-captura-zona'; [T]::Release()
$done = Gone $capture; Rest 1500; $done = $done -and $clips::ContainsImage(); $img = $clips::GetImage()
$files = @(Get-ChildItem $shots -ErrorAction SilentlyContinue | Where-Object { $shotsBefore -notcontains $_.FullName })
$size = ''; if ($files.Count) { $f = [System.Drawing.Image]::FromFile($files[0].FullName); $size = "$($f.Width)x$($f.Height)"; $f.Dispose() }
Check 'captura-zona' ($done -and $img.Width -eq 300 -and $img.Height -eq 200 -and $files.Count -eq 1 -and $size -eq '300x200') "portapapeles $($img.Width)x$($img.Height) · fichero $size"
Start-Sleep -Milliseconds 500; Shot 'teclado-captura-aviso'

# --- Un atajo apagado desde Ajustes, sin reiniciar ---
$k = (State).shell.keys; ToFront $text; [K]::WinTap(60); $shown = WaitFor { [T]::Seen($director) } 5; Start-Sleep -Seconds 1; $k2 = (State).shell.keys
ClickUi 1302 38; ClickUi 190 264; ClickUi 380 589
$off = WaitFor { $null -eq (Key 'minimize') } 5; Start-Sleep -Milliseconds 600; Shot 'teclado-ajustes'
[T]::Tap(0x1B); [void](Gone $director); ToFront $text; Press $WIN, 0x4D; Start-Sleep -Seconds 1; $still = -not [K]::IsIconic((Win $text))
Check 'apagar-un-atajo' ($off -and $still -and (Key 'desktop').registered) "Director: $shown (Win bajó $($k2.win_down - $k.win_down), sola $($k2.win_taps - $k.win_taps); $((State).ui.director_ms) ms por dibujo) · Win+M quitado: $off · no minimiza: $still · Win+D sigue: $((Key 'desktop').registered)"

# --- Como estaba ---
Get-Process TextoLD, OtraLD -ErrorAction SilentlyContinue | Stop-Process -Force
Remove-Item $link -ErrorAction SilentlyContinue; @(Get-ChildItem $shots -ErrorAction SilentlyContinue | Where-Object { $shotsBefore -notcontains $_.FullName }) | ForEach-Object { Remove-Item $_.FullName }; if (-not $shotsWas) { Remove-Item $shots -ErrorAction SilentlyContinue }
$clips::Clear(); [void][K]::UnloadKeyboardLayout($es)
Finish
