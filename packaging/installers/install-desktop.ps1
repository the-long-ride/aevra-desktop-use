param(
  [string]$SourceBinary = ".\aevra-desktop.exe",
  [string]$InstallDir = "$env:LOCALAPPDATA\aevra-desktop"
)

$ErrorActionPreference = "Stop"

# Appends a directory to the user PATH without flattening it. The raw value is read with
# %VAR% entries unexpanded and written back with its original registry kind (normally
# REG_EXPAND_SZ), which [Environment]::SetEnvironmentVariable would turn into REG_SZ.
function Add-UserPathEntry {
  param(
    [Parameter(Mandatory = $true)][string]$Dir,
    [string]$SubKey = "Environment"
  )
  $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($SubKey)
  try {
    $raw = ""
    $kind = [Microsoft.Win32.RegistryValueKind]::ExpandString
    if ($key.GetValueNames() -contains "Path") {
      $raw = [string]$key.GetValue("Path", "", [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
      $kind = $key.GetValueKind("Path")
    }
    $want = [Environment]::ExpandEnvironmentVariables($Dir).TrimEnd("\")
    foreach ($entry in ($raw -split ";" | Where-Object { $_ })) {
      if ([Environment]::ExpandEnvironmentVariables($entry).TrimEnd("\") -ieq $want) { return $false }
    }
    $next = if ($raw) { $raw.TrimEnd(";") + ";" + $Dir } else { $Dir }
    $key.SetValue("Path", $next, $kind)
  }
  finally {
    $key.Close()
  }
  if ($SubKey -eq "Environment") {
    # SetEnvironmentVariable used to broadcast this; tell Explorer to reload the environment.
    try {
      if (-not ("Aevra.NativeMethods" -as [type])) {
        Add-Type -Namespace Aevra -Name NativeMethods -MemberDefinition '[DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Auto)] public static extern IntPtr SendMessageTimeout(IntPtr hWnd, uint Msg, UIntPtr wParam, string lParam, uint flags, uint timeout, out UIntPtr result);'
      }
      $ignored = [UIntPtr]::Zero
      [void][Aevra.NativeMethods]::SendMessageTimeout([IntPtr]0xffff, 0x1A, [UIntPtr]::Zero, "Environment", 2, 5000, [ref]$ignored)
    }
    catch {
      Write-Host "Could not broadcast the PATH change; sign out and in to pick it up."
    }
  }
  return $true
}

if (-not (Test-Path $SourceBinary)) {
  Write-Error "Desktop app binary not found at $SourceBinary"
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$dest = Join-Path $InstallDir "aevra-desktop.exe"
Copy-Item -Force $SourceBinary $dest

$startMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
New-Item -ItemType Directory -Force -Path $startMenu | Out-Null
$shortcutPath = Join-Path $startMenu "Aevra Desktop.lnk"
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut($shortcutPath)
$shortcut.TargetPath = $dest
$shortcut.WorkingDirectory = $InstallDir
$shortcut.Description = "Aevra Desktop UI & CLI"
$shortcut.Save()

if (Add-UserPathEntry -Dir $InstallDir) {
  Write-Host "Added $InstallDir to user PATH (reopen terminal to take effect)."
}
Write-Host "Installed Aevra Desktop app to $dest and created Start Menu shortcut."
