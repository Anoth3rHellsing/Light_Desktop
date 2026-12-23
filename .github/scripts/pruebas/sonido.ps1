# El sonido con una tarjeta de verdad (virtual: ver `../virtuales.ps1`): el volumen y el silencio se
# cambian desde la barra y el panel, y lo que cambie otro programa llega solo; el volumen de cada
# aplicación con una que suena, y quedarse sin salida y recuperarla.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
. (Join-Path $PSScriptRoot '..\virtuales.ps1')
[Screens]::Exact()
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class A {
    [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class Enumerator { }
    [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IEnumerator { void EnumAudioEndpoints(int flow, uint mask, out ICollection all); void GetDefaultAudioEndpoint(int flow, int role, out IDevice device); }
    [ComImport, Guid("0BD7A1BE-7A1A-44DB-8397-CC5392387B5E"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface ICollection { void GetCount(out uint n); void Item(uint i, out IDevice device); }
    [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IDevice { void Activate(ref Guid iid, uint ctx, IntPtr p, [MarshalAs(UnmanagedType.IUnknown)] out object o); void OpenPropertyStore(uint a, out IntPtr s); void GetId([MarshalAs(UnmanagedType.LPWStr)] out string id); }
    [ComImport, Guid("5CDF2C82-841E-4546-9722-0CF74078229A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IVolume {
        void Register(IntPtr c); void Unregister(IntPtr c); void GetChannelCount(out uint n); void SetLevel(float db, IntPtr ctx); void SetScalar(float v, IntPtr ctx); void GetLevel(out float db); void GetScalar(out float v);
        void SetChannelLevel(uint c, float db, IntPtr ctx); void SetChannelScalar(uint c, float v, IntPtr ctx); void GetChannelLevel(uint c, out float db); void GetChannelScalar(uint c, out float v);
        void SetMute([MarshalAs(UnmanagedType.Bool)] bool on, IntPtr ctx); void GetMute([MarshalAs(UnmanagedType.Bool)] out bool on);
    }
    [ComImport, Guid("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IManager { void A(IntPtr a, int b, out IntPtr c); void B(IntPtr a, int b, out IntPtr c); void GetSessionEnumerator(out ISessions s); }
    [ComImport, Guid("E2F5BB11-0570-40CA-ACDD-3AA01277DEE8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface ISessions { void GetCount(out int n); void GetSession(int i, [MarshalAs(UnmanagedType.IUnknown)] out object s); }
    [ComImport, Guid("BFB7FF88-7239-4FC9-8FA2-07C950BE9C6D"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface ISession { void GetState(out int s); void a(IntPtr p); void b(IntPtr p, IntPtr q); void c(IntPtr p); void d(IntPtr p, IntPtr q); void e(IntPtr p); void f(IntPtr p, IntPtr q); void g(IntPtr p); void h(IntPtr p); void i(IntPtr p); void j(IntPtr p); void GetProcessId(out uint pid); }
    [ComImport, Guid("87CE5498-68D6-44E5-9215-6DA47EF883D8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface ISimple { void Set(float v, IntPtr ctx); void Get(out float v); void SetMute([MarshalAs(UnmanagedType.Bool)] bool on, IntPtr ctx); void GetMute([MarshalAs(UnmanagedType.Bool)] out bool on); }
    [ComImport, Guid("870AF99C-171D-4F9E-AF0D-E63DF40C2BC9")] class Policy { }
    [ComImport, Guid("F8679F50-850A-41CF-9C72-430F290290C8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IPolicy { void a(); void b(); void c(); void d(); void e(); void f(); void g(); void h(); void i(); void j(); void SetDefault([MarshalAs(UnmanagedType.LPWStr)] string id, int role); void SetVisible([MarshalAs(UnmanagedType.LPWStr)] string id, int on); }
    static T Open<T>(IDevice d) { object o; var id = typeof(T).GUID; d.Activate(ref id, 23, IntPtr.Zero, out o); return (T)o; }
    static IDevice Default() { IDevice d; ((IEnumerator)new Enumerator()).GetDefaultAudioEndpoint(0, 1, out d); return d; }
    static string Id(IDevice d) { string id; d.GetId(out id); return id; }
    // El dispositivo de salida, o vacío si no hay.
    public static string Output() { try { return Id(Default()); } catch { return ""; } }
    public static string[] Outputs() { ICollection all; ((IEnumerator)new Enumerator()).EnumAudioEndpoints(0, 1, out all); uint n; all.GetCount(out n); var list = new List<string>(); for (uint i = 0; i < n; i++) { IDevice d; all.Item(i, out d); list.Add(Id(d)); } return list.ToArray(); }
    public static void Choose(string id) { var p = (IPolicy)new Policy(); for (int role = 0; role < 3; role++) p.SetDefault(id, role); }
    // Lo que hace «Deshabilitar» en el panel de sonido de Windows.
    public static void Enable(string id, bool on) { ((IPolicy)new Policy()).SetVisible(id, on ? 1 : 0); }
    // Como lo haría otro programa.
    public static int Level() { float v; Open<IVolume>(Default()).GetScalar(out v); return (int)Math.Round(v * 100); }
    public static void Level(int percent) { Open<IVolume>(Default()).SetScalar(percent / 100f, IntPtr.Zero); }
    public static bool Mute() { bool on; Open<IVolume>(Default()).GetMute(out on); return on; }
    public static void Mute(bool on) { Open<IVolume>(Default()).SetMute(on, IntPtr.Zero); }
    static ISimple Of(int pid) {
        ISessions all; Open<IManager>(Default()).GetSessionEnumerator(out all); int n; all.GetCount(out n);
        for (int i = 0; i < n; i++) { object s; all.GetSession(i, out s); uint own; try { ((ISession)s).GetProcessId(out own); } catch { continue; } if (own == pid) return (ISimple)s; }
        return null;
    }
    // -1 si ese programa no suena; en silencio, con signo menos y uno menos: -(nivel) - 1.
    public static string App(int pid) { var s = Of(pid); if (s == null) return ""; float v; bool on; s.Get(out v); s.GetMute(out on); return Math.Round(v * 100) + (on ? " en silencio" : ""); }
    public static void App(int pid, int percent) { Of(pid).Set(percent / 100f, IntPtr.Zero); }
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int x, int y, int data, UIntPtr extra);
    public static void Wheel(int notches) { mouse_event(0x800, 0, 0, notches * 120, UIntPtr.Zero); }
}
"@
function Done() { if ($tone) { Stop-Process -Id $tone.Id -Force -ErrorAction SilentlyContinue }; CloseLightDesktop; RemoveSoundCard; Finish }
$ready = $false; $tone = $null
try { $ready = (AddSoundCard) -and (WaitFor { [A]::Output() } 20) } catch { Dato 'instalación' "$_" }
Dato 'salidas' (@([A]::Outputs()) + @(Get-PnpDevice -Class AudioEndpoint -Status OK -ErrorAction SilentlyContinue | ForEach-Object FriendlyName))
if (-not $ready) { Dato 'sin tarjeta de sonido' 'hoy no se ha podido poner: no se prueba nada'; RemoveSoundCard; exit 0 }

# Un programa que suena de verdad: una nota sin fin.
$app = BuildApp 'tono' @'
using System; using System.IO; using System.Media; using System.Windows.Forms;
static class P {
    [STAThread] static void Main() {
        const int rate = 44100; var data = new MemoryStream(); var w = new BinaryWriter(data);
        w.Write(new[] { 'R', 'I', 'F', 'F' }); w.Write(36 + rate * 2); w.Write(new[] { 'W', 'A', 'V', 'E', 'f', 'm', 't', ' ' }); w.Write(16); w.Write((short)1); w.Write((short)1); w.Write(rate); w.Write(rate * 2); w.Write((short)2); w.Write((short)16); w.Write(new[] { 'd', 'a', 't', 'a' }); w.Write(rate * 2);
        for (int i = 0; i < rate; i++) w.Write((short)(6000 * Math.Sin(i * 2 * Math.PI * 440 / rate)));
        data.Position = 0; new SoundPlayer(data).PlayLooping();
        Application.Run(new Form { Text = "tono", Left = 200, Top = 300, Width = 500, Height = 300, StartPosition = FormStartPosition.Manual });
    }
}
'@
$tone = Start-Process $app -PassThru
Check 'suena' (WaitFor { [A]::App($tone.Id) } 10) "sesión: $([A]::App($tone.Id))"
[A]::Mute($false); [A]::Level(40)

function Volume() { (State).shell.quick.volume }
# Cuánto tarda en saberlo LightDesktop, en ms; -1 si no llega.
function Heard([scriptblock]$change, [int]$percent, [bool]$muted) {
    & $change; $clock = [Diagnostics.Stopwatch]::StartNew()
    while ($clock.ElapsedMilliseconds -lt 6000) { $v = Volume; if ($v -and $v.percent -eq $percent -and $v.muted -eq $muted) { return [int]$clock.ElapsedMilliseconds }; Start-Sleep -Milliseconds 15 }
    return -1
}
# El repaso de respaldo es cada 4 s: si cinco seguidos llegan enseguida, es por el aviso de Windows.
function CheckHeard([string]$name) {
    $times = @((Heard { [A]::Level(73) } 73 $false), (Heard { [A]::Mute($true) } 73 $true), (Heard { [A]::Level(20) } 20 $true), (Heard { [A]::Mute($false) } 20 $false), (Heard { [A]::Level(55) } 55 $false))
    Check $name (-not ($times | Where-Object { $_ -lt 0 -or $_ -gt 900 })) "tarda $($times -join ', ') ms"
}

# --- Como shell: el volumen está en la barra ---
StartLightDesktop @{ bar = @{ show_metrics = $true } } -Shell
Check 'volumen-se-lee' (WaitFor { (Volume).percent -eq 40 } 10) "$((Volume) | ConvertTo-Json -Compress)"
CheckHeard 'cambia-fuera'
Shot 'barra'
# El altavoz de la barra: se busca con la rueda, que sobre los demás no toca el volumen.
$speaker = 0
for ($x = 1840; $x -gt 1500 -and -not $speaker; $x -= 14) { [T]::Move($x, 22); [A]::Wheel(1); if (WaitFor { [A]::Level() -ne 55 } 1) { $speaker = $x } }
Check 'rueda-en-la-barra' ($speaker -and (WaitFor { [A]::Level() -eq 57 -and (Volume).percent -eq 57 } 4)) "en x=$speaker, al $([A]::Level()) %"
if ($speaker) {
    [T]::Click($speaker, 22); $off = WaitFor { [A]::Mute() } 3; Start-Sleep -Milliseconds 400; Shot 'barra-en-silencio'
    [T]::Click($speaker + 1, 22); $on = WaitFor { -not [A]::Mute() } 3
    Check 'clic-en-la-barra' ($off -and $on) "silencia: $off · vuelve: $on"
}

# --- El panel ---
$clock = @(1873, 22)
function OpenPanel() { [T]::Move($clock[0] - 4, $clock[1]); [T]::Click($clock[0], $clock[1]); [void](WaitFor { [T]::Seen('LightDesktop Panel') } 8); Start-Sleep -Milliseconds 1500 }
OpenPanel
$r = [Screens]::Rect([T]::ByTitle('LightDesktop Panel'))
Check 'panel' ($r -and (State).shell.panel.output) "$($r -join ',')"
CheckHeard 'cambia-fuera-con-panel'; Shot 'panel'
# Las medidas del panel en columna: ver `quick_panel.rs`. El sonido empieza bajo el calendario.
$left = $r[0] + 16; $sound = $r[1] + 16 + 256 + 25; $track = @(($left + 42), ($left + 308 - 46))
function At([int]$percent) { [int]($track[0] + ($track[1] - $track[0]) * $percent / 100) }
[T]::Click((At 80), $sound + 16)
Check 'panel-volumen' (WaitFor { [Math]::Abs([A]::Level() - 80) -le 1 } 4) "al $([A]::Level()) %"
[T]::Click($left + 16, $sound + 16); $off = WaitFor { [A]::Mute() } 3; [T]::Click($left + 17, $sound + 16); $on = WaitFor { -not [A]::Mute() } 3
Check 'panel-silencio' ($off -and $on) "silencia: $off · vuelve: $on"
# Volumen por aplicación: desplegar, bajar, silenciar.
[T]::Click($left + 120, $sound + 58 + 12); Start-Sleep -Milliseconds 900; Shot 'panel-aplicaciones'
$row = $sound + 58 + 30
[T]::Click((At 30), $row + 27); $down = WaitFor { [A]::App($tone.Id) -in '29', '30', '31' } 4; $level = [A]::App($tone.Id)
[T]::Click($left + 16, $row + 20); $off = WaitFor { [A]::App($tone.Id) -like '*silencio' } 4; Start-Sleep -Milliseconds 500; Shot 'panel-aplicacion-en-silencio'
[T]::Click($left + 17, $row + 20); $on = WaitFor { [A]::App($tone.Id) -and [A]::App($tone.Id) -notlike '*silencio' } 4
Check 'panel-aplicacion' ($down -and $off -and $on -and [Math]::Abs([A]::Level() - 80) -le 1) "baja a $level · silencia: $off · vuelve: $on · el general sigue al $([A]::Level()) %"
[A]::App($tone.Id, 90); Start-Sleep -Milliseconds 3600; Shot 'panel-aplicacion-desde-fuera'

# --- Cambiar de salida, quedarse sin ninguna y recuperarla ---
$outputs = [A]::Outputs(); $first = [A]::Output(); $second = $outputs | Where-Object { $_ -ne $first } | Select-Object -First 1
if ($second) {
    $before = (State).shell.panel.output; [A]::Choose($second); [A]::Level(33); $clock2 = [Diagnostics.Stopwatch]::StartNew()
    $moved = WaitFor { [A]::Output() -eq $second -and (Volume).percent -eq 33 -and (State).shell.panel.output -ne $before } 6; $took = $clock2.ElapsedMilliseconds; Start-Sleep -Milliseconds 500; Shot 'otra-salida'
    Check 'otra-salida' $moved "en $took ms · de $before a $((State).shell.panel.output) · $((Volume) | ConvertTo-Json -Compress)"
    CheckHeard 'cambia-fuera-en-la-otra'
    [A]::Choose($first)
    Check 'vuelve-a-la-primera' (WaitFor { [A]::Output() -eq $first -and (Volume).percent -eq [A]::Level() -and (State).shell.panel.output -eq $before } 6) "$((State).shell.panel.output) al $((Volume).percent) %, Windows dice $([A]::Level()) %"
} else { Dato 'otra-salida' 'esta tarjeta solo tiene una: no se prueba' }
foreach ($id in $outputs) { [A]::Enable($id, $false) }; $clock2 = [Diagnostics.Stopwatch]::StartNew()
$none = WaitFor { $null -eq (Volume) } 8; $took = $clock2.ElapsedMilliseconds; Start-Sleep -Milliseconds 800; Shot 'sin-salida'
Check 'sin-salida' ($none -and -not [A]::Output()) "en $took ms · Windows dice: '$([A]::Output())'"
foreach ($id in $outputs) { [A]::Enable($id, $true) }; $clock2.Restart()
$back = WaitFor { [A]::Output() -and (Volume) } 15
Check 'vuelve-la-salida' $back "en $($clock2.ElapsedMilliseconds) ms: $((Volume) | ConvertTo-Json -Compress)"
if ($back) { [A]::Mute($false); [A]::Level(55); CheckHeard 'cambia-fuera-tras-volver' }
Shot 'vuelve'
Done
