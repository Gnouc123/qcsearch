@echo off
rem Tra lai taskbar cua Windows khi thanh QCsearch bi hong. Khong can quyen admin. Bam dup de chay.
rem Lam theo thu tu: dong nguoi canh va thanh, bo tu chay, roi tra taskbar bang hai cach doc lap.
setlocal
echo Dang tra lai taskbar cua Windows...
taskkill /f /im qcshell.exe >nul 2>&1
taskkill /f /im qcbar.exe >nul 2>&1
reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v QCsearchThanh /f >nul 2>&1
if exist "%~dp0qcbar.exe" start "" /wait "%~dp0qcbar.exe" --tra-taskbar
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
 "$f = Join-Path $env:LOCALAPPDATA 'QCsearch\thanh\taskbar-cu.txt';" ^
 "Add-Type -Namespace QC -Name W -MemberDefinition '[DllImport(\"user32.dll\", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr a, IntPtr b, string c, string d); [DllImport(\"user32.dll\")] public static extern bool ShowWindow(IntPtr h, int n); [StructLayout(LayoutKind.Sequential)] public struct D { public int size; public IntPtr h; public int m; public int e; public int l; public int t; public int r; public int b; public IntPtr p; } [DllImport(\"shell32.dll\")] public static extern IntPtr SHAppBarMessage(int m, ref D d);';" ^
 "foreach ($c in 'Shell_TrayWnd', 'Shell_SecondaryTrayWnd') { $h = [IntPtr]::Zero; while (($h = [QC.W]::FindWindowEx([IntPtr]::Zero, $h, $c, [NullString]::Value)) -ne [IntPtr]::Zero) { [void][QC.W]::ShowWindow($h, 8) } };" ^
 "if (Test-Path $f) { $d = New-Object QC.W+D; $d.size = [Runtime.InteropServices.Marshal]::SizeOf($d); $n = 0; [void][int]::TryParse((Get-Content $f -Raw), [ref]$n); $d.p = [IntPtr]($n -band 3); [void][QC.W]::SHAppBarMessage(10, [ref]$d); Remove-Item $f }"
echo Xong. Neu van chua thay taskbar: nhan Ctrl+Shift+Esc, tim "Windows Explorer", bam chuot phai, chon Restart.
if not "%1"=="/im-lang" pause
