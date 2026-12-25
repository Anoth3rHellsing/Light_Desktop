<#
    Motor de la pestaña «Optimizar» de LightDesktop.

    No es del Toolkit: usa sus módulos sin abrir su ventana. Dos modos:

      -Read         Sin permisos. Dice qué se puede hacer, qué está ya hecho y cuánto ocupa la
                    basura. NO CAMBIA NADA: las funciones que escriben se sustituyen por otras
                    que solo comparan, y solo se consultan así los ajustes cuyo código llama
                    únicamente a esas funciones (se comprueba leyendo el propio código).
      -Plan <b64>   Como administrador. Aplica un plan (JSON en base64) que solo puede nombrar
                    elementos del catálogo, y termina. No se queda nada elevado en marcha.

    Habla en líneas JSON: -Read por la salida estándar; -Plan en
    Program Files\LightDesktop\Estado, donde escriben los administradores y leen todos. Así el
    proceso elevado no escribe nunca en un sitio que controle el usuario.
#>
[CmdletBinding()]
param([switch] $Read, [string] $Plan)

# Lo primero, y sin usar ninguna orden antes: los módulos, solo de la carpeta de Windows. La lista
# normal empieza por la de Documentos, y esto puede correr como administrador.
$env:PSModulePath = "$PSHOME\Modules"

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$ModuleDir = Join-Path $Root 'Modules'
$Utf8 = New-Object System.Text.UTF8Encoding($false)
$script:Out = $null

function Send-Ld {
    param([Parameter(Mandatory)][hashtable] $Data)
    if (-not $script:Out) { return }
    $bytes = $Utf8.GetBytes((ConvertTo-Json -InputObject $Data -Depth 6 -Compress) + "`n")
    $script:Out.Write($bytes, 0, $bytes.Length)
    $script:Out.Flush()
}

function Import-LdModule {
    param([string] $Name, [string] $Extra = '')
    $code = [IO.File]::ReadAllText((Join-Path $ModuleDir "$Name.psm1")) + "`r`n" + $Extra
    New-Module -Name $Name -ScriptBlock ([scriptblock]::Create($code)) | Import-Module -Force -DisableNameChecking -Global
}

# Se añade al final de EmiCore: una segunda definición en el mismo módulo sustituye a la primera.
$Listener = @'
function Write-EmiLog {
    param([Parameter(Mandatory, Position = 0)][string] $Message, [Parameter(Position = 1)][string] $Level = 'Info')
    if ($script:LogFile) {
        try { Add-Content -LiteralPath $script:LogFile -Value ('[' + (Get-Date -Format 'HH:mm:ss') + "][$Level] $Message") -Encoding UTF8 -ErrorAction SilentlyContinue } catch { }
    }
    if ($global:LdOnLog) { & $global:LdOnLog $Message $Level }
}
function Set-EmiStatus { param([string] $Text, [int] $Percent = -1) }
'@

$DryRun = @'
function Write-EmiLog { param([Parameter(Mandatory, Position = 0)][string] $Message, [Parameter(Position = 1)][string] $Level = 'Info') }
function Set-EmiStatus { param([string] $Text, [int] $Percent = -1) }
function Add-EmiJournalEntry { param([hashtable] $Entry) throw 'En modo lectura no se cambia nada.' }
function Set-EmiJournalContent { param([object[]] $Entries) throw 'En modo lectura no se cambia nada.' }
function New-EmiRegKey { throw 'En modo lectura no se cambia nada.' }
function Set-EmiRegistry {
    param([string] $Path, [string] $Name, $Value, [string] $Type = 'DWord', [string] $Module)
    # Windows no deja cambiarlo a nadie más que a Configuración: contaría siempre como pendiente
    if ($Path -match $script:UcpdPathHint -or $script:UcpdNameHint -contains $Name) { return $false }
    $global:LdChecks++
    $now = Get-EmiRegState -Path $Path -Name $Name
    return -not ($now.Exists -and (Test-EmiSameRegValue $now.Value $Value) -and (-not $now.Kind -or $now.Kind -eq $Type))
}
function Set-EmiService {
    param([string] $Name, [string] $StartupType = 'Disabled', [switch] $Stop, [string] $Module)
    $svc = Get-Service -Name $Name -ErrorAction SilentlyContinue
    if (-not $svc) { return $false }
    $global:LdChecks++
    return ([string]$svc.StartType -ne $StartupType -or ($Stop -and [string]$svc.Status -eq 'Running'))
}
function Disable-EmiScheduledTask {
    param([string] $TaskPath, [string] $TaskName, [string] $Module)
    if ($null -eq $global:LdTasks) {
        $global:LdTasks = @{}
        foreach ($t in @(Get-ScheduledTask -ErrorAction SilentlyContinue)) { $global:LdTasks[[string]$t.TaskPath + [string]$t.TaskName] = [string]$t.State }
    }
    $state = $global:LdTasks[$TaskPath + $TaskName]
    # Sin permisos hay tareas del sistema que Windows ni enseña: no se sabe, no «hecho»
    if (-not $state) { $global:LdHidden++; return $false }
    $global:LdChecks++
    return $state -ne 'Disabled'
}
'@

$Harmless = @('Set-EmiRegistry', 'Set-EmiService', 'Set-EmiServiceList', 'Disable-EmiScheduledTask',
              'Write-EmiLog', 'Test-EmiEditionApplies', 'Get-EmiWindowsEdition', 'Test-Path')

function Get-LdReadableIds {
    <#  Ids del switch de una función cuyo código solo llama a funciones de la lista
        de arriba: ni otros programas, ni métodos, ni redirecciones. #>
    param([string] $ModuleName, [string] $Function)
    $tokens = $null; $errors = $null
    $ast = [Management.Automation.Language.Parser]::ParseInput([IO.File]::ReadAllText((Join-Path $ModuleDir "$ModuleName.psm1")), [ref]$tokens, [ref]$errors)
    $fn = $ast.Find({ param($n) $n -is [Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq $Function }, $true)
    $switch = $fn.Body.Find({ param($n) $n -is [Management.Automation.Language.SwitchStatementAst] }, $true)
    $ids = New-Object System.Collections.ArrayList
    foreach ($clause in $switch.Clauses) {
        $labels = @($clause.Item1.FindAll({ param($n) $n -is [Management.Automation.Language.StringConstantExpressionAst] }, $true) | ForEach-Object { $_.Value })
        $bad = @($clause.Item2.FindAll({ param($n)
            ($n -is [Management.Automation.Language.CommandAst] -and $Harmless -notcontains $n.GetCommandName()) -or
            $n -is [Management.Automation.Language.InvokeMemberExpressionAst] -or
            $n -is [Management.Automation.Language.FileRedirectionAst] }, $true))
        if ($bad.Count -eq 0) { foreach ($l in $labels) { [void]$ids.Add($l) } }
    }
    return $ids.ToArray()
}

function Get-LdOtherState {
    <#  Los pocos que no pasan por esas funciones: se mira a mano lo mismo que cambian. #>
    param([string] $Id)
    switch ($Id) {
        'OneDrive'  { $k = Get-ItemProperty -LiteralPath 'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Run' -Name 'OneDrive' -ErrorAction SilentlyContinue; if ($k) { return 'pending' } else { return 'done' } }
        'Hibernate' { if (Test-Path -LiteralPath "$env:SystemDrive\hiberfil.sys") { return 'pending' } else { return 'done' } }
        'PowerPlan' { if ((Get-EmiActivePowerScheme) -in @('8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c', (Get-EmiPowerSchemeGuid))) { return 'done' } else { return 'pending' } }
        'DevCliTelemetry' { if ([Environment]::GetEnvironmentVariable('DOTNET_CLI_TELEMETRY_OPTOUT', 'User') -eq '1' -and [Environment]::GetEnvironmentVariable('AZURE_CORE_COLLECT_TELEMETRY', 'User') -eq 'false') { return 'done' } else { return 'pending' } }
        'HostsBlock' { if ([IO.File]::ReadAllText((Get-EmiHostsPath)).Contains('EmiToolkit: bloqueo de telemetria')) { return 'done' } else { return 'pending' } }
        'FirewallTel' { if (Get-NetFirewallRule -DisplayName 'EmiToolkit - Bloquear CompatTelRunner' -ErrorAction SilentlyContinue) { return 'done' } else { return 'pending' } }
    }
    return 'unknown'
}

function Get-LdCatalog {
    <#  Un catálogo del Toolkit con el estado de cada elemento en este equipo. #>
    param([object[]] $Items, [string[]] $Readable, [scriptblock] $Try)
    foreach ($it in $Items) {
        $state = 'unknown'; $pending = 0; $global:LdChecks = 0; $global:LdHidden = 0
        try {
            if (Get-EmiItemSkipReason -Item $it) { $state = 'na' }
            elseif ($Readable -contains $it.Id) {
                $pending = [int](@(& $Try $it.Id)[-1])
                $state = if ($pending -gt 0) { if ($pending -lt $global:LdChecks) { 'partial' } else { 'pending' } }
                         elseif ($global:LdHidden -gt 0) { 'unknown' }
                         elseif ($global:LdChecks -gt 0) { 'done' } else { 'na' }
            }
            else { $state = Get-LdOtherState $it.Id }
        } catch { $state = 'unknown' }
        @{ id = [string]$it.Id; name = [string]$it.Name; info = [string]$it.Info; rec = [bool]$it.Recommended; state = $state; pending = $pending; checks = [int]$global:LdChecks }
    }
}

$FastStartup = @{ Id = 'FastStartup'; Name = 'Apagar de verdad (sin inicio rapido)'; Info = 'Con el inicio rapido, apagar guarda parte de Windows y los fallos siguen ahi al encender' }

function Get-LdSize {
    <#  Bytes de una carpeta sin seguir enlaces. -1 si no se puede ni abrir. #>
    param([string] $Path, [int] $OlderThanDays = 0, [string] $Filter = '*')
    if (-not (Test-Path -LiteralPath $Path)) { return [long]0 }
    try { [void][IO.Directory]::GetFileSystemEntries($Path) } catch { return [long]-1 }
    $limit = (Get-Date).AddDays(-$OlderThanDays)
    $sum = [long]0
    $stack = New-Object System.Collections.Stack
    $stack.Push((New-Object IO.DirectoryInfo $Path))
    while ($stack.Count -gt 0) {
        $dir = $stack.Pop()
        try {
            foreach ($f in $dir.GetFiles($Filter)) { if ($OlderThanDays -le 0 -or $f.LastWriteTime -lt $limit) { $sum += $f.Length } }
            foreach ($d in $dir.GetDirectories()) { if (-not ($d.Attributes -band [IO.FileAttributes]::ReparsePoint)) { $stack.Push($d) } }
        } catch { }
    }
    return $sum
}

# Descargas son archivos del usuario: aquí no se ofrece. En la ventana del Toolkit sigue estando.
function Get-LdCleanTargets { @(Get-EmiCleanupTargets | Where-Object { $_.Id -ne 'Downloads' }) }

function Get-LdApps {
    $installed = @(Get-AppxPackage -ErrorAction SilentlyContinue)
    # El catálogo y la búsqueda son internos del módulo: se usan desde dentro de él.
    & (Get-Module EmiDebloat) {
        param([object[]] $Installed)
        foreach ($app in $script:BloatApps) { if (Find-EmiAppxByFamily -Packages $Installed -Family $app.Pkg) { $app } }
    } $installed
}

function Invoke-LdSection {
    param([string] $Name, [scriptblock] $Work)
    try { Send-Ld @{ t = 'items'; section = $Name; items = @(& $Work) } }
    catch { Send-Ld @{ t = 'error'; section = $Name; text = $_.Exception.Message } }
}

function Invoke-LdRead {
    $script:Out = [Console]::OpenStandardOutput()
    Import-LdModule EmiCore $DryRun
    foreach ($m in 'EmiDisk', 'EmiTweaks', 'EmiPrivacy', 'EmiStartup', 'EmiDebloat', 'EmiSystem') { Import-LdModule $m }
    # Datos en una carpeta temporal propia: leer no deja nada en la del Toolkit
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('ld-lectura-' + $PID)
    try {
        Initialize-EmiCore -RootPath $Root -DataPath $tmp
        Send-Ld @{ t = 'hello'; edition = [string](Get-EmiWindowsEdition).Family; build = [int](Get-EmiWindowsBuild) }
        Invoke-LdSection 'tweaks' {
            Get-LdCatalog -Items (Get-EmiTweaks) -Readable (Get-LdReadableIds EmiTweaks Invoke-EmiTweak) -Try { param($id) Invoke-EmiTweak -Id $id }
            $on = [bool](Get-EmiFastStartup).Enabled
            @{ id = $FastStartup.Id; name = $FastStartup.Name; info = $FastStartup.Info; rec = $true; state = $(if ($on) { 'pending' } else { 'done' }); pending = [int]$on; checks = 1 }
        }
        Invoke-LdSection 'privacy' { Get-LdCatalog -Items (Get-EmiPrivacyItems) -Readable (Get-LdReadableIds EmiPrivacy Invoke-EmiPrivacyItem) -Try { param($id) Invoke-EmiPrivacyItem -Id $id } }
        Invoke-LdSection 'startup' {
            foreach ($s in @(Get-EmiStartupItems)) {
                if ($s -isnot [EmiItem]) { continue }
                @{ id = $s.Tag; name = $s.Name; info = $s.Detail; scope = $s.Category; rec = [bool]$s.Recommended; locked = [bool]$s.Locked; state = $(if ($s.Status -eq 'Activo') { 'pending' } else { 'done' }) }
            }
        }
        Invoke-LdSection 'apps' { foreach ($a in @(Get-LdApps)) { @{ id = $a.Id; name = $a.Name; info = $a.Info; rec = [bool]$a.Recommended; state = 'pending' } } }
        # Lo más lento, al final y de uno en uno: la pantalla se va llenando
        foreach ($c in (Get-LdCleanTargets)) {
            Invoke-LdSection 'clean' {
                $days = if ($c.PSObject.Properties['OlderThanDays']) { [int]$c.OlderThanDays } else { 0 }
                $size = if ($c.Id -eq 'Recycle') { [long](Get-EmiRecycleBinSize) }
                        elseif ($c.Id -eq 'Thumbs') { Get-LdSize $c.Path 0 '*cache*.db' }
                        elseif ($c.PSObject.Properties['IsProfileCache']) {
                            $n = [long]0
                            foreach ($p in @(Get-ChildItem -LiteralPath $c.Path -Directory -ErrorAction SilentlyContinue)) { $n += Get-LdSize (Join-Path $p.FullName 'cache2') }
                            $n
                        }
                        else { Get-LdSize $c.Path $days }
                @{ id = $c.Id; name = $c.Name; info = $c.Info; rec = [bool]$c.Safe; size = [long]$size; state = $(if ($size -eq 0) { 'done' } else { 'pending' }) }
            }
        }
        Send-Ld @{ t = 'end' }
    }
    finally { if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue } }
}

# ------------------------------- Aplicar ------------------------------

function Get-LdEntryKey {
    param($Entry)
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $h = $sha.ComputeHash($Utf8.GetBytes((ConvertTo-Json -InputObject $Entry -Depth 8 -Compress))) } finally { $sha.Dispose() }
    return -join ($h[0..11] | ForEach-Object { $_.ToString('x2') })
}

function Get-LdTouched {
    <#  Qué toca una entrada, para no deshacer una antigua con otra más nueva encima. #>
    param($Entry)
    switch ([string]$Entry.Kind) {
        'Registry' { return 'reg|' + $Entry.Path + '|' + $Entry.Name }
        'Service'  { return 'svc|' + $Entry.Name }
        'Task'     { return 'task|' + $Entry.TaskPath + $Entry.TaskName }
        'Firewall' { return 'fw|' + $Entry.RuleName }
        'File'     { return 'file|' + $Entry.Path }
    }
    return 'cmd|' + $Entry.Action + '|' + $Entry.PackageName + $Entry.Feature
}

function Read-LdLabels {
    $map = @{}
    if (Test-Path -LiteralPath $script:LabelFile) {
        try { foreach ($p in (ConvertFrom-Json -InputObject ([IO.File]::ReadAllText($script:LabelFile, $Utf8))).PSObject.Properties) { $map[$p.Name] = [string]$p.Value } } catch { }
    }
    return $map
}

function Save-LdText {
    param([string] $Path, [string] $Text)
    [IO.File]::WriteAllText($Path + '.nuevo', $Text, $Utf8)
    Move-Item -LiteralPath ($Path + '.nuevo') -Destination $Path -Force
}

function Save-LdHistory {
    <#  El diario del Toolkit solo lo leen los administradores. Aquí queda un resumen que
        LightDesktop puede enseñar sin pedir permiso: qué, cuándo y si se puede deshacer;
        nunca los valores. Lo aplicado desde LightDesktop va agrupado por ajuste. #>
    $labels = Read-LdLabels
    $keep = @{}
    $groups = New-Object System.Collections.ArrayList
    $entries = @(Get-EmiJournal)
    for ($i = $entries.Count - 1; $i -ge 0; $i--) {
        $e = $entries[$i]
        $key = Get-LdEntryKey $e
        $label = $labels[$key]
        if ($label) { $keep[$key] = $label }
        $back = [bool](Test-EmiHealthReversible $e)
        $last = if ($groups.Count) { $groups[$groups.Count - 1] } else { $null }
        if ($label -and $last -and $last.group -eq $label) {
            [void]$last.keys.Add($key); if ($back) { $last.back++ }
            continue
        }
        if ($groups.Count -ge 400) { continue }
        $keys = New-Object System.Collections.ArrayList
        [void]$keys.Add($key)
        [void]$groups.Add(@{
            group = $label; name = $(if ($label) { ($label -split '\|', 2)[1] } else { Get-EmiHealthEntryText $e })
            section = [string]$e.Module; when = [string]$e.Timestamp; keys = $keys; back = [int]$back
        })
    }
    Save-LdText $script:LabelFile (ConvertTo-Json -InputObject $keep -Compress)
    Save-LdText (Join-Path $script:StateDir 'historial.json') (ConvertTo-Json -InputObject @{ entries = $groups.ToArray() } -Depth 6 -Compress)
}

function Undo-LdEntry {
    <#  El mismo camino que «Deshacer» en el Toolkit, para una entrada. #>
    param([string] $Key)
    $entries = @(Get-EmiJournal)
    $at = -1
    for ($i = $entries.Count - 1; $i -ge 0; $i--) { if ((Get-LdEntryKey $entries[$i]) -eq $Key) { $at = $i; break } }
    if ($at -lt 0) { Write-EmiLog 'Ese cambio ya no está en el historial.' Warn; return 0 }
    $e = $entries[$at]
    $what = Get-LdTouched $e
    for ($i = $at + 1; $i -lt $entries.Count; $i++) {
        if ((Get-LdTouched $entries[$i]) -eq $what) { Write-EmiLog 'Hay un cambio más reciente sobre lo mismo: deshaz antes ese.' Warn; return 0 }
    }
    $why = Test-EmiUndoEntry $e
    if ($why) { Write-EmiLog "No se aplica: $why." Warn; return 0 }
    $r = [string](Invoke-EmiUndoEntry $e | Select-Object -Last 1)
    if ($r -notin 'Reverted', 'Irreversible') { Write-EmiLog 'No se pudo deshacer ahora; sigue en el historial.' Warn; return 0 }
    $rest = @(for ($k = 0; $k -lt $entries.Count; $k++) { if ($k -ne $at) { $entries[$k] } })
    Set-EmiJournalContent -Entries $rest
    if ($r -eq 'Irreversible') { Write-EmiLog 'Este cambio no guarda con qué deshacerlo: se quita del historial.' Warn; return 0 }
    return 1
}

function Invoke-LdPlan {
    param([string] $Encoded)
    $p = ConvertFrom-Json -InputObject $Utf8.GetString([Convert]::FromBase64String($Encoded))
    $me = [Security.Principal.WindowsIdentity]::GetCurrent()
    if (-not (New-Object Security.Principal.WindowsPrincipal($me)).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Hacen falta permisos de administrador.' }
    $home_ = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'LightDesktop'
    if ($Root -ne (Join-Path $home_ 'Toolkit')) { throw 'Con permisos de administrador solo se ejecuta desde Program Files.' }

    $script:StateDir = Join-Path $home_ 'Estado'
    $script:LabelFile = Join-Path $script:StateDir 'etiquetas.json'
    if (-not (Test-Path -LiteralPath $script:StateDir)) { New-Item -ItemType Directory -Path $script:StateDir | Out-Null }
    $script:Out = New-Object IO.FileStream((Join-Path $script:StateDir 'ultimo.jsonl'), [IO.FileMode]::Create, [IO.FileAccess]::Write, [IO.FileShare]::Read)
    $script:Changes = 0; $script:Warnings = 0; $freed = [long]0; $restore = $null; $cancelled = $false
    try {
        Send-Ld @{ t = 'run'; run = [string]$p.run }
        # Con la contraseña de otra cuenta se cambiaría el escritorio de esa cuenta, no el tuyo
        if ([string]$p.sid -ne $me.User.Value) { throw 'El permiso se dio con otra cuenta de administrador, y los cambios se harían en esa cuenta. No se ha tocado nada.' }

        $global:LdOnLog = { param($Message, $Level) if ($Level -in 'Warn', 'Error') { $script:Warnings++ }; Send-Ld @{ t = 'log'; level = $Level; text = $Message } }
        Import-LdModule EmiCore $Listener
        foreach ($m in 'EmiDisk', 'EmiTweaks', 'EmiPrivacy', 'EmiStartup', 'EmiDebloat', 'EmiSystem', 'EmiHealth') { Import-LdModule $m }
        Initialize-EmiCore -RootPath $Root

        # Lo pedido se cruza con el catálogo: nada que no esté en él llega a ejecutarse
        $steps = New-Object System.Collections.ArrayList
        $add = { param($Kind, $Id, $Name) [void]$steps.Add(@{ kind = $Kind; id = [string]$Id; name = [string]$Name }) }
        foreach ($x in (Get-LdCleanTargets)) { if (@($p.clean) -contains $x.Id) { & $add 'clean' $x.Id $x.Name } }
        foreach ($x in @(Get-EmiTweaks) + [pscustomobject]$FastStartup) { if (@($p.tweaks) -contains $x.Id) { & $add 'tweaks' $x.Id $x.Name } }
        foreach ($x in (Get-EmiPrivacyItems)) { if (@($p.privacy) -contains $x.Id) { & $add 'privacy' $x.Id $x.Name } }
        if (@($p.startup_off).Count + @($p.startup_on).Count -gt 0) {
            foreach ($x in @(Get-EmiStartupItems)) {
                if ($x -isnot [EmiItem] -or $x.Locked) { continue }
                if (@($p.startup_off) -contains $x.Tag) { & $add 'startup_off' $x.Tag $x.Name }
                elseif (@($p.startup_on) -contains $x.Tag) { & $add 'startup_on' $x.Tag $x.Name }
            }
        }
        if (@($p.apps).Count -gt 0) { foreach ($x in @(Get-LdApps)) { if (@($p.apps) -contains $x.Id) { & $add 'apps' $x.Id $x.Name } } }
        foreach ($k in @($p.undo)) { if ([string]$k -match '^[0-9a-f]{24}$') { & $add 'undo' $k 'Deshacer un cambio' } }

        $cancel = $null
        try { $cancel = [Threading.EventWaitHandle]::OpenExisting('Local\LightDesktop-Optimizar-' + [string]$p.run) } catch { }

        Send-Ld @{ t = 'steps'; total = $steps.Count }
        if ($p.restore) {
            Send-Ld @{ t = 'step'; n = 0; name = 'Creando un punto de restauracion' }
            $restore = [bool](@(New-EmiRestorePoint)[-1])
        }
        $labels = Read-LdLabels
        $n = 0
        foreach ($s in $steps) {
            if ($cancel -and $cancel.WaitOne(0)) { $cancelled = $true; break }
            $n++
            Send-Ld @{ t = 'step'; n = $n; name = $s.name; kind = $s.kind; id = $s.id }
            $before = @(Get-EmiJournal).Count
            $made = 0
            try {
                switch ($s.kind) {
                    'clean'       { $freed += [long](@(Invoke-EmiCleanup -Ids @($s.id))[-1]) }
                    'tweaks'      { $made = if ($s.id -eq $FastStartup.Id) { [int][bool](@(Disable-EmiFastStartup)[-1]) } else { [int](@(Invoke-EmiTweak -Id $s.id)[-1]) } }
                    'privacy'     { $made = [int](@(Invoke-EmiPrivacyItem -Id $s.id)[-1]) }
                    'startup_off' { $made = [int][bool](@(Disable-EmiStartupItem -Tag $s.id)[-1]) }
                    'startup_on'  { $made = [int][bool](@(Enable-EmiStartupItem -Tag $s.id)[-1]) }
                    'apps'        { $made = [int](@(Invoke-EmiDebloatItem -Id $s.id)[-1]) }
                    'undo'        { $made = [int](@(Undo-LdEntry $s.id)[-1]) }
                }
            } catch { Write-EmiLog "$($s.name): $($_.Exception.Message)" Error }
            $script:Changes += $made
            if ($s.kind -ne 'undo') {
                $now = @(Get-EmiJournal)
                for ($i = $before; $i -lt $now.Count; $i++) { $labels[(Get-LdEntryKey $now[$i])] = [string]$p.run + '-' + $n + '|' + $s.name }
            }
            Send-Ld @{ t = 'did'; n = $n; made = $made; freed = $freed }
        }
        Save-LdText $script:LabelFile (ConvertTo-Json -InputObject $labels -Compress)
        Save-LdHistory
        Send-Ld @{ t = 'end'; ok = $true; changes = $script:Changes; freed = $freed; warnings = $script:Warnings; restore = $restore; cancelled = $cancelled }
    }
    catch { Send-Ld @{ t = 'end'; ok = $false; text = $_.Exception.Message; changes = $script:Changes; freed = $freed }; exit 1 }
    finally { $script:Out.Dispose() }
}

if ($Plan) { Invoke-LdPlan $Plan }
elseif ($Read) { Invoke-LdRead }
