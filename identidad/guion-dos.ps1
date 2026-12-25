Add-Type -AssemblyName System.Windows.Forms; $f = New-Object Windows.Forms.Form; $f.Text = 'Ventana dos'; [Windows.Forms.Application]::Run($f)
