# Creates the Ubuntu 24.04 desktop VM used for Linux live checks (#23) and installs it unattended (user orbit, password orbit,
# Guest Additions). Needs VirtualBox 7.1+, the desktop ISO (sha256 checked) and 15 GB free on the VM folder's drive: the
# disk grows as used (25 GB at most; about 12 GB with Ubuntu, Rust and Orbit's build), and the ISO can go after install.
# usage: powershell -File scripts\linux-vm.ps1 -Iso C:\path\ubuntu-24.04.5.1-desktop-amd64.iso [-Folder C:\VMs] [-Name orbit-ubuntu]
param(
    [Parameter(Mandatory = $true)][string]$Iso,
    [string]$Folder = "$env:USERPROFILE\VMs",
    [string]$Name = "orbit-ubuntu"
)
$ErrorActionPreference = "Stop"
$vbm = "$env:ProgramFiles\Oracle\VirtualBox\VBoxManage.exe"
$sha = "4da4a0c9035da8e68a59a838674f403f0a54472c78a83b4fb7f78d03588f85a7"  # ubuntu-24.04.5.1-desktop-amd64.iso

if ((Get-FileHash $Iso -Algorithm SHA256).Hash.ToLower() -ne $sha) { throw "ISO checksum does not match: download it again." }
$free = (Get-Item $Folder).PSDrive.Free / 1GB
if ($free -lt 15) { throw ("Only {0:N1} GB free on the VM drive; 15 GB needed." -f $free) }

& $vbm createvm --name $Name --ostype Ubuntu24_LTS_64 --register --basefolder $Folder
# 6 GB, 4 cores, VMSVGA with 3D off (WebKitGTK must also work without a GPU), microphone and speakers on, shared clipboard.
& $vbm modifyvm $Name --memory 6144 --cpus 4 --vram 128 --graphicscontroller vmsvga --accelerate-3d off `
    --nic1 nat --audio-enabled on --audio-in on --audio-out on --clipboard-mode bidirectional --mouse usbtablet
$disk = Join-Path $Folder "$Name\$Name.vdi"
& $vbm createmedium disk --filename $disk --size 25600 --variant Standard
& $vbm storagectl $Name --name SATA --add sata --controller IntelAhci
& $vbm storageattach $Name --storagectl SATA --port 0 --device 0 --type hdd --medium $disk
& $vbm storagectl $Name --name IDE --add ide
# The host folder the release build is copied to; the guest sees it at /media/sf_share.
New-Item -ItemType Directory -Force (Join-Path $Folder share) | Out-Null
& $vbm sharedfolder add $Name --name share --hostpath (Join-Path $Folder share) --automount
& $vbm unattended install $Name --iso=$Iso --user=orbit --password=orbit --full-user-name=Orbit `
    --hostname=orbit-vm.local --install-additions --locale=en_US --country=US --time-zone=UTC --start-vm=headless
Write-Output "Installing headless; it takes 15-30 minutes. Watch with: & '$vbm' controlvm $Name screenshotpng shot.png"
Write-Output "Then copy scripts\linux-vm-guest.sh into the share and run in the guest: sudo bash /media/sf_share/linux-vm-guest.sh"
