# Aparatos de mentira para la máquina de pruebas, que no tiene más que un monitor y ninguna tarjeta de
# sonido. Solo se usan aquí: ni entran en LightDesktop ni se guardan en el repositorio. Se descargan de
# la release de cada proyecto, siempre la misma versión, y no se tocan si la suma no es la esperada.
#   Virtual Display Driver (MIT, firmado por SignPath)  https://github.com/VirtualDrivers/Virtual-Display-Driver
#   VB-CABLE (gratuito), como LABSN/sound-ci-helpers    https://vb-audio.com/Cable
#   nefcon (MIT): crea el dispositivo raíz, que pnputil no sabe
# Se carga después de `pruebas/comun.ps1`.
if (-not $env:GITHUB_ACTIONS) { throw 'Solo en la máquina de pruebas: instala controladores.' }
$script:Toolbox = Join-Path $env:RUNNER_TEMP 'ld-virtuales'

# La carpeta con lo que había dentro del .zip, o $null si hoy no se puede descargar.
function Fetch([string]$name, [string]$url, [string]$sha256) {
    $dir = Join-Path $script:Toolbox $name
    if (Test-Path (Join-Path $dir '.listo')) { return $dir }
    New-Item -ItemType Directory -Force $dir | Out-Null
    $zip = "$dir.zip"
    foreach ($try in 1..3) {
        try { Invoke-WebRequest $url -OutFile $zip -TimeoutSec 40 -UseBasicParsing; break } catch { Dato "descarga de $name, intento $try" "$_"; Start-Sleep -Seconds 3 }
    }
    if (-not (Test-Path $zip)) { return $null }
    $sum = (Get-FileHash $zip -Algorithm SHA256).Hash
    if ($sum -ne $sha256) { Dato "suma de $name" "no es la esperada ($sum): no se usa"; Remove-Item $zip -Force; return $null }
    Expand-Archive $zip $dir -Force; Set-Content (Join-Path $dir '.listo') $sum
    return $dir
}
# Los certificados que firman un catálogo, como editor de confianza: si no, Windows pregunta en pantalla.
function TrustCatalog([string]$catalog) {
    $all = [System.Security.Cryptography.X509Certificates.X509Certificate2Collection]::new(); $all.Import($catalog)
    foreach ($cert in $all) {
        $into = if ($cert.Subject -eq $cert.Issuer) { 'Root' } else { 'TrustedPublisher' }
        $store = [System.Security.Cryptography.X509Certificates.X509Store]::new($into, 'LocalMachine'); $store.Open('ReadWrite'); $store.Add($cert); $store.Close()
    }
}
function AddRootDevice([string]$inf, [string]$id) {
    $tool = Fetch 'nefcon' 'https://github.com/nefarius/nefcon/releases/download/v1.14.0/nefcon_v1.14.0.zip' 'A15557DA24A9EFCA203158DE3B43B0EAF982DB231F0194031F1ED428BC13E669'
    if (-not $tool) { return $false }
    $p = Start-Process (Join-Path $tool 'x64\nefconc.exe') -ArgumentList 'install', "`"$inf`"", "`"$id`"" -NoNewWindow -PassThru; $null = $p.Handle
    if (-not $p.WaitForExit(60000)) { Stop-Process -Id $p.Id -Force; Dato 'instalador' 'no acaba'; return $false }
    Dato "instalar $id" "código $($p.ExitCode)"
    return $true
}
function RemoveRootDevice([string]$id) { & pnputil.exe /remove-device /deviceid $id 2>&1 | Select-Object -Last 2 | Out-Host }

# --- Pantallas ---
$script:VddFolder = 'C:\VirtualDisplayDriver'
function WriteDisplays([int]$count, [string[]]$modes) {
    New-Item -ItemType Directory -Force $script:VddFolder | Out-Null
    $list = ($modes | ForEach-Object { $w, $h = $_ -split 'x'; "<resolution><width>$w</width><height>$h</height><refresh_rate>60</refresh_rate></resolution>" }) -join ''
    Set-Content (Join-Path $script:VddFolder 'vdd_settings.xml') "<?xml version='1.0' encoding='utf-8'?><vdd_settings><monitors><count>$count</count></monitors><gpu><friendlyname>default</friendlyname></gpu><global><g_refresh_rate>60</g_refresh_rate></global><resolutions>$list</resolutions><options><CustomEdid>false</CustomEdid><PreventSpoof>false</PreventSpoof><EdidCeaOverride>false</EdidCeaOverride><HardwareCursor>true</HardwareCursor><SDR10bit>false</SDR10bit><HDRPlus>false</HDRPlus><logging>false</logging><debuglogging>false</debuglogging></options></vdd_settings>" -Encoding utf8
}
# Deja `count` monitores virtuales. $false si hoy no hay manera.
function AddDisplays([int]$count, [string[]]$modes) {
    $dir = Fetch 'vdd' 'https://github.com/VirtualDrivers/Virtual-Display-Driver/releases/download/25.7.23/VirtualDisplayDriver-x86.Driver.Only.zip' 'E24210692B442B39AF763536330CE78B423F19342B7A7792C26DE3944E418B3A'
    if (-not $dir) { return $false }
    WriteDisplays $count $modes
    TrustCatalog (Join-Path $dir 'VirtualDisplayDriver\mttvdd.cat')
    if (-not (AddRootDevice (Join-Path $dir 'VirtualDisplayDriver\MttVDD.inf') 'Root\MttVDD')) { return $false }
    $there = WaitFor { @([Screens]::Names($true) | Where-Object { $_ -match 'Virtual Display' }).Count -ge $count } 30
    if (-not $there) {
        Dato 'dispositivo' (Get-PnpDevice -Class Display -ErrorAction SilentlyContinue | Select-Object FriendlyName, Status, Problem, InstanceId)
        Get-WinEvent -LogName 'Microsoft-Windows-DriverFrameworks-UserMode/Operational' -MaxEvents 8 -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "  $($_.Message)" }
    }
    return $there
}
function RemoveDisplays() { RemoveRootDevice 'Root\MttVDD'; [void](WaitFor { @([Screens]::Names($true) | Where-Object { $_ -match 'Virtual Display' }).Count -eq 0 } 15) }

Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class Screens {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct DISPLAY_DEVICE { public int cb; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Name; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Text; public uint Flags; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Id; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Key; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct DEVMODE {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Device; public ushort SpecVersion, DriverVersion, Size, DriverExtra; public uint Fields;
        public int X, Y; public uint Orientation, FixedOutput; public short Color, Duplex, YRes, TTOption, Collate;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Form; public ushort LogPixels; public uint Bits, Width, Height, DisplayFlags, Frequency, P1, P2, P3, P4, P5, P6, P7, P8;
    }
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] struct MONITORINFO { public int cb; public RECT Monitor, Work; public uint Flags; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplayDevicesW(string dev, uint i, ref DISPLAY_DEVICE d, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplaySettingsW(string dev, int mode, ref DEVMODE m);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int ChangeDisplaySettingsExW(string dev, ref DEVMODE m, IntPtr h, uint flags, IntPtr p);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int ChangeDisplaySettingsExW(string dev, IntPtr m, IntPtr h, uint flags, IntPtr p);
    [DllImport("user32.dll")] static extern int GetDisplayConfigBufferSizes(uint flags, out uint paths, out uint modes);
    [DllImport("user32.dll")] static extern int QueryDisplayConfig(uint flags, ref uint np, byte[] paths, ref uint nm, byte[] modes, IntPtr topology);
    [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(byte[] packet);
    [DllImport("user32.dll")] static extern int DisplayConfigSetDeviceInfo(byte[] packet);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromPoint(long at, uint flags);
    [DllImport("user32.dll")] static extern bool GetMonitorInfoW(IntPtr m, ref MONITORINFO i);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int size);
    static readonly int[] Scales = { 100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500 };
    // Todo lo de aquí va en píxeles de verdad, esté el monitor a la escala que esté.
    public static void Exact() { SetThreadDpiAwarenessContext(new IntPtr(-4)); }
    static List<DISPLAY_DEVICE> All() {
        var list = new List<DISPLAY_DEVICE>();
        for (uint i = 0; ; i++) { var d = new DISPLAY_DEVICE(); d.cb = Marshal.SizeOf(d); if (!EnumDisplayDevicesW(null, i, ref d, 0)) return list; list.Add(d); }
    }
    // \\.\DISPLAY1|Virtual Display Driver, los que tienen un monitor puesto (o todos).
    public static string[] Names(bool all) {
        var list = new List<string>();
        foreach (var d in All()) {
            var m = new DISPLAY_DEVICE(); m.cb = Marshal.SizeOf(m);
            if ((d.Flags & 1) != 0 || (all && EnumDisplayDevicesW(d.Name, 0, ref m, 0))) list.Add(d.Name + "|" + d.Text);
        }
        return list.ToArray();
    }
    static DEVMODE Blank() { var m = new DEVMODE(); m.Size = (ushort)Marshal.SizeOf(m); return m; }
    // Se apunta; no pasa nada hasta Apply. Con ancho 0 el monitor deja de formar parte del escritorio.
    public static int Put(string dev, int x, int y, int w, int h, int turn, bool primary) {
        var m = Blank(); EnumDisplaySettingsW(dev, -2, ref m);
        m.Device = dev; m.X = x; m.Y = y; m.Width = (uint)w; m.Height = (uint)h; m.Orientation = (uint)turn; m.Bits = 32; m.Frequency = 60;
        m.Fields = 0x20 | 0x80000 | 0x100000 | (w > 0 ? 0x80u | 0x40000u : 0u);
        return ChangeDisplaySettingsExW(dev, ref m, IntPtr.Zero, 0x10000001u | (primary ? 0x10u : 0u), IntPtr.Zero);
    }
    public static int Apply() { return ChangeDisplaySettingsExW(null, IntPtr.Zero, IntPtr.Zero, 0, IntPtr.Zero); }
    static byte[] Packet(int type, int size, byte[] path) {
        var p = new byte[size]; BitConverter.GetBytes(type).CopyTo(p, 0); BitConverter.GetBytes(size).CopyTo(p, 4); Array.Copy(path, 0, p, 8, 12); return p;
    }
    static byte[] Source(string dev) {
        uint np, nm; GetDisplayConfigBufferSizes(2, out np, out nm); var paths = new byte[72 * np]; var modes = new byte[64 * nm];
        if (QueryDisplayConfig(2, ref np, paths, ref nm, modes, IntPtr.Zero) != 0) return null;
        for (int i = 0; i < np; i++) {
            var path = new byte[12]; Array.Copy(paths, i * 72, path, 0, 12); var name = Packet(1, 84, path);
            if (DisplayConfigGetDeviceInfo(name) == 0 && System.Text.Encoding.Unicode.GetString(name, 20, 64).TrimEnd('\0') == dev) return path;
        }
        return null;
    }
    // Lo mismo que elegir la escala en Configuración > Pantalla: es la vía que usa Windows, sin documentar.
    public static string Scale(string dev, int percent) {
        var path = Source(dev); if (path == null) return "sin ruta";
        var get = Packet(-3, 32, path); int e = DisplayConfigGetDeviceInfo(get); if (e != 0) return "leer: " + e;
        int min = BitConverter.ToInt32(get, 20), now = BitConverter.ToInt32(get, 24), max = BitConverter.ToInt32(get, 28), want = Array.IndexOf(Scales, percent) + min;
        if (want < min || want > max) return "no admite " + percent;
        if (want == now) return "";
        var set = Packet(-4, 24, path); BitConverter.GetBytes(want).CopyTo(set, 20); e = DisplayConfigSetDeviceInfo(set); return e == 0 ? "" : "poner: " + e;
    }
    // [x, y, x2, y2, y la zona de trabajo igual]
    public static int[] Areas(int x, int y) {
        var i = new MONITORINFO(); i.cb = Marshal.SizeOf(i); GetMonitorInfoW(MonitorFromPoint(((long)y << 32) | (uint)x, 2), ref i);
        return new[] { i.Monitor.L, i.Monitor.T, i.Monitor.R, i.Monitor.B, i.Work.L, i.Work.T, i.Work.R, i.Work.B };
    }
    public static int[] Rect(IntPtr h) { RECT r; if (!GetWindowRect(h, out r)) return null; return new[] { r.L, r.T, r.R, r.B }; }
    // Lo que se ve de una ventana, sin el borde invisible con el que se agarra.
    public static int[] Seen(IntPtr h) { RECT r; if (DwmGetWindowAttribute(h, 9, out r, 16) != 0) return null; return new[] { r.L, r.T, r.R, r.B }; }
    public static int[] Desk() { return new[] { GetSystemMetrics(76), GetSystemMetrics(77), GetSystemMetrics(78), GetSystemMetrics(79) }; }
}
"@

# --- Sonido ---
# Una tarjeta de sonido que no suena en ningún sitio. $false si hoy no hay manera.
# Scream no vale: su firma caducó sin sello de tiempo y Windows pregunta en pantalla.
function AddSoundCard() {
    $dir = Fetch 'vbcable' 'https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip' 'BC44E8974191A5A2427D6C979E2DAB08DBB09925F3F435DFA2F0BA3E45B6EB90'
    if (-not $dir) { return $false }
    foreach ($service in 'AudioEndpointBuilder', 'Audiosrv') { Set-Service $service -StartupType Automatic -ErrorAction SilentlyContinue; Start-Service $service -ErrorAction SilentlyContinue }
    Get-ChildItem $dir -Recurse -Filter '*.cat' | ForEach-Object { TrustCatalog $_.FullName }
    foreach ($inf in 'vbMmeCable64_win10.inf', 'vbMmeCable64_win7.inf') {
        $file = Get-ChildItem $dir -Recurse -Filter $inf | Select-Object -First 1
        if (-not $file -or -not (AddRootDevice $file.FullName 'VBAudioVACWDM')) { continue }
        if (WaitFor { @(Get-PnpDevice -Class AudioEndpoint -Status OK -ErrorAction SilentlyContinue).Count -gt 0 } 12) { Dato 'tarjeta de sonido' $inf; return $true }
        Dato "con $inf" (Get-PnpDevice -Class MEDIA -ErrorAction SilentlyContinue | Select-Object FriendlyName, Status, Problem, InstanceId)
        RemoveSoundCard
    }
    return $false
}
function RemoveSoundCard() { RemoveRootDevice 'VBAudioVACWDM' }
