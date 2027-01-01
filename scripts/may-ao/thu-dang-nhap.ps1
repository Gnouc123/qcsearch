# Chạy trên máy thật: khởi động lại MÁY ẢO nhiều lần, đo từ lúc đăng nhập đến lúc thanh chạy.
# Máy ảo phải tự đăng nhập (trong máy ảo chạy netplwiz, bỏ chọn ô "phải nhập mật khẩu"). Chưa chạy thử trên máy nào.
#   -Times  số lần; kế hoạch cần 20, nên chia làm nhiều đợt 5 lần
param([string]$Name = 'QC-thu', [int]$Times = 5, [Parameter(Mandatory)][pscredential]$Credential, [string]$Out = '.\dang-nhap.csv')
$ErrorActionPreference = 'Stop'
$look = {
    $all = Get-Process qcshell, qcbar, qcsearch, explorer, userinit -ErrorAction SilentlyContinue
    $at = { param($n) ($all | Where-Object ProcessName -eq $n | Sort-Object StartTime | Select-Object -First 1).StartTime }
    $logon = (Get-CimInstance Win32_LogonSession -Filter 'LogonType=2' | Sort-Object StartTime -Descending | Select-Object -First 1).StartTime
    [pscustomobject]@{ Logon = $logon; Shell = & $at qcshell; Bar = & $at qcbar; Search = & $at qcsearch
        Explorer = @($all | Where-Object ProcessName -eq explorer).Count
        Boot = (Get-CimInstance Win32_OperatingSystem).LastBootUpTime }
}
$boot = (Invoke-Command -VMName $Name -Credential $Credential -ScriptBlock $look).Boot
for ($i = 1; $i -le $Times; $i++) {
    Restart-VM -Name $Name -Force
    $end = (Get-Date).AddMinutes(4); $r = $null
    do {
        Start-Sleep 3
        try { $r = Invoke-Command -VMName $Name -Credential $Credential -ScriptBlock $look } catch { $r = $null }
    } until (($r -and $r.Boot -ne $boot -and $r.Bar) -or (Get-Date) -gt $end)
    $ok = [bool]($r -and $r.Boot -ne $boot -and $r.Bar)
    if ($r) { $boot = $r.Boot }
    $seconds = $null; $left = $null
    if ($ok -and $r.Logon) { $seconds = [math]::Round(($r.Bar - $r.Logon).TotalSeconds, 1) }
    if ($r) { $left = $r.Explorer }
    $row = [pscustomobject]@{ Lan = $i; Dat = $ok; Giay = $seconds; QCsearch = [bool]($r -and $r.Search); Explorer = $left }
    $row | Export-Csv $Out -Append -NoTypeInformation -Encoding utf8
    $row
    # Màn hình đen mà thanh vẫn chạy thì cách đo này không biết: nhìn máy ảo ở mỗi lần.
}
