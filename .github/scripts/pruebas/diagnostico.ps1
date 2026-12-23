# Diagnóstico temporal: cuándo no sale la barra escondida.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
. (Join-Path $PSScriptRoot '..\virtuales.ps1')
[Screens]::Exact(); $env:LIGHTDESKTOP_NEWS = 'off'
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Z {
    [DllImport("user32.dll")] static extern IntPtr GetTopWindow(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
    // ¿Está `a` por encima de `b`?
    public static bool Above(IntPtr a, IntPtr b) { for (IntPtr h = GetTopWindow(IntPtr.Zero); h != IntPtr.Zero; h = GetWindow(h, 2)) { if (h == a) return true; if (h == b) return false; } return false; }
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int how);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(long p);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint how);
    public static IntPtr Under(int x, int y) { return GetAncestor(WindowFromPoint((long)y << 32 | (uint)x), 2); }
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
    [StructLayout(LayoutKind.Sequential)] struct CI { public int Size, Flags; public IntPtr Cursor; public int X, Y; }
    [DllImport("user32.dll")] static extern bool GetCursorInfo(ref CI c);
    // Lo menea un píxel: si no, aquí Windows lo da por oculto, y con el puntero oculto la barra no sale.
    public static void Push(int x, int y) { SetCursorPos(x, y); mouse_event(1, 1, 0, 0, UIntPtr.Zero); mouse_event(1, -1, 0, 0, UIntPtr.Zero); }
    public static string Mouse() { var c = new CI { Size = Marshal.SizeOf(typeof(CI)) }; GetCursorInfo(ref c); return "indicadores " + c.Flags + " en " + c.X + "," + c.Y + ", botón " + GetAsyncKeyState(1) + ", delante " + (GetForegroundWindow() == Game ? "el juego" : "otra"); }
    public static IntPtr Game; [DllImport("user32.dll")] static extern short GetAsyncKeyState(int k); [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    // La consola de la máquina tapa parte del escritorio: se minimiza y vuelve al acabar.
    public static void Show(IntPtr h, bool on) { ShowWindow(h, on ? 4 : 7); }
}
"@

$code = 'using System.Windows.Forms; using System.Drawing; static class P { [System.STAThread] static void Main() { var f = new Form { Text = "Juego de prueba", FormBorderStyle = FormBorderStyle.None, StartPosition = FormStartPosition.Manual, Bounds = Screen.PrimaryScreen.Bounds, BackColor = Color.Black }; f.Shown += (s, e) => f.Activate(); Application.Run(f); } }'
$plain = BuildApp 'Juego' $code; $known = BuildApp 'VALORANT-Win64-Shipping' $code
function Probe([string]$name, $app, [int]$pause) {
    $p = Start-Process $app -PassThru; [void](WaitFor { [T]::Seen('Juego de prueba') } 15)
    $over = [T]::ByTitle('Juego de prueba'); $bar = [T]::ByTitle('LightDesktop Bar'); [Z]::Game = $over
    [Z]::Push(960, 540); $hidden = WaitFor { -not [Z]::Above($bar, $over) } 10; Start-Sleep -Milliseconds $pause
    [Z]::Push(960, 0); $clock = [Diagnostics.Stopwatch]::StartNew(); $shown = WaitFor { [Z]::Above($bar, $over) } 5; $took = $clock.ElapsedMilliseconds; $mouse = [Z]::Mouse()
    $again = 'no hace falta'
    if (-not $shown) { [Z]::Push(960, 540); Start-Sleep 1; [Z]::Push(960, 0); $again = WaitFor { [Z]::Above($bar, $over) } 5 }
    Dato $name "se esconde $hidden · sale $shown en $took ms · otra vez $again · $mouse · juego $((State).system.game | ConvertTo-Json -Compress)"
    [Z]::Push(960, 540); Start-Sleep -Milliseconds 1200; Stop-Process -Id $p.Id -Force; Start-Sleep -Seconds 1
}
try {
    foreach ($text in 100, 225) {
        SetText $text
        StartLightDesktop @{}
        Probe "$text de serie, conocido" $known 700; Probe "$text de serie, otro" $plain 700; Probe "$text de serie, otro, sin pausa" $plain 0
        StartLightDesktop @{ bar = @{ show_metrics = $false } }
        Probe "$text sin cifras, otro" $plain 700
        StartLightDesktop @{ bar = @{ tray = $true } }
        Probe "$text con bandeja, otro" $plain 700; Probe "$text con bandeja, conocido" $known 700
    }
} catch { Broken $_ } finally { RestoreText }
Finish
