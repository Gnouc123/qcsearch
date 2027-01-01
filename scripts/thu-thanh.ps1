# Thử thanh QCsearch thay taskbar trên máy thật. Không cần quyền admin, không cài gì, xong thì trả taskbar như cũ.
#   -Folder  thư mục có qcbar.exe, qcshell.exe và "Tra ve Taskbar.cmd"
#   -Out     nơi để ảnh chụp và kết quả (ảnh có thể chứa nội dung riêng: đừng đưa lên mạng)
#   -Kills   số lần đóng ngang thanh
param([Parameter(Mandatory)][string]$Folder, [Parameter(Mandatory)][string]$Out, [int]$Kills = 20)
$ErrorActionPreference = 'Stop'
$OutputEncoding = [Console]::OutputEncoding = [Text.Encoding]::UTF8
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type -Namespace QC -Name T -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr a, IntPtr b, string c, string d);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("shell32.dll")] public static extern IntPtr SHAppBarMessage(int m, ref D d);
[DllImport("user32.dll")] static extern bool SystemParametersInfo(int a, int b, ref R r, int c);
[StructLayout(LayoutKind.Sequential)] struct R { public int l, t, r, b; }
public static int WorkBottom() { var r = new R(); SystemParametersInfo(48, 0, ref r, 0); return r.b; }
[StructLayout(LayoutKind.Sequential)] public struct D { public int size; public IntPtr h; public int m; public int e; public int l; public int t; public int r; public int b; public IntPtr p; }
'@
[void][QC.T]::SetProcessDPIAware()
$file = Join-Path $env:LOCALAPPDATA 'QCsearch\thanh\taskbar-cu.txt'

function Test-Window([string]$Class, [string]$Process) {
    $h = [IntPtr]::Zero
    while (($h = [QC.T]::FindWindowEx([IntPtr]::Zero, $h, $Class, [NullString]::Value)) -ne [IntPtr]::Zero) {
        $id = [uint32]0; [void][QC.T]::GetWindowThreadProcessId($h, [ref]$id)
        $name = (Get-Process -Id $id -ErrorAction SilentlyContinue).ProcessName
        if ($name -eq $Process -and [QC.T]::IsWindowVisible($h)) { return $true }
    }
    $false
}
function Test-Bar { Test-Window 'QCsearch.Thanh' 'qcbar' }
function Test-Stock { Test-Window 'Shell_TrayWnd' 'explorer' }
function Get-State { $d = New-Object QC.T+D; $d.size = [Runtime.InteropServices.Marshal]::SizeOf($d); [int][QC.T]::SHAppBarMessage(4, [ref]$d) }
function Wait-For([scriptblock]$What, [double]$Seconds = 5) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (-not (& $What)) { if ($clock.Elapsed.TotalSeconds -gt $Seconds) { return -1 }; Start-Sleep -Milliseconds 15 }
    [int]$clock.ElapsedMilliseconds
}
function Say([string]$Name, [bool]$Ok, [string]$More = '') {
    $line = "$(if ($Ok) { 'ĐẠT' } else { 'KHÔNG ĐẠT' }): $Name $More"
    $line | Tee-Object -Append (Join-Path $Out 'ket-qua.txt')
}
function Save-Screen([string]$Name) {
    $b = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $i = New-Object Drawing.Bitmap $b.Width, $b.Height
    [Drawing.Graphics]::FromImage($i).CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size)
    $i.Save((Join-Path $Out "$Name.png"))
}
function Start-Watcher { Start-Process (Join-Path $Folder 'qcshell.exe') '--canh-thanh' }
function Stop-Ours([string[]]$Names) { Get-Process $Names -ErrorAction SilentlyContinue | Stop-Process -Force }
function Get-Work { [Windows.Forms.SystemInformation]::WorkingArea.ToString() }

if (Get-Process qcbar, qcshell -ErrorAction SilentlyContinue) { throw 'Thanh đang chạy, hãy trả taskbar trước.' }
Set-Content (Join-Path $Out 'ket-qua.txt') (Get-Date) -Encoding utf8
$state = Get-State; $work = Get-Work
Save-Screen '0-truoc'
try {
    Start-Watcher
    $ms = Wait-For { (Test-Bar) -and -not (Test-Stock) } 10
    Say 'mở thanh, ẩn taskbar' ($ms -ge 0) "$ms ms"
    Start-Sleep 3
    Save-Screen '1-thanh'
    Say 'chỗ của cửa sổ phóng to' ((1..10 | ForEach-Object { Start-Sleep -Milliseconds 300; [Windows.Forms.Screen]::PrimaryScreen.Bounds.Bottom - [QC.T]::WorkBottom() }) -notcontains 0) "trước $work, nay $(Get-Work)"

    $p = Get-Process qcbar; $cpu = $p.TotalProcessorTime.TotalMilliseconds
    Start-Sleep 20
    $p.Refresh()
    $private = (Get-Counter "\Process(qcbar)\Working Set - Private" -ErrorAction SilentlyContinue).CounterSamples.CookedValue
    Say 'lúc để yên 20 giây' $true "CPU $([int]($p.TotalProcessorTime.TotalMilliseconds - $cpu)) ms, RAM riêng $([math]::Round($private / 1MB, 1)) MB, RAM $([math]::Round($p.WorkingSet64 / 1MB, 1)) MB, handle $($p.HandleCount)"

    $times = foreach ($n in 1..$Kills) {
        Stop-Ours qcbar
        Wait-For { (Test-Bar) -or (Test-Stock) } 5
        if (Test-Stock) {
            # Hỏng ba lần trong một phút nên người canh đã thôi; mở lại để thử tiếp.
            Stop-Ours qcshell
            Start-Watcher
            [void](Wait-For { Test-Bar } 10)
        }
    }
    Say "đóng ngang $Kills lần" (-not ($times | Where-Object { $_ -lt 0 -or $_ -gt 3000 })) "ms: $($times -join ' ')"

    Stop-Ours qcshell; Stop-Ours qcbar
    Start-Sleep -Milliseconds 300
    Say 'giết cả hai thì taskbar đang ẩn' (-not (Test-Stock))
    & cmd.exe /c "`"$(Join-Path $Folder 'Tra ve Taskbar.cmd')`" /im-lang" | Out-Null
    Say 'Tra ve Taskbar.cmd' ((Wait-For { Test-Stock }) -ge 0 -and (Get-State) -eq $state -and -not (Test-Path $file)) "trạng thái $state, nay $(Get-State)"

    # Cách dự phòng trong file đó, khi không còn qcbar.exe.
    Start-Watcher; [void](Wait-For { Test-Bar } 10); Stop-Ours qcshell; Stop-Ours qcbar
    $alone = Join-Path $Out 'rieng'; New-Item -ItemType Directory -Force $alone | Out-Null
    Copy-Item (Join-Path $Folder 'Tra ve Taskbar.cmd') $alone
    & cmd.exe /c "`"$(Join-Path $alone 'Tra ve Taskbar.cmd')`" /im-lang" | Out-Null
    Say 'Tra ve Taskbar.cmd khi thiếu qcbar.exe' ((Wait-For { Test-Stock }) -ge 0 -and (Get-State) -eq $state -and -not (Test-Path $file))

    Start-Watcher; [void](Wait-For { Test-Bar } 10)
    Start-Process (Join-Path $Folder 'qcbar.exe') '--dong' -Wait
    Start-Sleep 1
    Say 'tắt bình thường' ((Wait-For { (Test-Stock) -and -not (Get-Process qcbar, qcshell -ErrorAction SilentlyContinue) }) -ge 0 -and (Get-State) -eq $state)

    $wrong = foreach ($wait in 0, 50, 150, 300, 500, 1000, 0, 50, 150, 300) {
        Start-Watcher; [void](Wait-For { Test-Bar } 10); Start-Sleep -Milliseconds $wait
        Start-Process (Join-Path $Folder 'qcbar.exe') '--dong' -Wait
        Start-Sleep -Milliseconds 1500
        if (-not (Test-Stock) -or (Test-Path $file)) { $wait; Start-Process (Join-Path $Folder 'qcbar.exe') '--tra-taskbar' -Wait }
    }
    Say 'tắt ngay khi vừa mở, 10 lần' (-not $wrong) "hỏng ở: $wrong"
} finally {
    Stop-Ours qcshell; Stop-Ours qcbar
    Start-Process (Join-Path $Folder 'qcbar.exe') '--tra-taskbar' -Wait
    Start-Sleep 1
    Say 'cuối cùng taskbar Windows đã về' ((Test-Stock) -and (Get-Work) -eq $work) "$(Get-Work)"
    Save-Screen '9-sau'
}
