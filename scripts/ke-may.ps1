# Kê máy cho kế hoạch thay taskbar (giai đoạn 0). CHỈ ĐỌC, không đổi gì.
# Kết quả có thể có tên người, tên máy: lưu ngoài repo.
# Chạy: powershell -NoProfile -ExecutionPolicy Bypass -File ke-may.ps1 [-Rounds 3] [-PauseSeconds 60]
# Có quyền quản trị thì biết thêm BitLocker, Shell Launcher và các tính năng Windows.
param([int]$Rounds = 3, [int]$PauseSeconds = 60)
$ErrorActionPreference = 'Continue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8

function Section($name) { "`n== $name ==" }
function Try-Read($what, [scriptblock]$read) {
    try { & $read } catch { "${what}: không đọc được ($($_.Exception.Message.Trim()))" }
}

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators')
"Quyền quản trị: $admin"

Section 'Windows'
$os = Get-CimInstance Win32_OperatingSystem
$nt = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
"$($os.Caption) | $($nt.EditionID) $($nt.DisplayVersion) | build $($nt.CurrentBuild).$($nt.UBR)"
"RAM: $([math]::Round($os.TotalVisibleMemorySize / 1MB, 1)) GB, trống $([math]::Round($os.FreePhysicalMemory / 1MB, 1)) GB"
"CPU: $((Get-CimInstance Win32_Processor).Name)"
"Mở máy lúc: $($os.LastBootUpTime)"

Section 'Màn hình và taskbar'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -Namespace KeMay -Name Win -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")] public static extern uint GetDpiForSystem();
[StructLayout(LayoutKind.Sequential)] public struct AppBar {
    public int size; public IntPtr window; public uint message; public uint edge;
    public int left, top, right, bottom; public IntPtr param; }
[DllImport("shell32.dll")] public static extern IntPtr SHAppBarMessage(uint what, ref AppBar data);
'@
[void][KeMay.Win]::SetProcessDPIAware()
[Windows.Forms.Screen]::AllScreens | ForEach-Object { "$($_.DeviceName) chính=$($_.Primary) khung=$($_.Bounds) vùng làm việc=$($_.WorkingArea)" }
"Mức phóng: $([math]::Round([KeMay.Win]::GetDpiForSystem() / 96 * 100))%"
$bar = New-Object KeMay.Win+AppBar
$bar.size = [Runtime.InteropServices.Marshal]::SizeOf($bar)
$state = [KeMay.Win]::SHAppBarMessage(4, [ref]$bar).ToInt64()
[void][KeMay.Win]::SHAppBarMessage(5, [ref]$bar)
"Taskbar: cạnh $(@('trái', 'trên', 'phải', 'dưới')[$bar.edge]), khung $($bar.left),$($bar.top),$($bar.right),$($bar.bottom), trạng thái $state (1 = tự ẩn)"
Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' |
    Select-Object TaskbarSmallIcons, TaskbarGlomLevel, MMTaskbarEnabled, TaskbarSizeMove, ShowCortanaButton, ShowTaskViewButton | Format-List | Out-String
Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' |
    Select-Object AppsUseLightTheme, SystemUsesLightTheme | Format-List | Out-String

Section 'Tài khoản'
Try-Read 'Tài khoản' {
    $admins = (Get-LocalGroupMember -SID 'S-1-5-32-544').SID.Value
    Get-LocalUser | Where-Object Enabled | ForEach-Object { "$($_.Name) | quản trị=$($admins -contains $_.SID.Value) | lần cuối $($_.LastLogon)" }
}

Section 'BitLocker'
Try-Read 'BitLocker' { Get-BitLockerVolume -ErrorAction Stop | ForEach-Object { "$($_.MountPoint) $($_.VolumeStatus), bảo vệ $($_.ProtectionStatus)" } }

Section 'File của Windows'
foreach ($name in 'ShellAppRuntime.exe', 'CustomShellHost.exe', 'eshell.exe') {
    "${name}: $(if (Test-Path "$env:windir\System32\$name") { 'CÓ' } else { 'không có' })"
}
foreach ($file in "$env:windir\explorer.exe", "$env:windir\SysWOW64\explorer.exe") {
    "$file | $((Get-Item $file).Length) byte | $((Get-Item $file).VersionInfo.FileVersion)"
    fsutil hardlink list $file
}

Section 'Shell Launcher và Hyper-V'
if ($admin) {
    foreach ($feature in 'Client-DeviceLockdown', 'Client-EmbeddedShellLauncher', 'Microsoft-Hyper-V-All') {
        Try-Read $feature { "${feature}: $((Get-WindowsOptionalFeature -Online -FeatureName $feature -ErrorAction Stop).State)" }
    }
} else { 'Cần quyền quản trị để biết tính năng nào đang bật.' }
systeminfo | Select-String 'Hyper-V|VM Monitor|Virtualization|Second Level|Data Execution' | ForEach-Object { $_.Line.Trim() }
"Shell đang đặt: HKLM='$((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon').Shell)' HKCU='$((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon' -ErrorAction SilentlyContinue).Shell)'"

Section 'App tự chạy'
# Chỉ in tên, không in dòng lệnh: dòng lệnh có thể có khóa hay mật khẩu.
foreach ($key in 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run', 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Run',
    'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\RunOnce') {
    $names = (Get-Item $key -ErrorAction SilentlyContinue).Property
    "${key}: $(if ($names) { $names -join ', ' } else { '(trống)' })"
}
foreach ($folder in 'Startup', 'CommonStartup') {
    $names = (Get-ChildItem ([Environment]::GetFolderPath($folder)) -ErrorAction SilentlyContinue).Name
    "${folder}: $(if ($names) { $names -join ', ' } else { '(trống)' })"
}
foreach ($kind in 'Run', 'Run32', 'StartupFolder') {
    foreach ($root in 'HKCU:', 'HKLM:') {
        $item = Get-Item "$root\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\$kind" -ErrorAction SilentlyContinue
        foreach ($name in $item.Property) { if ($item.GetValue($name)[0] -band 1) { "Đã tắt: $name ($root $kind)" } }
    }
}

Section 'App từng có biểu tượng cạnh đồng hồ'
Get-ChildItem 'HKCU:\Control Panel\NotifyIconSettings' -ErrorAction SilentlyContinue | ForEach-Object { Split-Path $_.GetValue('ExecutablePath') -Leaf }
# Windows 10: đọc tên các nút ngay trên taskbar.
Try-Read 'Khay' {
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
    $root = [Windows.Automation.AutomationElement]::RootElement
    foreach ($class in 'Shell_TrayWnd', 'NotifyIconOverflowWindow') {
        $byClass = New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ClassNameProperty, $class)
        $window = $root.FindFirst('Children', $byClass)
        if ($window) {
            $isButton = New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Button)
            $found = $window.FindAll('Descendants', $isButton)
            # Windows 10 giấu các biểu tượng khỏi cách đọc này; phải nhìn bằng mắt.
            if ($found.Count -eq 0) { "${class}: không đọc được" }
            foreach ($b in $found) { "${class}: $($b.Current.ClassName) | $($b.Current.Name -replace '\s+', ' ')" }
        }
    }
}

Section 'App Store ngoài loại đi kèm Windows'
Try-Read 'App Store' { Get-AppxPackage | Where-Object { $_.SignatureKind -eq 'Store' -and -not $_.IsFramework } | ForEach-Object { $_.Name } }

Section 'Pin, loa, mạng'
Get-CimInstance Win32_Battery | ForEach-Object { "Pin: $($_.EstimatedChargeRemaining)%, trạng thái $($_.BatteryStatus)" }
Get-CimInstance Win32_SoundDevice | ForEach-Object { "Loa: $($_.Name)" }
Get-NetAdapter -Physical -ErrorAction SilentlyContinue | ForEach-Object { "Mạng: $($_.InterfaceDescription) $($_.Status)" }

Section 'RAM riêng của phần Explorer đang lo (MB)'
for ($i = 1; $i -le $Rounds; $i++) {
    "Lần $i, $(Get-Date -Format HH:mm:ss)"
    $private = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process
    foreach ($name in 'explorer', 'StartMenuExperienceHost', 'ShellExperienceHost', 'SearchApp', 'qcsearch', 'qcsearch-svc') {
        $all = @($private | Where-Object { $_.Name -eq $name -or $_.Name -like "$name#*" })
        if ($all) {
            $mb = [math]::Round(($all | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB, 1)
            $commit = [math]::Round(($all | Measure-Object PrivateBytes -Sum).Sum / 1MB, 1)
            "  ${name}: $($all.Count) tiến trình, RAM riêng $mb, đã cấp $commit"
        } else { "  ${name}: không chạy" }
    }
    if ($i -lt $Rounds) { Start-Sleep $PauseSeconds }
}
