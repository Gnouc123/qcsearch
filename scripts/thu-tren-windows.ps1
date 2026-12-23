# Thử QCsearch trên ổ NTFS thật của Windows, bằng một ổ ảo tạo rồi xóa. Không đụng tới ổ dữ liệu.
# Cần chạy bằng quyền admin.
#   -Tests    thư mục chứa các file .exe đã biên dịch (bài kiểm tra và qcsearch-svc.exe)
#   -Service  thử thêm việc cài, hỏi và gỡ dịch vụ (dịch vụ sẽ lập chỉ mục mọi ổ NTFS trong lúc thử)
param([Parameter(Mandatory)][string]$Tests, [switch]$Service)
$ErrorActionPreference = 'Stop'
$OutputEncoding = [Console]::OutputEncoding = [Text.Encoding]::UTF8

function Invoke-DiskPart([string[]]$Lines) {
    $file = New-TemporaryFile
    $Lines | Set-Content $file -Encoding ascii
    $out = diskpart.exe /s $file
    $code = $LASTEXITCODE
    Remove-Item $file
    if ($code -ne 0) { throw "diskpart: $out" }
}

function Check([string]$What) {
    if ($LASTEXITCODE -ne 0) { throw "KHÔNG ĐẠT: $What" }
    Write-Host "ĐẠT: $What"
}

$vhd = Join-Path $env:TEMP "qcsearch-thu-$PID.vhdx"
$used = (Get-PSDrive -PSProvider FileSystem).Name
$letter = 'QRSTUVWXYZ'.ToCharArray() | Where-Object { "$_" -notin $used } | Select-Object -First 1
if (-not $letter) { throw 'Không còn chữ cái ổ đĩa trống' }

Invoke-DiskPart "create vdisk file=`"$vhd`" maximum=2048 type=expandable"
try {
    Invoke-DiskPart "select vdisk file=`"$vhd`"", 'attach vdisk', 'create partition primary',
        'format fs=ntfs quick label=QCTEST', "assign letter=$letter"
    Set-Content "${letter}:\QCSEARCH-O-THU.txt" 'o thu'
    $env:QC_TEST_DRIVE = "$letter"
    & (Join-Path $Tests 'windows_volume.exe') --ignored --nocapture
    Check 'chỉ mục khớp với ổ thật'

    Get-ChildItem $Tests -Filter 'pipe*.exe' | ForEach-Object {
        & $_.FullName --include-ignored
        Check "named pipe ($($_.Name))"
    }

    if ($Service) {
        $exe = Join-Path $Tests 'qcsearch-svc.exe'
        if (Get-Service QCsearch -ErrorAction SilentlyContinue) { throw 'QCsearch đã được cài sẵn, không thử đè lên' }
        try {
            & $exe --install
            Check 'cài dịch vụ'
            # Chờ quét xong mọi ổ.
            $clock = [Diagnostics.Stopwatch]::StartNew()
            do {
                Start-Sleep -Milliseconds 500
                $status = & $exe --status
            } while (($status -match 'Scanning') -and $clock.Elapsed.TotalSeconds -lt 300)
            $status
            if (-not $status -or $status -match 'Scanning|Failed') { throw 'KHÔNG ĐẠT: có ổ chưa quét được' }
            Write-Host "Quét xong sau khoảng $([int]$clock.Elapsed.TotalSeconds) giây"
            $found = & $exe --query 'QCSEARCH-O-THU'
            if (-not ($found -match 'QCSEARCH-O-THU.txt')) { throw 'KHÔNG ĐẠT: dịch vụ không tìm thấy file' }
            Write-Host 'ĐẠT: dịch vụ tìm thấy file'
            foreach ($text in 'a', 'hoa don', 'windows update', 'ext:dll', 'size:>100mb') {
                1..5 | ForEach-Object { & $exe --query $text } | Where-Object { $_ -match 'kết quả' } |
                    ForEach-Object { "  $text -> $_" }
            }
            $clock = [Diagnostics.Stopwatch]::StartNew()
            Restart-Service QCsearch
            do { Start-Sleep -Milliseconds 20; $status = & $exe --status 2>$null } while (-not $status -or $status -match 'Scanning')
            Write-Host "Dừng, lưu, khởi động lại và sẵn sàng sau $($clock.ElapsedMilliseconds) ms"
            $window = Join-Path $Tests 'real_service.exe'
            if (Test-Path $window) {
                & $window --ignored --nocapture --test-threads 1
                Check 'cửa sổ tìm với dịch vụ thật'
                # Chạy giao diện đã cài như lúc đăng nhập, rồi cài đè trong khi nó đang chạy.
                $installed = "$env:ProgramFiles\QCsearch\qcsearch.exe"
                foreach ($file in $installed, "$env:ProgramFiles\QCsearch\qcsearch-svc.exe") {
                    $info = (Get-Item $file).VersionInfo
                    if ($info.CompanyName -ne 'Trương Quốc Cường') { throw "KHÔNG ĐẠT: sai tên tác giả '$($info.CompanyName)' trong $file" }
                }
                Write-Host 'ĐẠT: tên tác giả trong hai file .exe'
                if (-not (Test-Path "$env:ProgramFiles\QCsearch\tu-dien.qcd")) { throw 'KHÔNG ĐẠT: thiếu file từ điển trong bản đã cài' }
                Write-Host 'ĐẠT: có file từ điển'
                $ui = Start-Process $installed '--startup' -PassThru
                Start-Sleep -Seconds 5
                if ($ui.HasExited) { throw 'KHÔNG ĐẠT: giao diện tự thoát' }
                $ram = (Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($ui.Id)").WorkingSetPrivate
                Write-Host ("RAM giao diện khi ẩn (private working set): {0:N1} MB" -f ($ram / 1MB))
                $cpu = $ui.TotalProcessorTime
                Start-Sleep -Seconds 5
                $ui.Refresh()
                Write-Host ("CPU giao diện khi ẩn: {0:N0} ms trong 5 giây" -f ($ui.TotalProcessorTime - $cpu).TotalMilliseconds)
                & $exe --install
                Check 'cài đè khi giao diện đang chạy'
                if (-not (Test-Path $installed)) { throw 'KHÔNG ĐẠT: cài đè làm mất giao diện' }
                Stop-Process -Id $ui.Id
                $ui.WaitForExit()
                $size = (Get-Item $installed).Length + (Get-Item "$env:ProgramFiles\QCsearch\qcsearch-svc.exe").Length
                Write-Host ("Tổng dung lượng hai file .exe: {0:N1} MB" -f ($size / 1MB))
            }
            $id = (Get-CimInstance Win32_Service -Filter "Name='QCsearch'").ProcessId
            $ram = (Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$id").WorkingSetPrivate
            Write-Host ("RAM dịch vụ (private working set): {0:N1} MB" -f ($ram / 1MB))
            $cpu = (Get-Process -Id $id).TotalProcessorTime
            Start-Sleep -Seconds 10
            $busy = ((Get-Process -Id $id).TotalProcessorTime - $cpu).TotalMilliseconds
            Write-Host ("CPU khi rảnh: {0:N2}% của một nhân, đo trong 10 giây" -f ($busy / 100))
        } finally {
            & $exe --uninstall
        }
        $left = @("$env:ProgramFiles\QCsearch", "$env:ProgramData\QCsearch") | Where-Object { Test-Path $_ }
        if ($left -or (Get-Service QCsearch -ErrorAction SilentlyContinue)) { throw "KHÔNG ĐẠT: gỡ chưa sạch: $left" }
        Write-Host 'ĐẠT: gỡ sạch'
    }
} finally {
    # diskpart đôi khi báo nhầm là ổ ảo đã được tháo, nên dùng lệnh của PowerShell.
    Dismount-DiskImage -ImagePath $vhd | Out-Null
    Remove-Item $vhd
    if (Test-Path "${letter}:\") { throw "Ổ ảo ${letter}: chưa được tháo" }
}
Write-Host 'TẤT CẢ ĐẠT'
