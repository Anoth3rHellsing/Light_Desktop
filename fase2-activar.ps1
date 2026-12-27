param([string]$Mode, [string]$Target, [string]$Arguments)
if ($Mode -eq 'abrir') { (New-Object -ComObject Shell.Application).ShellExecute($Target, $Arguments); 'enviado'; exit }
Add-Type @"
using System; using System.Runtime.InteropServices;
[ComImport, Guid("45BA127D-10A8-46EA-8AB7-56EA9078943C")] public class F2Activator {}
[ComImport, Guid("2e941141-7f97-4756-ba1d-9decde894a3d"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IF2Activation { [PreserveSig] int ActivateApplication([MarshalAs(UnmanagedType.LPWStr)] string id, [MarshalAs(UnmanagedType.LPWStr)] string args, int options, out uint pid); }
public static class F2App { public static string Activate(string id) { uint pid = 0; int hr = ((IF2Activation)new F2Activator()).ActivateApplication(id, null, 2, out pid); return "0x" + hr.ToString("X8") + " pid " + pid; } }
"@
[F2App]::Activate($Target)
