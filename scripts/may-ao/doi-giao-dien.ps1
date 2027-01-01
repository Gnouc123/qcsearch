# Đổi giao diện Windows trong MÁY ẢO. Chạy trong máy ảo, PowerShell quyền admin, bằng chính tài khoản cần đổi.
# Không chạy trên máy thật: thấy không phải máy ảo Hyper-V thì dừng. Chưa chạy thử trên máy nào.
#   -Cach  S1: Shell Launcher;  S2: giá trị Shell trong HKCU;  Explorer: trở về như cũ
param([Parameter(Mandatory)][ValidateSet('S1', 'S2', 'Explorer')][string]$Cach)
$ErrorActionPreference = 'Stop'
if ((Get-CimInstance Win32_ComputerSystem).Model -ne 'Virtual Machine') { throw 'Đây không phải máy ảo. Không đổi gì.' }
$shell = Join-Path $env:ProgramFiles 'QCsearch\qcshell.exe'
$rescue = Join-Path $env:ProgramFiles 'QCsearch\Khoi-phuc-Explorer.cmd'
$winlogon = 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon'
foreach ($f in $shell, $rescue) { if (-not (Test-Path $f)) { throw "Thiếu $f. Hãy cài QCsearch trước." } }

# Ghi trạng thái cũ ra đĩa trước khi đổi.
$old = Join-Path $env:ProgramData 'qc-thu-giao-dien-cu.txt'
if (-not (Test-Path $old)) {
    "Shell HKCU: $((Get-ItemProperty $winlogon -Name Shell -ErrorAction SilentlyContinue).Shell)" | Set-Content $old -Encoding utf8
}

# Chỉ SYSTEM đổi được cấu hình Shell Launcher.
function Invoke-AsSystem([string]$Body) {
    $name = 'QCsearch thu giao dien'
    $file = Join-Path $env:windir 'Temp\qc-thu-giao-dien.ps1'
    Set-Content $file $Body -Encoding utf8
    $action = New-ScheduledTaskAction -Execute powershell.exe -Argument "-NoProfile -ExecutionPolicy Bypass -File `"$file`""
    Register-ScheduledTask -TaskName $name -Action $action -User SYSTEM -RunLevel Highest -Force | Out-Null
    try {
        Start-ScheduledTask -TaskName $name
        $end = (Get-Date).AddSeconds(50)
        do { Start-Sleep -Milliseconds 500 } while ((Get-ScheduledTask -TaskName $name).State -eq 'Running' -and (Get-Date) -lt $end)
        $code = (Get-ScheduledTaskInfo -TaskName $name).LastTaskResult
        if ($code -ne 0) { throw "Không đổi được cấu hình Shell Launcher, mã $code" }
    } finally {
        Unregister-ScheduledTask -TaskName $name -Confirm:$false
        Remove-Item $file
    }
}

if ($Cach -eq 'Explorer') {
    & cmd.exe /c "`"$rescue`" /im-lang"
    Remove-Item (Join-Path $env:ProgramData 'QCsearch\ve-explorer.txt') -ErrorAction SilentlyContinue
    return 'Đã trả Explorer. Đăng xuất rồi đăng nhập lại.'
}

Remove-Item (Join-Path $env:ProgramData 'QCsearch\ve-explorer.txt') -ErrorAction SilentlyContinue
if ($Cach -eq 'S2') {
    Set-ItemProperty $winlogon -Name Shell -Value "`"$shell`""
    return 'Đã khai S2. Đăng xuất rồi đăng nhập lại.'
}

$feature = Get-WindowsOptionalFeature -Online -FeatureName Client-EmbeddedShellLauncher
if ($feature.State -ne 'Enabled') {
    Enable-WindowsOptionalFeature -Online -FeatureName Client-EmbeddedShellLauncher -All -NoRestart | Out-Null
    return 'Đã bật Shell Launcher. Khởi động lại máy ảo rồi chạy lại lệnh này.'
}
$id = [guid]::NewGuid().ToString('B').ToUpper()
$user = [Security.SecurityElement]::Escape([Security.Principal.WindowsIdentity]::GetCurrent().Name)
$xml = @"
<?xml version="1.0" encoding="utf-8"?>
<ShellLauncherConfiguration xmlns="http://schemas.microsoft.com/ShellLauncher/2018/Configuration" xmlns:V2="http://schemas.microsoft.com/ShellLauncher/2019/Configuration">
  <Profiles>
    <DefaultProfile><Shell Shell="%SystemRoot%\explorer.exe"/></DefaultProfile>
    <Profile Id="$id">
      <Shell Shell="&quot;$shell&quot;" V2:AppType="Desktop" V2:AllAppsFullScreen="false"><DefaultAction Action="RestartShell"/></Shell>
    </Profile>
  </Profiles>
  <Configs><Config><Account Name="$user"/><Profile Id="$id"/></Config></Configs>
</ShellLauncherConfiguration>
"@
$text = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($xml))
Invoke-AsSystem @"
`$ErrorActionPreference = 'Stop'
`$xml = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('$text'))
`$o = Get-CimInstance -Namespace root/cimv2/mdm/dmmap -ClassName MDM_AssignedAccess
`$o.ShellLauncher = [Net.WebUtility]::HtmlEncode(`$xml)
Set-CimInstance -CimInstance `$o
"@
'Đã khai S1. Đăng xuất rồi đăng nhập lại.'
