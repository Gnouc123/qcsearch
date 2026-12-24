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

# Chờ dịch vụ trả lời và không còn ổ nào đang quét.
function Wait-Ready([string]$Exe) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($clock.Elapsed.TotalSeconds -gt 120) { throw "KHÔNG ĐẠT: dịch vụ chưa sẵn sàng sau 120 giây: $status" }
        Start-Sleep -Milliseconds 20
        $status = & $Exe --status 2>$null
    } while (-not $status -or $status -match 'Scanning|Updating')
    if ($status -match 'Failed') { throw "KHÔNG ĐẠT: có ổ bị lỗi: $status" }
}

function Get-ServiceProcess { (Get-CimInstance Win32_Service -Filter "Name='QCsearch'").ProcessId }

# Tắt ngang tiến trình, như khi nó bị lỗi hoặc bị End task: không kịp lưu gì.
function Stop-Abruptly {
    $id = Get-ServiceProcess
    if (-not $id) { throw 'KHÔNG ĐẠT: dịch vụ không chạy' }
    taskkill.exe /f /pid $id | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Không tắt được tiến trình $id" }
    while (Get-Process -Id $id -ErrorAction SilentlyContinue) { Start-Sleep -Milliseconds 10 }
}

# Mỗi tên trong $Present phải tìm thấy, mỗi tên trong $Absent thì không. File mới có thể trễ đến 1 giây.
function Check-Files([string]$Exe, [string[]]$Present, [string[]]$Absent, [string]$What) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $wrong = @($Present | Where-Object { -not ((& $Exe --query $_) -match [regex]::Escape("\$_")) }) +
            @($Absent | Where-Object { (& $Exe --query $_) -match [regex]::Escape("\$_") })
        if (-not $wrong) { Write-Host "ĐẠT: $What"; return }
        Start-Sleep -Milliseconds 100
    } while ($clock.Elapsed.TotalSeconds -lt 10)
    throw "KHÔNG ĐẠT: $What, sai ở: $wrong"
}

# SPEC mục 11: dịch vụ bị tắt giữa chừng.
function Test-AbruptStop([string]$Exe, [string]$Top) {
    $data = "$env:ProgramData\QCsearch"
    $snapshot = Join-Path $data "$($Top[0]).qcsnap"

    # 1. Tắt ngang khi đang theo dõi ổ. Có thay đổi chưa lưu, và thay đổi trong lúc dịch vụ không chạy.
    'qctat-xoa.txt', 'qctat-cu.txt', 'qctat-truoc.txt' | ForEach-Object { Set-Content (Join-Path $Top $_) 'x' }
    Check-Files $Exe 'qctat-xoa.txt', 'qctat-cu.txt', 'qctat-truoc.txt' @() 'thấy file mới trước khi tắt ngang'
    $before = Get-ServiceProcess
    Stop-Abruptly
    $clock = [Diagnostics.Stopwatch]::StartNew()
    Remove-Item (Join-Path $Top 'qctat-xoa.txt')
    Rename-Item (Join-Path $Top 'qctat-cu.txt') 'qctat-doi-ten.txt'
    Set-Content (Join-Path $Top 'qctat-trong-luc-tat.txt') 'x'
    Wait-Ready $Exe
    if ((Get-ServiceProcess) -eq $before) { throw 'KHÔNG ĐẠT: dịch vụ chưa hề bị tắt' }
    Write-Host "Windows tự chạy lại dịch vụ, sẵn sàng sau $($clock.ElapsedMilliseconds) ms"
    $present = 'qctat-truoc.txt', 'qctat-doi-ten.txt', 'qctat-trong-luc-tat.txt'
    $absent = 'qctat-xoa.txt', 'qctat-cu.txt'
    Check-Files $Exe $present $absent 'không sót, không thừa file sau khi bị tắt ngang'

    # 2. Tắt ngang khi đang quét lần đầu, rồi chạy lại như nút trong cửa sổ.
    Stop-Service QCsearch
    Remove-Item (Join-Path $data '*.qcsnap')
    Start-Service QCsearch
    do { $status = & $Exe --status 2>$null } while (-not $status)
    if (-not ($status -match 'Scanning')) { throw "KHÔNG ĐẠT: quét xong trước khi kịp tắt: $status" }
    # Windows chỉ tự chạy lại sau 60 giây kể từ lần tắt thứ hai, nên phải xem lệnh --start có thật sự chạy nó ngay
    # không. Làm nhiều lần vì trong chốc lát sau khi tiến trình chết, Windows còn tưởng nó đang chạy.
    foreach ($round in 1..8) {
        Stop-Abruptly
        & $Exe --start | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'KHÔNG ĐẠT: lệnh chạy lại dịch vụ' }
        Start-Sleep -Seconds 1
        $id = Get-ServiceProcess
        if (-not $id -or -not (Get-Process -Id $id -ErrorAction SilentlyContinue)) {
            throw "KHÔNG ĐẠT: lần $round, báo đã chạy lại nhưng dịch vụ chưa chạy"
        }
    }
    Write-Host 'ĐẠT: dịch vụ chạy lại ngay'
    Wait-Ready $Exe
    Check-Files $Exe $present $absent 'quét lại đủ sau khi bị tắt lúc đang quét'

    # 3. Mất điện khi đang lưu: bản lưu bị cụt và còn sót file tạm.
    Stop-Service QCsearch
    $bytes = [IO.File]::ReadAllBytes($snapshot)
    [IO.File]::WriteAllBytes($snapshot, $bytes[0..([int]($bytes.Length / 2))])
    [IO.File]::WriteAllBytes([IO.Path]::ChangeExtension($snapshot, 'tmp'), $bytes[0..99])
    Start-Service QCsearch
    Wait-Ready $Exe
    Check-Files $Exe $present $absent 'bản lưu hỏng thì tự quét lại'
    $present | ForEach-Object { Remove-Item (Join-Path $Top $_) }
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
            Wait-Ready $exe
            Write-Host "Dừng, lưu, khởi động lại và sẵn sàng sau $($clock.ElapsedMilliseconds) ms"
            Test-AbruptStop $exe "${letter}:\"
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
                if (-not (Test-Path "$env:ProgramFiles\QCsearch\qcsearch-ocr.exe")) { throw 'KHÔNG ĐẠT: thiếu chương trình đọc chữ trong ảnh' }
                Write-Host 'ĐẠT: có chương trình đọc chữ trong ảnh'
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
                Write-Host ("Dung lượng qcsearch-ocr.exe: {0:N1} MB" -f ((Get-Item "$env:ProgramFiles\QCsearch\qcsearch-ocr.exe").Length / 1MB))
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
