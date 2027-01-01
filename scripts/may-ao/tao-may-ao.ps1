# Tạo máy ảo để thử bỏ Explorer. Chạy trên máy thật, PowerShell quyền admin.
# Không tự bật Hyper-V: chưa bật thì dừng và nói. Chưa chạy thử trên máy nào.
#   -Iso     bộ cài Windows, cùng bản với máy thật
#   -Folder  nơi để máy ảo; cần khoảng 40 GB trống
param([Parameter(Mandatory)][string]$Iso, [Parameter(Mandatory)][string]$Folder, [string]$Name = 'QC-thu', [int]$Gb = 3)
$ErrorActionPreference = 'Stop'
if (-not (Get-Command New-VM -ErrorAction SilentlyContinue)) { throw 'Hyper-V chưa bật. Chủ máy phải tự quyết việc này.' }
if (Get-VM -Name $Name -ErrorAction SilentlyContinue) { throw "Đã có máy ảo $Name." }
$drive = (Get-Item (Split-Path -Qualifier ([IO.Path]::GetFullPath($Folder)))).PSDrive
if ($drive.Free -lt 40GB) { throw "Ổ $($drive.Name): còn dưới 40 GB." }

$switch = (Get-VMSwitch -Name 'Default Switch' -ErrorAction SilentlyContinue).Name
$disk = Join-Path $Folder "$Name.vhdx"
New-VM -Name $Name -Generation 2 -MemoryStartupBytes ($Gb * 1GB) -Path $Folder -NewVHDPath $disk -NewVHDSizeBytes 60GB | Out-Null
if ($switch) { Connect-VMNetworkAdapter -VMName $Name -SwitchName $switch }
Set-VM -Name $Name -ProcessorCount 2 -StaticMemory -CheckpointType Standard -AutomaticCheckpointsEnabled $false -AutomaticStartAction Nothing
$dvd = Add-VMDvdDrive -VMName $Name -Path $Iso -Passthru
Set-VMFirmware -VMName $Name -FirstBootDevice $dvd
"Đã tạo $Name. Mở Hyper-V Manager, bật máy ảo, cài Windows, tạo một tài khoản có mật khẩu."
"Cài xong thì chụp lại: Checkpoint-VM -Name $Name -SnapshotName sach"
