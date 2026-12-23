# Unidades que llegan y se van: un disco virtual y una imagen ISO, con Explorer (nada) y como shell
# (aviso, abrir con el gestor elegido y retirarlo todo al quitarlas). Nunca se ejecuta su autorun.inf.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.IO; using System.Runtime.InteropServices; using System.Runtime.InteropServices.ComTypes;
public static class U {
    [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Ri, B; }
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
    public static int[] Rect(IntPtr h) { R r; GetWindowRect(h, out r); return new int[] { r.L, r.T, r.Ri, r.B }; }
    public static void Save(object image, string path) {
        var stream = (IStream)image; var buffer = new byte[65536]; IntPtr got = Marshal.AllocHGlobal(8);
        using (var file = File.Create(path)) for (;;) { stream.Read(buffer, buffer.Length, got); int n = Marshal.ReadInt32(got); if (n == 0) break; file.Write(buffer, 0, n); }
    }
}
"@
# El gestor de archivos de la prueba: apunta qué carpeta le piden. Y lo que la unidad querría ejecutar.
$manager = BuildApp 'gestor' 'using System; using System.IO; static class P { static void Main(string[] a) { File.AppendAllText(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "gestor.txt"), string.Join("|", a) + "\n"); } }'
$ran = Join-Path $env:PUBLIC 'ld-autorun.txt'; Remove-Item $ran -ErrorAction SilentlyContinue
$evil = BuildApp 'malo' "using System.IO; static class P { static void Main() { File.WriteAllText(@`"$ran`", `"ejecutado`"); } }"
$autorun = "[autorun]`r`nopen=malo.exe`r`nshellexecute=malo.exe`r`nshell\open\command=malo.exe`r`nshell\explore\command=malo.exe`r`nlabel=Pulsa aquí`r`n"
$folder = Join-Path $Out 'contenido'; New-Item -ItemType Directory -Force $folder | Out-Null
Copy-Item $evil $folder; [IO.File]::WriteAllText((Join-Path $folder 'autorun.inf'), $autorun); Set-Content (Join-Path $folder 'hola.txt') 'hola'
$image = New-Object -ComObject IMAPI2FS.MsftFileSystemImage; $image.FileSystemsToCreate = 3; $image.VolumeName = 'IMAGEN'; $image.Root.AddTree($folder, $false)
$iso = Join-Path $Out 'imagen.iso'; [U]::Save($image.CreateResultImage().ImageStream, $iso)
# Lo que imprime diskpart cambia con el idioma: solo se mira cómo queda.
function Diskpart([string]$text) { $file = Join-Path $Out 'diskpart.txt'; Set-Content $file $text -Encoding ascii; (& diskpart.exe /s $file) -join ' ' | Out-Null }
$vhd = Join-Path $Out 'disco.vhd'
Diskpart "create vdisk file=`"$vhd`" maximum=64 type=expandable`r`nselect vdisk file=`"$vhd`"`r`nattach vdisk`r`ncreate partition primary`r`nformat fs=ntfs label=PRUEBA quick`r`nassign letter=V"
Copy-Item (Join-Path $folder '*') 'V:\'; Check 'el disco de prueba está listo' (Test-Path 'V:\autorun.inf')
function Attach() { Diskpart "select vdisk file=`"$vhd`"`r`nattach vdisk" }
function Detach() { Diskpart "select vdisk file=`"$vhd`"`r`ndetach vdisk" }
Detach; [void](WaitFor { -not (Test-Path 'V:\') } 10)

$title = 'LightDesktop Avisos'
function Told([string]$letter) { @((State).toasts | Where-Object { $_.title -eq "Unidad $letter conectada" }) }
function Listed([string]$letter) { @((State).system.disks | Where-Object { $_.mount -like "$letter*" }) }
function Notices() { ((State).toasts | ConvertTo-Json -Compress) + ' · pasados: ' + ((State).notices | ConvertTo-Json -Compress -Depth 4) }
# Cada vez por otro píxel: si el ratón vuelve justo al de antes, winit no avisa y el clic se pierde.
$script:nudge = 0
function ClickToast() { $script:nudge += 5; $r = [U]::Rect([T]::ByTitle($title)); [T]::Click([int](($r[0] + $r[2]) / 2) + $script:nudge, [int](($r[1] + $r[3]) / 2)); [T]::Move(600, 600) }
function IsoLetter() { "$((Get-DiskImage -ImagePath $iso | Get-Volume -ErrorAction SilentlyContinue).DriveLetter)" }

# ===== Con Explorer: es cosa suya =====
StartLightDesktop @{}
Attach; [void](WaitFor { Test-Path 'V:\' } 10); Start-Sleep -Seconds 5
Check 'con Explorer no hace nada' ((Test-Path 'V:\') -and (Told 'V').Count -eq 0) (Notices)
Detach

# ===== Como shell, con un gestor de archivos elegido =====
StartLightDesktop @{ shell = @{ file_manager = $manager } } -Shell
Start-Sleep -Seconds 3; Check 'nada nuevo, ningún aviso' (@((State).toasts | Where-Object title -like 'Unidad *').Count -eq 0) (Notices)
$clock = [Diagnostics.Stopwatch]::StartNew(); Attach; $plugged = $clock.ElapsedMilliseconds
$told = WaitFor { (Told 'V').Count -eq 1 } 12; $ms = $clock.ElapsedMilliseconds
Check 'disco virtual: aviso' ($told -and (Told 'V')[0].message -match 'PRUEBA') ("{0} ms (enchufarlo, {1}) · {2}" -f $ms, $plugged, (Notices))
$listed = WaitFor { (Listed 'V').Count -eq 1 } 4; Check 'disco virtual: en los paneles' $listed ((State).system.disks | ConvertTo-Json -Compress)
[void](WaitFor { [T]::Seen($title) } 6); Start-Sleep -Milliseconds 900; Shot 'disco-conectado'
ClickToast; $log = Join-Path $Out 'gestor.txt'
Check 'pulsarlo lo abre con el gestor elegido' (WaitFor { Test-Path $log } 10) $(if (Test-Path $log) { (Get-Content $log) -join ' / ' } else { Notices })
Check 'y es la carpeta de la unidad' ((Get-Content $log -ErrorAction SilentlyContinue | Select-Object -First 1) -match '^V:\\')
Detach; $clock = [Diagnostics.Stopwatch]::StartNew(); $gone = WaitFor { (Told 'V').Count -eq 0 -and (Listed 'V').Count -eq 0 -and @((State).notices | Where-Object { $_.title -like 'Unidad V*' }).Count -eq 0 } 6
Check 'al quitarlo desaparece' $gone ("{0} ms · {1}" -f $clock.ElapsedMilliseconds, (Notices))
# Otra vez, sin pulsarlo: el aviso se retira aunque le quede tiempo.
Attach; $again = WaitFor { (Told 'V').Count -eq 1 } 12; Detach; $gone = WaitFor { (Told 'V').Count -eq 0 } 3
Check 'el aviso se va con la unidad' ($again -and $gone) (Notices)

# ===== Como shell, sin gestor: el Explorador. Una imagen ISO =====
StartLightDesktop @{ style = 'glass' } -Shell
# La segunda vez el aviso sale debajo del ratón, y también se tiene que poder pulsar.
foreach ($round in 1, 2) {
    if ($round -eq 2) { [T]::Move(1700, 90) }
    Mount-DiskImage -ImagePath $iso | Out-Null; [void](WaitFor { IsoLetter } 10); $letter = IsoLetter
    $told = WaitFor { (Told $letter).Count -eq 1 } 12
    Check 'imagen ISO: aviso' ($letter -and $told -and (Told $letter)[0].message -match 'IMAGEN') (Notices)
    Check 'imagen ISO: en los paneles y se puede expulsar' (WaitFor { (Listed $letter).Count -eq 1 -and (Listed $letter)[0].removable } 4) ((State).system.disks | ConvertTo-Json -Compress)
    [void](WaitFor { [T]::Seen($title) } 6); Start-Sleep -Milliseconds 900; Shot 'imagen-montada'
    ClickToast; $clock = [Diagnostics.Stopwatch]::StartNew(); $clicked = WaitFor { (Told $letter).Count -eq 0 } 3
    $opened = WaitFor { Get-Process explorer -ErrorAction SilentlyContinue | Where-Object MainWindowTitle } 20
    Dato 'pulsado' ("se quita: {0} · ventana a los {1} ms · {2}" -f $clicked, $clock.ElapsedMilliseconds, (@(Get-CimInstance Win32_Process -Filter "Name='explorer.exe'" | ForEach-Object { "$($_.ProcessId) $($_.CommandLine)" }) -join ' | ')); Start-Sleep -Seconds 2
    $folderWindow = @(Get-Process explorer -ErrorAction SilentlyContinue | ForEach-Object MainWindowTitle) -join ' / '
    Check 'sin gestor la abre el Explorador' ($opened -and $folderWindow -match "$letter`:|IMAGEN|Pulsa") $folderWindow; Shot 'imagen-abierta'
    Check 'nunca ejecuta nada de la unidad' (-not (Test-Path $ran))
    Get-Process explorer -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Dismount-DiskImage -ImagePath $iso | Out-Null; $clock = [Diagnostics.Stopwatch]::StartNew()
    Check 'al desmontarla desaparece' (WaitFor { (Told $letter).Count -eq 0 -and (Listed $letter).Count -eq 0 } 6) ("{0} ms · {1}" -f $clock.ElapsedMilliseconds, (Notices))
}
Detach; Remove-Item $vhd, $ran -Force -ErrorAction SilentlyContinue
Finish
