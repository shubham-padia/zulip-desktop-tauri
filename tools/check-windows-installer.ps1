# Installs the app without questions, starts it, and removes it again.
#
#   tools/check-windows-installer.ps1 INSTALLER -Name NAME -AppId ID -AppArguments ...
#
# Only for a computer that nobody uses, such as one of GitHub's: it opens the app
# in front of everything else, and leaves its data behind.
param(
    [Parameter(Mandatory)] [string] $Installer,
    [Parameter(Mandatory)] [string] $Name,
    # Windows shows notifications only for an app whose shortcut has this.
    [Parameter(Mandatory)] [string] $AppId,
    [Parameter(Mandatory)] [string] $AppArguments
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

function Wait-Until([string] $Description, [scriptblock] $Condition) {
    $deadline = (Get-Date).AddMinutes(2)
    while (-not (& $Condition)) {
        if ((Get-Date) -gt $deadline) {
            throw "Waited too long: $Description"
        }
        Start-Sleep -Milliseconds 200
    }
}

function Invoke-Program([string] $Path, [string] $Arguments) {
    Write-Host "Running $Path $Arguments"
    $program = Start-Process $Path $Arguments -PassThru
    # Without this, the exit code gets lost.
    $null = $program.Handle
    if (-not $program.WaitForExit(300000)) {
        throw "The program did not end: $Path"
    }
    if ($program.ExitCode -ne 0) {
        throw "The program ended with code $($program.ExitCode): $Path"
    }
}

# What the list of installed apps shows.
function Get-InstalledApp {
    $keys = "HKCU:\Software", "HKLM:\Software", "HKLM:\Software\WOW6432Node" |
        ForEach-Object { "$_\Microsoft\Windows\CurrentVersion\Uninstall\*" }
    Get-ItemProperty $keys -ErrorAction SilentlyContinue |
        Where-Object { $_.PSObject.Properties["DisplayName"] -and $_.DisplayName -like "$Name*" }
}

function Get-Shortcut {
    $folders = "StartMenu", "CommonStartMenu" | ForEach-Object { [Environment]::GetFolderPath($_) }
    Get-ChildItem $folders -Recurse -Filter "$Name.lnk"
}

# What the app left behind, and the programs that could be the reason.
function Get-Remains([string] $Executable) {
    Get-InstalledApp | ForEach-Object { "in the list of installed apps: $($_.DisplayName)" }
    Get-Shortcut | ForEach-Object { "shortcut: $($_.FullName)" }
    $folder = Split-Path $Executable
    if (Test-Path $folder) {
        Get-ChildItem $folder -Recurse | ForEach-Object { "file: $($_.FullName)" }
    }
    # The copy of an uninstaller runs as Un_A.exe, or with another last letter.
    Get-CimInstance Win32_Process |
        Where-Object { "$($_.ExecutablePath)".StartsWith("$folder\") -or $_.Name -like "Un_*.exe" } |
        ForEach-Object { "running: $($_.ProcessId) $($_.CommandLine)" }
}

function Assert-One([string] $Description, [object[]] $Found) {
    if ($Found.Count -ne 1) {
        throw "Expected one $Description, but found $($Found.Count): $Found"
    }
    $Found[0]
}

if (@(Get-InstalledApp).Count -ne 0) {
    throw "$Name is installed already."
}
$installer_path = (Resolve-Path $Installer).Path
$is_msi = $installer_path.EndsWith(".msi")
if ($is_msi) {
    # Administrators install it like this, for everybody who uses the computer.
    Invoke-Program "msiexec.exe" "/i `"$installer_path`" /qn /norestart ALLUSERS=1"
} else {
    Invoke-Program $installer_path "/S"
}

$installed = Assert-One "installed app" @(Get-InstalledApp)
$shortcut = Assert-One "shortcut in the Start menu" @(Get-Shortcut)
$item = (New-Object -ComObject Shell.Application).Namespace($shortcut.DirectoryName).ParseName($shortcut.Name)
$shortcut_app_id = $item.ExtendedProperty("System.AppUserModel.ID")
if ($shortcut_app_id -ne $AppId) {
    throw "The shortcut has the app ID '$shortcut_app_id'."
}
$executable = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut.FullName).TargetPath
Write-Host "Installed $($installed.DisplayName) as $executable"
if ($is_msi -and -not $executable.StartsWith("$env:ProgramFiles\")) {
    throw "Other users can't open $executable."
}

$app = Start-Process $executable $AppArguments -PassThru
Wait-Until "the app opens its window" {
    $app.Refresh()
    if ($app.HasExited) {
        throw "The app ended with code $($app.ExitCode)."
    }
    $app.MainWindowHandle -ne 0
}
# An installer ends an open app in the same way before it replaces it.
& "$PSScriptRoot/../src-tauri/tests/end_windows_session.ps1" -ProcessId $app.Id

# For some seconds after an install, Windows itself can have the new file open.
# The uninstaller of a setup program then stops without an error.
Wait-Until "nothing has the app's file open" {
    try {
        [IO.File]::Open($executable, "Open", "ReadWrite", "None").Close()
        $true
    } catch [IO.IOException], [UnauthorizedAccessException] {
        $false
    }
}

if ($is_msi) {
    # Without the last option, Windows Installer closes every program that has a
    # file of the app open. On GitHub's computers, that can be the program that
    # runs them, and then the computer is lost.
    Invoke-Program "msiexec.exe" `
        "/x `"$installer_path`" /qn /norestart MSIRESTARTMANAGERCONTROL=Disable"
} else {
    if ($installed.UninstallString -notmatch '^"([^"]+)"(.*)$') {
        throw "Cannot read the command to uninstall: $($installed.UninstallString)"
    }
    Invoke-Program $Matches[1] "$($Matches[2]) /S"
}
# The uninstaller of a setup program goes on in a copy of itself.
try {
    Wait-Until "the app is gone" {
        @(Get-InstalledApp).Count -eq 0 -and @(Get-Shortcut).Count -eq 0 -and -not (Test-Path $executable)
    }
} catch {
    Get-Remains $executable | ForEach-Object { Write-Host "Left: $_" }
    throw
}
Write-Host "Removed $Name"
