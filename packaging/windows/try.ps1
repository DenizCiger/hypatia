# packaging/windows/try.ps1 SETUP PICTURE   Installs, opens a worksheet as a double click does, takes a picture of the
# screen, kills Hypatia, uninstalls. Fails if something of this does not work. For GitHub's machine, not for yours.
param([string]$setup, [string]$picture)
$ErrorActionPreference = 'Stop'
Start-Process $setup '/VERYSILENT /TASKS=mcdx' -Wait
$dir = "$env:LOCALAPPDATA\Programs\Hypatia"
Invoke-Item "$dir\Beispiele\kanal.mcdx"
$title = ''
foreach ($i in 1..60) {
  Start-Sleep 1
  $p = Get-Process Hypatia -ErrorAction SilentlyContinue
  if ($p) { $title = "$($p.MainWindowTitle)" }
  if ($title -like '*kanal*' -and $title -notlike '*rechnet*') { break }
}
Start-Sleep 3
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$s = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$b = New-Object System.Drawing.Bitmap $s.Width, $s.Height
[System.Drawing.Graphics]::FromImage($b).CopyFromScreen($s.Location, [System.Drawing.Point]::Empty, $s.Size)
$b.Save($picture)
"title: $title"
if ($title -notlike '*kanal*') { throw 'the worksheet did not open' }
if (-not (Get-Process FRICASsys -ErrorAction SilentlyContinue)) { throw 'FriCAS does not run' }
Stop-Process -Name Hypatia -Force
Start-Sleep 3
if (Get-Process FRICASsys -ErrorAction SilentlyContinue) { throw 'FriCAS is still there after Hypatia was killed' }
Start-Process "$dir\unins000.exe" '/VERYSILENT' -Wait
Start-Sleep 3
if (Test-Path "$dir\Hypatia.exe") { throw 'still there after uninstalling' }
'installed, opened, killed, uninstalled'
