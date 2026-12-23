# Listas de salto: un programa propio crea una de verdad (tareas, categoría, recientes y anclado) y el
# Director la enseña y abre lo que toca. Del Explorador y el Bloc de notas reales solo se escribe en el
# log lo que ha creado esta prueba.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')

$source = @'
using System; using System.Collections.Generic; using System.IO; using System.Runtime.InteropServices; using System.Threading; using System.Windows; using System.Windows.Shell;
static class P {
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)] static extern void SetCurrentProcessExplicitAppUserModelID(string id);
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)] static extern void SHAddToRecentDocs(uint kind, string path);
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)] static extern void SHCreateItemFromParsingName(string path, IntPtr bind, ref Guid iid, [MarshalAs(UnmanagedType.IUnknown)] out object item);
    [ComImport, Guid("00021401-0000-0000-C000-000000000046")] class Link { }
    [ComImport, Guid("000214F9-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IShellLink {
        void GetPath(IntPtr a, int b, IntPtr c, int d); void GetIDList(out IntPtr a); void SetIDList(IntPtr a); void GetDescription(IntPtr a, int b); void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string a);
        void GetWorkingDirectory(IntPtr a, int b); void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string a); void GetArguments(IntPtr a, int b); void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string a);
        void GetHotkey(out short a); void SetHotkey(short a); void GetShowCmd(out int a); void SetShowCmd(int a); void GetIconLocation(IntPtr a, int b, out int c); void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string a, int b);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string a, int b); void Resolve(IntPtr a, int b); void SetPath([MarshalAs(UnmanagedType.LPWStr)] string a); }
    [StructLayout(LayoutKind.Sequential)] struct Key { public Guid id; public int pid; }
    [StructLayout(LayoutKind.Sequential)] struct Value { public short vt; short a, b, c; public IntPtr p; IntPtr q; }
    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IStore { void GetCount(out int n); void GetAt(int i, out Key k); void GetValue(ref Key k, out Value v); void SetValue(ref Key k, ref Value v); void Commit(); }
    // Sin documentar: solo la usa esta prueba, para anclar algo como lo haría una persona.
    [ComImport, Guid("f0ae1542-f497-484b-a175-a20db09144ba")] class Destinations { }
    [ComImport, Guid("e9c5ef8d-fd41-4f72-ba87-eb03bad5817c"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IDestinations {
        void Initialize([MarshalAs(UnmanagedType.LPWStr)] string id, IntPtr a, IntPtr b); void HasList(out int has); void GetList(int kind, int max, int flags, ref Guid iid, out IntPtr list);
        void AddUsagePoint([MarshalAs(UnmanagedType.IUnknown)] object item); void PinItem([MarshalAs(UnmanagedType.IUnknown)] object item, int index); }

    static void Note(string name, string text) { File.WriteAllText(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, name), text); }
    [STAThread] static void Main(string[] a) {
        string exe = System.Reflection.Assembly.GetExecutingAssembly().Location;
        if (a.Length == 0) { Note("arrancado.txt", ""); return; }
        if (a[0] == "--tarea") { Note("tarea.txt", string.Join("|", a) + "|" + Environment.CurrentDirectory); return; }
        if (a[0] == "--acceso") { // ruta del .lnk, identificador
            var link = (IShellLink)new Link(); link.SetPath(exe);
            if (a.Length > 2) { var store = (IStore)link; var k = new Key { id = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), pid = 5 }; var v = new Value { vt = 31, p = Marshal.StringToCoTaskMemUni(a[2]) }; store.SetValue(ref k, ref v); store.Commit(); }
            ((System.Runtime.InteropServices.ComTypes.IPersistFile)link).Save(a[1], true); return;
        }
        if (a[0] == "--anclar") { // identificador, archivo
            try {
                object item; var iid = new Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe"); SHCreateItemFromParsingName(a[2], IntPtr.Zero, ref iid, out item);
                var list = (IDestinations)new Destinations(); list.Initialize(a[1], IntPtr.Zero, IntPtr.Zero); list.PinItem(item, -1); Note("anclar.txt", "ok");
            } catch (Exception e) { Note("anclar.txt", e.GetType().Name + " " + e.Message); }
            return;
        }
        if (a[0] == "--crear") { // identificador, carpeta, archivos…
            SetCurrentProcessExplicitAppUserModelID(a[1]);
            var app = new Application(); var jump = new JumpList(); jump.ShowRecentCategory = true;
            jump.JumpItems.Add(new JumpTask { Title = "Prueba: nota nueva", Description = "Descripción de la nota", ApplicationPath = exe, Arguments = "--tarea \"ñu y café\"", WorkingDirectory = a[2] });
            jump.JumpItems.Add(new JumpTask());
            jump.JumpItems.Add(new JumpTask { Title = "Prueba: otra tarea", ApplicationPath = exe, Arguments = "--tarea dos", WorkingDirectory = a[2] });
            jump.JumpItems.Add(new JumpTask { Title = "Proyecto de prueba", CustomCategory = "Proyectos", ApplicationPath = exe, Arguments = "--tarea proyecto", WorkingDirectory = a[2] });
            for (int i = 3; i < a.Length; i++) { SHAddToRecentDocs(3, a[i]); Thread.Sleep(300); }
            JumpList.SetJumpList(app, jump); jump.Apply(); Thread.Sleep(800); Note("creado.txt", ""); return;
        }
        Note("abierto.txt", a[0]);
    }
}
'@
$wpf = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\WPF'
$options = @("/lib:$wpf", '/r:PresentationFramework.dll', '/r:PresentationCore.dll', '/r:WindowsBase.dll', '/r:System.Xaml.dll', '/codepage:65001')
$app = BuildApp 'saltos' $source $options
$dir = Split-Path $app
$other = Join-Path (New-Item -ItemType Directory -Force (Join-Path $Out 'otra')).FullName 'saltos-otra.exe'; Copy-Item $app $other
$docs = (New-Item -ItemType Directory -Force (Join-Path $Out 'Documentos de la prueba')).FullName
$files = 'Uno.ldprueba', 'Dos con espacios.ldprueba', 'Tres ñ.ldprueba', 'Borrado.ldprueba', 'Anclado.ldprueba' | ForEach-Object { $f = Join-Path $docs $_; Set-Content -LiteralPath $f 'x'; $f }

# El tipo de archivo lo abre por defecto OTRO programa, pero este también está registrado para él.
$id = 'LightDesktop.Prueba.Saltos'
$classes = 'HKCU:\Software\Classes'
New-Item -Force "$classes\LDPrueba.Saltos\shell\open\command" -Value "`"$app`" `"%1`"" | Out-Null
New-ItemProperty -Force "$classes\LDPrueba.Saltos" -Name AppUserModelID -Value $id | Out-Null
New-Item -Force "$classes\LDPrueba.Otro\shell\open\command" -Value "`"$other`" `"%1`"" | Out-Null
New-Item -Force "$classes\.ldprueba\OpenWithProgids" | Out-Null
Set-Item "$classes\.ldprueba" 'LDPrueba.Otro'
New-ItemProperty -Force "$classes\.ldprueba\OpenWithProgids" -Name 'LDPrueba.Saltos' -Value '' | Out-Null
Add-Type 'using System; using System.Runtime.InteropServices; public static class N { [DllImport("shell32.dll")] public static extern void SHChangeNotify(int e, int f, IntPtr a, IntPtr b); }'
[N]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)

$programs = [Environment]::GetFolderPath('Programs')
Start-Process $app -ArgumentList '--acceso', "`"$programs\Saltarina.lnk`"", $id -Wait
Start-Process $other -ArgumentList '--acceso', "`"$programs\Brincadora.lnk`"" -Wait
Start-Process $app -ArgumentList (@('--crear', $id, "`"$docs`"") + ($files[0..3] | ForEach-Object { "`"$_`"" })) -Wait
# La otra se pone al arrancar un identificador que no consta en su acceso directo (como algunos programas grandes).
Start-Process $other -ArgumentList '--crear', 'LightDesktop.Prueba.Escondida', "`"$docs`"" -Wait
Check 'el programa de prueba crea su lista' ((Test-Path "$dir\creado.txt") -and (Test-Path "$Out\otra\creado.txt"))
Start-Process $app -ArgumentList '--anclar', $id, "`"$($files[4])`"" -Wait
Dato 'anclar' (Get-Content "$dir\anclar.txt" -Raw)
Remove-Item -LiteralPath $files[3]
Start-Sleep -Seconds 3

function JumpList([string]$what) {
    $file = Join-Path $Out 'lista.json'
    $p = Start-Process $Exe -ArgumentList '--jump-list', "`"$what`"" -RedirectStandardOutput $file -NoNewWindow -PassThru; $null = $p.Handle
    if (-not $p.WaitForExit(60000)) { $p.Kill(); return $null }
    $text = Get-Content $file -Raw -Encoding utf8; Remove-Item $file
    if ($p.ExitCode -ne 0) { return $null }
    $text | ConvertFrom-Json
}
function Items($list, [string]$section) { @(($list.sections | Where-Object title -eq $section).items) }

$list = JumpList 'Saltarina'
Dato 'lista propia' $list
Check 'encuentra la aplicación por su acceso directo' ($list.app -eq $id -and $list.program -eq $app)
Check 'tareas en su orden, sin el separador' ((@($list.tasks.title) -join '|') -eq 'Prueba: nota nueva|Prueba: otra tarea' -and $list.tasks[0].detail -eq 'Descripción de la nota')
Check 'categoría propia' ((Items $list 'Proyectos').title -eq 'Proyecto de prueba')
$recent = @((Items $list 'Recientes').title)
Check 'recientes, sin el borrado' (($recent -join '|') -eq 'Tres ñ.ldprueba|Dos con espacios.ldprueba|Uno.ldprueba') ($recent -join '|')
Check 'anclado' ((Items $list 'Anclados').title -eq 'Anclado.ldprueba')
$hidden = JumpList 'Brincadora'
Check 'encuentra la lista de un programa con identificador escondido' (@($hidden.tasks).Count -eq 2) ("{0} ms" -f $hidden.ms)

# Con los recientes apagados en Windows no salen; lo anclado y las tareas, sí.
$advanced = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'
$before = (Get-ItemProperty $advanced -ErrorAction SilentlyContinue).Start_TrackDocs
Set-ItemProperty $advanced Start_TrackDocs 0 -Type DWord
$off = JumpList 'Saltarina'
Check 'con los recientes apagados no salen' (@($off.tasks).Count -eq 2 -and -not (Items $off 'Recientes') -and -not (Items $off 'Proyectos')) ((@($off.sections.title) -join '|'))
if ($null -eq $before) { Remove-ItemProperty $advanced Start_TrackDocs } else { Set-ItemProperty $advanced Start_TrackDocs $before -Type DWord }

# Los de verdad. Del contenido, solo lo de esta prueba.
$mine = { param($list) @($list.sections.items | Where-Object { $_.detail -and $_.detail.StartsWith($Out, 'OrdinalIgnoreCase') } | ForEach-Object title) }
$folder = (New-Item -ItemType Directory -Force (Join-Path $Out 'Carpeta de la prueba')).FullName
1..6 | ForEach-Object { Start-Process explorer.exe "`"$folder`""; Start-Sleep -Milliseconds 1200 }
$pin = (New-Item -ItemType Directory -Force (Join-Path $Out 'Carpeta anclada')).FullName
Start-Process $app -ArgumentList '--anclar', 'Microsoft.Windows.Explorer', "`"$pin`"" -Wait
$note = Join-Path $docs 'Nota de la prueba.txt'; Set-Content -LiteralPath $note 'hola'
Invoke-Item -LiteralPath $note; Start-Sleep -Seconds 4
$explorer = JumpList 'Microsoft.Windows.Explorer'
Dato 'Explorador' @{ app = $explorer.app; ms = $explorer.ms; secciones = @($explorer.sections | ForEach-Object { "$($_.title): $(@($_.items).Count)" }); de_la_prueba = @(& $mine $explorer) }
Check 'Explorador: la carpeta anclada sale' ((& $mine $explorer) -contains 'Carpeta anclada')
$notepad = JumpList 'Notepad'
Dato 'Bloc de notas' @{ app = $notepad.app; ms = $notepad.ms; secciones = @($notepad.sections | ForEach-Object { "$($_.title): $(@($_.items).Count)" }); de_la_prueba = @(& $mine $notepad) }
Check 'Bloc de notas: la nota abierta sale' ((& $mine $notepad) -contains 'Nota de la prueba.txt')
# Los navegadores escriben sus tareas al arrancar. Los títulos son del programa, no de nadie.
foreach ($name in 'Google Chrome', 'Microsoft Edge', 'Firefox') {
    $path = @{ 'Google Chrome' = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"; 'Microsoft Edge' = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"; 'Firefox' = "$env:ProgramFiles\Mozilla Firefox\firefox.exe" }[$name]
    if (-not (Test-Path $path)) { Dato $name 'no está'; continue }
    $options = if ($name -eq 'Firefox') { @('about:blank') } else { @('--no-first-run', '--no-default-browser-check', 'about:blank') }
    Start-Process $path -ArgumentList $options
    $l = $null; $has = WaitFor { $script:l = JumpList $name; [bool]@($script:l.tasks)[0] } $(if ($name -eq 'Firefox') { 4 } else { 20 })
    Dato $name @{ app = $script:l.app; programa = $script:l.program; tareas = @($script:l.tasks | ForEach-Object title); secciones = @($script:l.sections | ForEach-Object { "$($_.title): $(@($_.items).Count)" }); ms = $script:l.ms }
    if ($name -ne 'Firefox') { Check "$name`: tiene sus tareas" $has }
    Get-Process ([IO.Path]::GetFileNameWithoutExtension($path)) -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
}
Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force

# Un fichero roto: menos cosas, pero sin caerse.
$custom = Get-ChildItem "$env:APPDATA\Microsoft\Windows\Recent\CustomDestinations" -Filter '*.customDestinations-ms' | Where-Object { [Text.Encoding]::Unicode.GetString([IO.File]::ReadAllBytes($_.FullName)).Contains('saltos') -or [Text.Encoding]::Unicode.GetString([IO.File]::ReadAllBytes($_.FullName), 1, (($_.Length - 1) -band -2)).Contains('saltos') }
Dato 'ficheros de la prueba' @($custom).Count
$target = $custom | Sort-Object Length -Descending | Select-Object -First 1
if ($target) {
    $good = [IO.File]::ReadAllBytes($target.FullName)
    $bad = $good.Clone(); for ($i = 40; $i -lt $bad.Length; $i += 7) { $bad[$i] = 0xFF }; [IO.File]::WriteAllBytes($target.FullName, $bad)
    $a = JumpList 'Saltarina'; [IO.File]::WriteAllBytes($target.FullName, $good[0..([int]($good.Length / 2))]); $b = JumpList 'Saltarina'
    [IO.File]::WriteAllBytes($target.FullName, $good)
    Check 'un fichero roto no lo tumba' ($null -ne $a -and $null -ne $b) ("tareas: {0} y {1}" -f @($a.tasks).Count, @($b.tasks).Count)
}

# Cuántos píxeles claros hay en la segunda fila del menú: la primera cae sobre el borde de la ficha, que ya
# es claro con el ratón encima, y daba por visto un menú que aún no estaba.
function Ink() {
    $bmp = New-Object System.Drawing.Bitmap 60, 20; $g = [System.Drawing.Graphics]::FromImage($bmp); $n = 0
    try { $g.CopyFromScreen(395, 326, 0, 0, $bmp.Size); for ($x = 0; $x -lt 60; $x++) { for ($y = 0; $y -lt 20; $y++) { if ($bmp.GetPixel($x, $y).G -gt 120) { $n++ } } } } finally { $g.Dispose(); $bmp.Dispose() }
    $n
}

# ¿Ha terminado la búsqueda? Se pregunta como un lector de pantalla.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
function Found() {
    try {
        $root = [System.Windows.Automation.AutomationElement]::FromHandle([T]::ByTitle('LightDesktop Director'))
        [bool]($root.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.Name -like '1 resultado*' })
    } catch { $false }
}

# En el Director, con el ratón. Las filas del menú son de 36 puntos y un título de sección suma 35.
function OpenMenu([string]$shot) {
    Remove-Item "$dir\tarea.txt", "$dir\abierto.txt", "$Out\otra\abierto.txt" -ErrorAction SilentlyContinue
    # Sin gráfica un fotograma puede tardar más de un segundo: cada paso, cuando se haya dibujado el
    # anterior. Con el Director aún sin salir, el clic del buscador caería en la barra.
    $f = (State).ui.director_frames
    Invoke-RestMethod "http://127.0.0.1:$(Port)/api/open" -Method Post -ContentType 'application/json' -Body '{"tab":"library"}' | Out-Null
    [void](WaitFor { [T]::Seen('LightDesktop Director') -and (State).ui.director_frames -gt $f + 2 } 30); Start-Sleep -Seconds 3
    $f = (State).ui.director_frames; [T]::Click(1650, 38); [void](WaitFor { (State).ui.director_frames -gt $f + 2 } 8); Start-Sleep -Seconds 1
    $f = (State).ui.director_frames; [System.Windows.Forms.SendKeys]::SendWait('Saltarina')
    # Contar fotogramas no basta: en una máquina lenta pueden ser de antes de lo escrito.
    if (-not (WaitFor { Found } 30)) { Write-Host 'no sale el resultado de la búsqueda' }
    [void](WaitFor { (Ink) -le 40 } 10); Start-Sleep -Seconds 1
    $frames = (State).ui.director_frames
    [T]::RightClick(386, 240); $clicked = [Diagnostics.Stopwatch]::StartNew()
    # Cuándo se ve, sin preguntar nada a LightDesktop: una consulta podría despertarlo y tapar un fallo.
    # Donde va el menú, el fondo es liso; con él, hay letras.
    $seen = $false
    while (-not $seen -and $clicked.ElapsedMilliseconds -lt 20000) { $seen = (Ink) -gt 40; if (-not $seen) { Start-Sleep -Milliseconds 50 } }
    $ms = $clicked.ElapsedMilliseconds; $ui = (State).ui
    Dato "dibujar $shot" @{ se_ve_a_los_ms = $ms; fotogramas = $ui.director_frames - $frames; ultimo_ms = $ui.director_ms; sin_grafica = $ui.software_drawing }
    Check "el menú se ve ($shot)" $seen
    Start-Sleep -Milliseconds 700
    Shot $shot; Picture $shot
}
# El trozo de la captura donde está el menú, pequeño y dentro del log: los artefactos no siempre se pueden bajar.
function Picture([string]$name) {
    try {
        $all = [System.Drawing.Image]::FromFile((Join-Path $Out "$name.png")); $cut = New-Object System.Drawing.Bitmap 900, 700; $g = [System.Drawing.Graphics]::FromImage($cut)
        $g.DrawImage($all, 0, 0, (New-Object System.Drawing.Rectangle 0, 80, 900, 700), 'Pixel'); $memory = New-Object IO.MemoryStream; $cut.Save($memory, [System.Drawing.Imaging.ImageFormat]::Jpeg)
        $text = [Convert]::ToBase64String($memory.ToArray()); for ($i = 0; $i -lt $text.Length; $i += 4000) { Write-Host "[IMAGEN $name] $($text.Substring($i, [Math]::Min(4000, $text.Length - $i)))" }
        $g.Dispose(); $all.Dispose()
    } catch { Write-Host "sin imagen: $_" }
}
function RowOf($list, [string]$title) {
    $y = 240 + 23
    foreach ($t in $list.tasks) { $y += 36; if ($t.title -eq $title) { return $y } }
    foreach ($s in $list.sections) { $y += 35; foreach ($i in $s.items) { $y += 36; if ($i.title -eq $title) { return $y } } }
    return $y
}
function TryMenu([string]$suffix) {
    $reads = (State).jump_lists.reads
    OpenMenu "menu$suffix"
    $stats = (State).jump_lists
    Dato "menú$suffix" $stats
    Check "el menú lee la lista$suffix" ($stats.reads -gt $reads -and $stats.last_items -ge 6)
    $now = JumpList 'Saltarina'
    [T]::Click(440, (RowOf $now 'Prueba: nota nueva'))
    $ran = WaitFor { Test-Path "$dir\tarea.txt" } 15; Start-Sleep -Milliseconds 300
    $said = if ($ran) { Get-Content "$dir\tarea.txt" -Raw } else { '' }
    Check "una tarea se abre con sus argumentos y su carpeta$suffix" ($said -eq "--tarea|ñu y café|$docs") $said
    OpenMenu "menu-archivo$suffix"
    [T]::Click(440, (RowOf $now 'Dos con espacios.ldprueba'))
    $opened = WaitFor { (Test-Path "$dir\abierto.txt") -or (Test-Path "$Out\otra\abierto.txt") } 15; Start-Sleep -Milliseconds 300
    $said = if (Test-Path "$dir\abierto.txt") { Get-Content "$dir\abierto.txt" -Raw } else { '' }
    Shot "despues$suffix"; Picture "despues$suffix"
    Check "un reciente se abre con su aplicación, no con la predeterminada$suffix" ($said -eq $files[1] -and -not (Test-Path "$Out\otra\abierto.txt")) $said
}
StartLightDesktop
TryMenu ''
$raw = State | ConvertTo-Json -Depth 12
Check 'la API solo cuenta' (-not $raw.Contains('.ldprueba') -and -not $raw.Contains('nota nueva'))
StartLightDesktop -Shell
TryMenu '-sin-explorer'
Remove-Item "$programs\Saltarina.lnk", "$programs\Brincadora.lnk" -ErrorAction SilentlyContinue
Finish
