param(
    [string]$Serial,
    [switch]$DebugReadOnce,
    [switch]$AllowShell
)
$ErrorActionPreference = 'Stop'
$adb = (Get-Command adb).Source
$adbArgs = @()
if ($Serial) { $adbArgs = @('-s', $Serial) }
else {
    $devices = @(& $adb devices -l | Where-Object { $_ -match '^\S+\s+device\s' })
    $razrs = @($devices | Where-Object { $_ -match '\bmodel:motorola_razr_fold\b' })
    if ($razrs.Count -eq 1) { $selected = $razrs[0] }
    elseif ($devices.Count -eq 1) { $selected = $devices[0] }
    else { throw 'No unambiguous authorised Android target. Specify -Serial from adb devices -l.' }
    $adbArgs = @('-s', ($selected -split '\s+')[0])
}
$helper = Join-Path $PSScriptRoot '..\native\target\aarch64-linux-android\release\android-helper'
if (!(Test-Path -LiteralPath $helper -PathType Leaf)) { throw 'Build the Android APK/native binaries first.' }
$package = 'org.remotecontrolmcp.android'
# The owner must start a session from the app first. The development switch only
# reads the session's temporary secret through run-as on a debuggable build.
if ($DebugReadOnce) {
    $secret = (& $adb @adbArgs shell run-as $package cat files/session/helper-secret).Trim()
} else {
    $secure = Read-Host 'One-time helper setup code shown in the app' -AsSecureString
    $bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
    try { $secret = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr) }
    finally { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr) }
}
if ($secret -cnotmatch '^[0-9a-f]{64}$') { throw 'Invalid or missing one-time code.' }
$remote = '/data/local/tmp/remote-control-mcp-helper'
try {
    & $adb @adbArgs push $helper $remote
    if ($LASTEXITCODE) { throw 'adb push failed' }
    & $adb @adbArgs shell chmod 700 $remote
    if ($LASTEXITCODE) { throw 'chmod failed' }
    # Do NOT put the code into adb arguments, a command line, a file, or a log.
    $psi = [Diagnostics.ProcessStartInfo]::new($adb)
    foreach ($arg in ($adbArgs + @('shell','-T',$remote,'--detach'))) { $psi.ArgumentList.Add($arg) }
    $psi.ArgumentList.Add("--allow-shell")
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $proc = [Diagnostics.Process]::Start($psi)
    $proc.StandardInput.WriteLine($secret)
    $proc.StandardInput.Close()
    if (!$proc.WaitForExit(10000)) {
        $proc.Kill()
        throw 'Helper authentication timed out; stop and restart the phone session.'
    }
    if ($proc.ExitCode) { throw 'Helper did not authenticate; check the code and session.' }
    Write-Output 'Helper authenticated and detached. Check the session status in the Android app.'
} finally {
    $secret = $null
    & $adb @adbArgs shell rm -f $remote | Out-Null
}
