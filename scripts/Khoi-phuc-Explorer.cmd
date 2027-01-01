@echo off
rem Dung lai Explorer khi QCsearch dang lam giao dien Windows ma bi hong (man hinh den, mat thanh).
rem Mo bang Ctrl+Shift+Esc > File > Run new task (QCTaskManager: Tep > Chay tac vu moi). Chay bang chinh tai khoan dang hong.
rem Khong xoa, khong thay file nao cua Windows; sfc chi sua explorer.exe khi no hong hoac mat.
setlocal
echo [1] Bo khai bao giao dien rieng cua tai khoan nay...
reg delete "HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon" /v Shell /f >nul 2>&1

net session >nul 2>&1
if errorlevel 1 goto khong_admin
echo [2] Ghi dau bat buoc dung Explorer...
if not exist "%ProgramData%\QCsearch" mkdir "%ProgramData%\QCsearch"
type nul > "%ProgramData%\QCsearch\ve-explorer.txt"
echo [3] Go cau hinh Shell Launcher neu co...
rem Chi tai khoan SYSTEM go duoc, nen nho mot tac vu chay mot lan roi xoa tac vu do.
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
 "$q = [string][char]34; $n = 'QCsearch tra Explorer';" ^
 "$c = '$o = Get-CimInstance -Namespace root/cimv2/mdm/dmmap -ClassName MDM_AssignedAccess; if ($o.ShellLauncher) { $o.ShellLauncher = $null; Set-CimInstance -CimInstance $o }';" ^
 "$a = New-ScheduledTaskAction -Execute powershell.exe -Argument ('-NoProfile -Command ' + $q + $c + $q);" ^
 "[void](Register-ScheduledTask -TaskName $n -Action $a -User SYSTEM -RunLevel Highest -Force); Start-ScheduledTask -TaskName $n;" ^
 "for ($i = 0; $i -lt 60; $i++) { Start-Sleep -Milliseconds 500; if ((Get-ScheduledTask -TaskName $n).State -ne 'Running') { break } };" ^
 "'    ma ket qua: ' + (Get-ScheduledTaskInfo -TaskName $n).LastTaskResult + ' (0 la duoc)';" ^
 "Unregister-ScheduledTask -TaskName $n -Confirm:$false"
echo [4] Kiem file explorer.exe cua Windows...
sfc /scanfile=%windir%\explorer.exe
if exist %windir%\SysWOW64\explorer.exe sfc /scanfile=%windir%\SysWOW64\explorer.exe
goto mo

:khong_admin
echo Chua co quyen admin nen bo qua buoc 2 den 4. Neu dang nhap lai van hong, chay lai file nay va
echo tich o "Create this task with administrative privileges".

:mo
start "" "%windir%\explorer.exe"
echo.
echo Xong. Hay dang xuat roi dang nhap lai.
echo Muon QCsearch lam giao dien tro lai, truoc het phai xoa file %ProgramData%\QCsearch\ve-explorer.txt
if not "%1"=="/im-lang" pause
