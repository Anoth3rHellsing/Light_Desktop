$source = @'
using System; using System.IO; using System.Runtime.InteropServices; using System.Windows.Forms;
[ComImport, Guid("B722BCCB-4E68-101B-A2BC-00AA00404770"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface ITarget { [PreserveSig] int QueryStatus(ref Guid g, uint c, IntPtr cmds, IntPtr text); [PreserveSig] int Exec(ref Guid g, uint id, uint opt, IntPtr a, IntPtr b); }
static class P {
    [STAThread] static void Main(string[] a) {
        Action<string> say = s => File.AppendAllText(a[0], s + "\r\n");
        Guid group = new Guid("000214D2-0000-0000-C000-000000000046"); var c = System.Diagnostics.Stopwatch.StartNew();
        ITarget t = null;
        try { t = (ITarget)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("35CEC8A3-2BE6-11D2-8773-92E220524153"))); say("creado en " + c.ElapsedMilliseconds + " ms"); } catch (Exception e) { say("no se crea: " + e.Message); return; }
        c.Restart(); say("arrancar: 0x" + t.Exec(ref group, 2, 0, IntPtr.Zero, IntPtr.Zero).ToString("x8") + " en " + c.ElapsedMilliseconds + " ms");
        var timer = new Timer(); timer.Interval = 12000; timer.Tick += delegate { c.Restart(); say("parar: 0x" + t.Exec(ref group, 3, 0, IntPtr.Zero, IntPtr.Zero).ToString("x8") + " en " + c.ElapsedMilliseconds + " ms"); Application.Exit(); }; timer.Start();
        Application.Run();
    }
}
'@
$tray = BuildApp 'Bandeja' $source @('/platform:x64')
$log = Join-Path $Out 'bandeja.txt'
Dato 'iconos antes' @((State).tray.icons)
$p = Start-Process $tray -ArgumentList "`"$log`"" -PassThru
Start-Sleep -Seconds 8
Dato 'iconos con los servicios' @((State).tray.icons)
Dato 'ventanas' @([S]::Seen())
Shot '4-servicios-de-bandeja'
$null = $p.WaitForExit(15000); Dato 'servicios de bandeja' @(Get-Content $log -ErrorAction SilentlyContinue)
if (-not $p.HasExited) { Dato 'servicios de bandeja' 'colgado'; Stop-Process -Id $p.Id -Force }

$activate = Join-Path $Out 'activar.ps1'
@'
param([string]$Target)
Add-Type @"
using System; using System.Runtime.InteropServices;
[ComImport, Guid("45BA127D-10A8-46EA-8AB7-56EA9078943C")] public class Act {}
[ComImport, Guid("2e941141-7f97-4756-ba1d-9decde894a3d"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IAct { [PreserveSig] int ActivateApplication([MarshalAs(UnmanagedType.LPWStr)] string id, [MarshalAs(UnmanagedType.LPWStr)] string args, int options, out uint pid); }
public static class Go { public static string Run(string id) { uint pid; int hr = ((IAct)new Act()).ActivateApplication(id, null, 0, out pid); return "0x" + hr.ToString("x8") + " pid " + pid; } }
"@
[Go]::Run($Target)
'@ | Set-Content $activate -Encoding utf8
$items = @((New-Object -ComObject Shell.Application).NameSpace('shell:AppsFolder').Items())
Dato 'AppsFolder' @($items | ForEach-Object { '{0} = {1} | entorno {2} | {3}' -f $_.Name, $_.Path, $_.ExtendedProperty('System.AppUserModel.HostEnvironment'), $_.ExtendedProperty('System.AppUserModel.PackageInstallPath') })
foreach ($item in ($items | Where-Object { $_.Path -like '*!*' })) {
    $before = [S]::Seen()
    $o = Join-Path $Out 'activar.txt'
    $q = Start-Process pwsh -ArgumentList '-NoProfile', '-File', "`"$activate`"", $item.Path -PassThru -NoNewWindow -RedirectStandardOutput $o
    $done = $q.WaitForExit(12000); if (-not $done) { Stop-Process -Id $q.Id -Force }
    $new = $null; $null = WaitFor { $script:new = @([S]::Seen() | Where-Object { $before -notcontains $_ }); $script:new.Count -gt 0 } 6
    $id = 0; $text = (Get-Content $o -Raw -ErrorAction SilentlyContinue); if ($text -match 'pid (\d+)') { $id = [int]$Matches[1] }
    $manifest = $item.ExtendedProperty('System.AppUserModel.PackageInstallPath'); $entry = ''
    if ($manifest) { $entry = ((Select-String -Path (Join-Path $manifest 'AppxManifest.xml') -Pattern 'EntryPoint="[^"]*"' -AllMatches).Matches.Value | Select-Object -Unique) -join ' ' }
    Dato "abrir $($item.Name)" ([ordered]@{ respuesta = "$text".Trim(); volvio = $done; vive = [bool]($id -and (Get-Process -Id $id -ErrorAction SilentlyContinue)); ventanas = $script:new; entrada = $entry })
    if ($id) { Stop-Process -Id $id -Force -ErrorAction SilentlyContinue }; Get-Process WindowsTerminal -ErrorAction SilentlyContinue | Stop-Process -Force
}
