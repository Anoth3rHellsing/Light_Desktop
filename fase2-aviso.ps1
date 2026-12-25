param([string]$Mode)
$ErrorActionPreference = 'Stop'
[void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
[void][Windows.UI.Notifications.Management.UserNotificationListener, Windows.UI.Notifications.Management, ContentType = WindowsRuntime]
[void][Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom, ContentType = WindowsRuntime]
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$id = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
$asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | Select-Object -First 1
function Await($op, [type]$type) { $t = $asTask.MakeGenericMethod($type).Invoke($null, @($op)); if ($t.Wait(8000)) { $t.Result } else { throw 'sin respuesta en 8 s' } }
if ($Mode -eq 'enviar') {
    $xml = New-Object Windows.Data.Xml.Dom.XmlDocument
    $xml.LoadXml('<toast duration="long"><visual><binding template="ToastGeneric"><text>Aviso de CI</text><text>Enviado para saber si se ve</text></binding></visual></toast>')
    $n = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($id)
    "permiso del emisor: $($n.Setting)"
    $n.Show((New-Object Windows.UI.Notifications.ToastNotification $xml))
} else {
    try { "guardados en el historial: $(@([Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory($id)).Count)" } catch { "historial: $($_.Exception.Message)" }
    try {
        $l = [Windows.UI.Notifications.Management.UserNotificationListener]::Current
        "acceso de escucha: $($l.GetAccessStatus())"
        "al pedirlo: $(Await $l.RequestAccessAsync() ([Windows.UI.Notifications.Management.UserNotificationListenerAccessStatus]))"
        $list = Await $l.GetNotificationsAsync([Windows.UI.Notifications.NotificationKinds]::Toast) ([System.Collections.Generic.IReadOnlyList[Windows.UI.Notifications.UserNotification]])
        "avisos leídos: $($list.Count)"
        foreach ($u in $list) { $b = $u.Notification.Visual.GetBinding([Windows.UI.Notifications.KnownNotificationBindings]::ToastGeneric); "leído: $(@($b.GetTextElements() | ForEach-Object Text) -join ' / ')" }
    } catch { "escucha: $($_.Exception.GetBaseException().Message)" }
}
