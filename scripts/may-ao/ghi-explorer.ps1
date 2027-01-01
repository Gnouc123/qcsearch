# Chạy trong máy ảo: ghi mỗi lần explorer.exe được mở và chương trình nào mở nó. PowerShell quyền admin.
#   -Minutes  theo dõi bao lâu;  -Out  file kết quả
param([int]$Minutes = 30, [string]$Out = "$env:PUBLIC\explorer-duoc-mo.txt")
$ErrorActionPreference = 'Stop'
"$(Get-Date -Format s) bắt đầu; đang chạy: $(@(Get-Process explorer -ErrorAction SilentlyContinue).Count)" | Set-Content $Out -Encoding utf8
Register-CimIndicationEvent -Query "SELECT * FROM Win32_ProcessStartTrace WHERE ProcessName='explorer.exe'" -SourceIdentifier QcExplorer
try {
    $end = (Get-Date).AddMinutes($Minutes)
    while ((Get-Date) -lt $end) {
        $e = Wait-Event -SourceIdentifier QcExplorer -Timeout 10
        if (-not $e) { continue }
        Remove-Event -EventIdentifier $e.EventIdentifier
        $new = $e.SourceEventArgs.NewEvent
        $parent = (Get-Process -Id $new.ParentProcessID -ErrorAction SilentlyContinue).ProcessName
        "$(Get-Date -Format s) explorer $($new.ProcessID) do $parent ($($new.ParentProcessID)) mở" | Add-Content $Out -Encoding utf8
    }
} finally { Unregister-Event -SourceIdentifier QcExplorer }
Get-Content $Out -Encoding utf8
