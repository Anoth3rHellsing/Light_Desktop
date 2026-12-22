# Los botones de ventanas de la barra: agrupar, ordenar arrastrando, elegir en las miniaturas y
# parar un archivo encima para traer la ventana. Todo con el ratón de verdad.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Threading;
public static class M {
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
    public static void MiddleClick() { mouse_event(0x20, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(60); mouse_event(0x40, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(200); }
}
"@
# Abre las ventanas que se le pidan; todas aceptan archivos y apuntan lo que les llega.
$source = @'
using System; using System.Drawing; using System.IO; using System.Windows.Forms;
static class P {
    static int open = 0;
    [STAThread] static void Main(string[] a) {
        string name = a[0]; int first = int.Parse(a[1]), count = int.Parse(a[2]); string log = a[3];
        for (int i = first; i < first + count; i++) {
            string title = name + " " + i;
            Form f = new Form { Text = title, StartPosition = FormStartPosition.Manual, Location = new Point(560 + i * 24, 300 + i * 16), Size = new Size(640, 420), AllowDrop = true, BackColor = Color.FromArgb(40 + i * 12 % 200, 90, name == "alfa" ? 160 : 60) };
            f.DragEnter += (s, e) => { e.Effect = DragDropEffects.Copy; };
            f.DragDrop += (s, e) => { File.AppendAllText(log, title + "|" + Path.GetFileName(((string[])e.Data.GetData(DataFormats.FileDrop))[0]) + "\n"); };
            f.FormClosed += (s, e) => { if (--open == 0) Application.Exit(); };
            open++; f.Show();
        }
        Application.Run();
    }
}
'@
# Al pulsar en ella empieza a arrastrar un archivo, y apunta cómo ha acabado.
$dragger = @'
using System; using System.Drawing; using System.IO; using System.Windows.Forms;
static class P {
    static string last = "";
    static string T() { return ((long)(DateTime.UtcNow - new DateTime(1970, 1, 1)).TotalMilliseconds % 1000000).ToString(); }
    [STAThread] static void Main(string[] a) {
        Form f = new Form { Text = "origen", StartPosition = FormStartPosition.Manual, Location = new Point(40, 700), Size = new Size(300, 220), BackColor = Color.DarkOrange };
        f.GiveFeedback += (s, e) => { if (last != e.Effect.ToString()) { last = e.Effect.ToString(); File.AppendAllText(a[1] + ".log", T() + " efecto " + last + " en " + Cursor.Position + "\n"); } };
        f.QueryContinueDrag += (s, e) => { if (e.Action != DragAction.Continue || e.KeyState == 0) File.AppendAllText(a[1] + ".log", T() + " " + e.Action + " teclas " + e.KeyState + " en " + Cursor.Position + "\n"); };
        f.MouseDown += (s, e) => {
            DataObject data = new DataObject(DataFormats.FileDrop, new string[] { a[0] });
            File.AppendAllText(a[1] + ".log", T() + " empieza\n"); last = "";
            DragDropEffects end = f.DoDragDrop(data, DragDropEffects.Copy | DragDropEffects.Move);
            File.AppendAllText(a[1] + ".log", T() + " acaba " + end + " en " + Cursor.Position + "\n");
            File.AppendAllText(a[1], end + "\n");
        };
        Application.Run(f);
    }
}
'@
$alfa = BuildApp 'alfa' $source; $beta = BuildApp 'beta' $source; $origen = BuildApp 'origen' $dragger
$log = Join-Path $Out 'recibido.txt'; $ends = Join-Path $Out 'arrastres.txt'; $file = Join-Path $Out 'nota.txt'
Set-Content $file 'hola'; Set-Content $log '' -NoNewline; Set-Content $ends '' -NoNewline
function Hwnd([string]$title) { [long][T]::ByTitle($title) }
function Front() { [long][T]::GetForegroundWindow() }
function Buttons() { @((State).shell.taskbar.buttons) }
function Cards() { @((State).shell.taskbar.cards) }
function ButtonOf([long]$hwnd) { Buttons | Where-Object { $_.windows -contains $hwnd } | Select-Object -First 1 }
function Middle($rect) { , @([int](($rect[0] + $rect[2]) / 2), [int](($rect[1] + $rect[3]) / 2)) }
# Los programas de la prueba, en el orden de la barra.
function Order() { (Buttons | Where-Object { $_.exe -in 'alfa.exe', 'beta.exe', 'origen.exe' } | ForEach-Object { '{0}×{1}' -f ($_.exe -replace '\.exe', ''), $_.windows.Count }) -join ' ' }
function OpenApp([string]$exe, [int]$first, [int]$count) {
    $name = [IO.Path]::GetFileNameWithoutExtension($exe)
    Start-Process $exe -ArgumentList $name, $first, $count, "`"$log`""
    [void](WaitFor { (Hwnd "$name $($first + $count - 1)") -ne 0 -and (ButtonOf (Hwnd "$name $($first + $count - 1)")) } 10)
}
# Lo que tarda la barra en responder: del ratón sobre un botón a su miniatura (0,4 s son de espera).
# Recién arrancado y sin gráfica puede tardar segundos: se deja que se calme antes de medir nada.
function Settle([string]$when) {
    $times = @()
    for ($i = 0; $i -lt 15; $i++) {
        $b = Middle (Buttons | Select-Object -Last 1).rect
        [T]::Move(960, 900); [void](WaitFor { @(Cards).Count -eq 0 } 5); Start-Sleep -Milliseconds 400
        # Un píxel más allá cada vez: al mismo punto exacto no se avisa de que el ratón ha entrado.
        $clock = [Diagnostics.Stopwatch]::StartNew(); [T]::Move($b[0] + $i, $b[1])
        while (@(Cards).Count -eq 0 -and $clock.ElapsedMilliseconds -lt 8000) { Start-Sleep -Milliseconds 30 }
        $times += $clock.ElapsedMilliseconds
        if ($times[-1] -lt 750 -and $times.Count -gt 1 -and $times[-2] -lt 750) { break }
    }
    [T]::Move(960, 900); Start-Sleep -Milliseconds 700
    & 'Data' "respuesta ($when)" ("{0} ms · equipo al {1} %" -f ($times -join ', '), [int](Get-CimInstance Win32_Processor | Measure-Object LoadPercentage -Average).Average)
}
function DropLine() { @(Get-Content $log | Where-Object { $_ }) | Select-Object -Last 1 }

StartLightDesktop
OpenApp $alfa 1 1; OpenApp $beta 1 1; OpenApp $alfa 2 1
Start-Process $origen -ArgumentList "`"$file`"", "`"$ends`""; [void](WaitFor { (Hwnd 'origen') -ne 0 -and (ButtonOf (Hwnd 'origen')) } 10)
& 'Data' 'botones' (Order)
Settle 'al arrancar'
Check 'juntas' ((Order) -match 'alfa×1 alfa×1 beta×1') (Order)

# --- Clic normal: trae, minimiza y vuelve ---
$one = Hwnd 'alfa 1'; $at = Middle (ButtonOf $one).rect
[T]::Click($at[0], $at[1]); $came = WaitFor { (Front) -eq $one } 4
[T]::Click($at[0], $at[1]); $down = WaitFor { [M]::IsIconic([IntPtr]$one) } 4
[T]::Click($at[0], $at[1]); $back = WaitFor { (Front) -eq $one -and -not [M]::IsIconic([IntPtr]$one) } 4
Check 'clic' ($came -and $down -and $back) "la trae: $came · la minimiza: $down · la devuelve: $back"

# --- Arrastrar un botón ---
$before = Front
$from = Middle (ButtonOf (Hwnd 'beta 1')).rect; $to = Middle (ButtonOf $one).rect
$frames = (State).ui.frames
[T]::Press($from[0], $from[1]); [T]::Glide($from[0], $from[1], $to[0] - 20, $to[1]); Start-Sleep -Milliseconds 300; Shot 'arrastrando'; $frames = (State).ui.frames - $frames; [T]::Release()
$moved = WaitFor { (Order) -match '^beta×1 alfa×1 alfa×1' } 4
Check 'ordenar' ($moved -and (Front) -eq $before) ("{0} · la ventana de delante no cambia: {1} · fotogramas: {2}" -f (Order), ((Front) -eq $before), $frames)
$from = Middle (ButtonOf (Hwnd 'alfa 2')).rect; $to = Middle (ButtonOf $one).rect
[T]::Press($from[0], $from[1]); [T]::Glide($from[0], $from[1], $to[0] - 10, $to[1]); [T]::Release(); Start-Sleep -Milliseconds 600
$inside = (ButtonOf (Hwnd 'alfa 2')).rect[0] -lt (ButtonOf $one).rect[0]
Check 'ordenar-dentro' $inside (Order)
OpenApp $beta 2 1
Check 'orden-se-mantiene' ((Order) -match '^beta×1 beta×1 alfa×1 alfa×1') (Order)

# --- Clic central: cierra ---
$two = Hwnd 'beta 2'; $at = Middle (ButtonOf $two).rect; [T]::Move($at[0], $at[1]); [M]::MiddleClick()
Check 'clic-central' (WaitFor { -not [M]::IsWindow([IntPtr]$two) } 5)

# --- Un archivo parado sobre un botón ---
$home0 = @(190, 830)
function Trace() { (State).shell.taskbar.drag | ForEach-Object { & 'Data' 'barra' $_ }; Get-Content "$ends.log" | ForEach-Object { & 'Data' 'origen' $_ }; Set-Content "$ends.log" '' -NoNewline }
function DragTo([int[]]$button, [scriptblock]$then) {
    [T]::Move($home0[0], $home0[1]); [T]::Press($home0[0], $home0[1]); [T]::Glide($home0[0], $home0[1], $button[0], $button[1])
    & $then
}
$target = Hwnd 'beta 1'; $at = Middle (ButtonOf $target).rect
[void][T]::SetForegroundWindow([IntPtr](Hwnd 'alfa 1')); Start-Sleep -Milliseconds 500
DragTo $at {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $script:dragged = WaitFor { (Front) -eq $target } 5; $script:took = $clock.ElapsedMilliseconds
    Shot 'archivo-sobre-boton'
    [T]::Glide($at[0], $at[1], 900, 560); Start-Sleep -Milliseconds 300; [T]::Release()
}
$got = WaitFor { (DropLine) -eq 'beta 1|nota.txt' } 5
Trace
Check 'archivo-sobre-boton' ($dragged -and $got) "al frente: $dragged ($took ms desde que llega) · recibido: $(DropLine)"

# --- Soltarlo en la propia barra no es nada ---
[void](WaitFor { @(Get-Content $ends).Count -ge 1 } 5); $count = @(Get-Content $ends).Count
DragTo $at { Start-Sleep -Milliseconds 150; [T]::Release(); [T]::Move($at[0] + 2, $at[1]) }
[void](WaitFor { @(Get-Content $ends).Count -gt $count } 5)
$end = @(Get-Content $ends) | Select-Object -Skip $count
Trace
Check 'soltar-en-la-barra' ("$end" -eq 'None' -and (Test-Path $file)) "el origen recibe: $end"

# --- Muchas ventanas: la aplicación, en un botón ---
[T]::Move(960, 900)
OpenApp $alfa 3 8
$merged = ButtonOf (Hwnd 'alfa 1')
Check 'fundidas' ($merged.windows.Count -eq 10) (Order)
$at = Middle $merged.rect
function PickFrom([string]$title, [string]$shot) {
    $script:cards = 0; $script:alive = $true
    [T]::Move($at[0], $at[1]); [void](WaitFor { @(Cards).Count -ge 2 } 4); Start-Sleep -Milliseconds 700
    $all = Cards; $script:cards = $all.Count; $script:previews = (State).shell.switcher.previews
    Shot $shot
    $c = Middle ($all | Where-Object { $_.window -eq (Hwnd $title) }).rect
    # Despacio, cruzando el hueco y rozando los botones de al lado.
    [T]::Glide($at[0], $at[1], $c[0], $c[1]); Start-Sleep -Milliseconds 900
    $script:alive = @(Cards).Count -eq $all.Count
    [T]::Click($c[0], $c[1])
    $script:picked = WaitFor { (Front) -eq (Hwnd $title) } 4
    $script:gone = WaitFor { @(Cards).Count -eq 0 -and -not [T]::Seen('LightDesktop Miniatura') } 4
}
PickFrom 'alfa 4' 'miniaturas-del-grupo'
Check 'miniaturas' ($cards -eq 10 -and $previews -ge 9 -and $alive -and $picked -and $gone) "a la vista: $cards ($previews imágenes) · aguantan el viaje: $alive · clic la trae: $picked · se van: $gone"

# Clic en el fundido: la lista, y otro la quita. No minimiza ni trae nada.
[T]::Move(960, 900); Start-Sleep -Milliseconds 600; $before = Front
[T]::Click($at[0], $at[1]); $opened = WaitFor { @(Cards).Count -eq 10 } 2
[T]::Click($at[0], $at[1]); $closed = WaitFor { @(Cards).Count -eq 0 } 2
Check 'clic-fundido' ($opened -and $closed -and (Front) -eq $before) "abre: $opened · cierra: $closed"

# Una app fundida se mueve entera.
$from = $at; $to = Middle (ButtonOf (Hwnd 'origen')).rect
[T]::Press($from[0], $from[1]); [T]::Glide($from[0], $from[1], $to[0], $to[1]); [T]::Release()
Check 'mover-fundido' (WaitFor { (Order) -match '^beta×1 origen×1 alfa×10' } 4) (Order)

# Con un archivo: el botón enseña las miniaturas y pararse en una la trae.
function FileToGroup([string]$title, [string]$name) {
    $script:at = Middle (ButtonOf (Hwnd $title)).rect; $target = Hwnd $title
    [T]::Move(960, 900); [void][T]::SetForegroundWindow([IntPtr](Hwnd 'origen')); Start-Sleep -Milliseconds 600
    DragTo $at {
        [void](WaitFor { @(Cards).Count -ge 2 } 4); Start-Sleep -Milliseconds 300
        $c = Middle (Cards | Where-Object { $_.window -eq $target }).rect
        [T]::Glide($at[0], $at[1], $c[0], $c[1]); $script:dragged = WaitFor { (Front) -eq $target } 4
        Shot $name
        [T]::Glide($c[0], $c[1], 1000, 600); Start-Sleep -Milliseconds 600; [T]::Release()
    }
    $got = WaitFor { (DropLine) -eq "$title|nota.txt" } 5
Trace
    Check $name ($dragged -and $got) "al frente: $dragged · recibido: $(DropLine)"
}
FileToGroup 'alfa 6' 'archivo-sobre-grupo'
& 'Data' 'arrastres' (@(Get-Content $ends) -join ' ')

# --- Lo mismo como shell, lo justo ---
StartLightDesktop -Shell
[void](WaitFor { ButtonOf (Hwnd 'alfa 1') } 10)
Settle 'como shell'
$at = Middle (ButtonOf (Hwnd 'alfa 1')).rect
PickFrom 'alfa 8' 'shell-miniaturas'
Check 'shell-miniaturas' ($cards -eq 10 -and $alive -and $picked -and $gone) "a la vista: $cards ($previews imágenes) · aguantan: $alive · clic la trae: $picked · se van: $gone"
FileToGroup 'alfa 3' 'shell-archivo-sobre-grupo'
Get-Process alfa, beta, origen -ErrorAction SilentlyContinue | Stop-Process -Force
Finish
