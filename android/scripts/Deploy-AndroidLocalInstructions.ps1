param(
    [Parameter(Mandatory=$true)][string]$SourcePath,
    [string]$Serial
)
$ErrorActionPreference = 'Stop'
$adb = (Get-Command adb -ErrorAction SilentlyContinue).Source
if (!$adb) { $adb = Join-Path $env:LOCALAPPDATA 'Android\Sdk\platform-tools\adb.exe' }
if (!(Test-Path -LiteralPath $adb -PathType Leaf)) { throw 'ADB executable not found.' }
if (!$Serial) {
    $matches = @(& $adb devices -l | Where-Object { $_ -match '^\S+\s+device\s.*\bmodel:motorola_razr_fold\b' })
    if ($matches.Count -ne 1) { throw 'No unique authorised Razr target. Supply -Serial.' }
    $Serial = ($matches[0] -split '\s+')[0]
}
if ($Serial -notmatch '^[A-Za-z0-9._:-]+$') { throw 'Invalid ADB serial.' }
$adbArgs = @('-s', $Serial)
$state = (& $adb @adbArgs get-state).Trim()
if ($LASTEXITCODE -or $state -ne 'device') { throw 'ADB target is not connected/authorised.' }

$source = Get-Item -LiteralPath $SourcePath
if ($source.PSIsContainer -or $source.Length -lt 1 -or $source.Length -gt 65536) { throw 'LOCAL.md must be a nonempty UTF-8 regular file of at most 64 KiB.' }
$bytes = [IO.File]::ReadAllBytes($source.FullName)
$utf8 = [Text.UTF8Encoding]::new($false,$true)
if ([string]::IsNullOrWhiteSpace($utf8.GetString($bytes))) { throw 'LOCAL.md must not be blank.' }
$sha = [Security.Cryptography.SHA256]::Create()
try { $hash = [BitConverter]::ToString($sha.ComputeHash($bytes)).Replace('-','').ToLowerInvariant() }
finally { $sha.Dispose() }

# The random non-secret temporary filename lives in the same app-private directory
# as the final file. No shared-storage staging and no key/preferences access.
$temp = 'files/.LOCAL.md.' + [guid]::NewGuid().ToString('N')
$destination = 'files/LOCAL.md'
# No path contains spaces or shell metacharacters; the fixed outer quote preserves
# the entire command for the app-owned shell and never interpolates document bytes.
$script = 'umask 077; test -d files || exit 2; test ! -L {0} || exit 3; if test -e {0}; then test -f {0} || exit 4; fi; (set -C; cat > {1}) || exit 5; chmod 600 {1} || exit 6; set -- $(sha256sum {1}); test $# -ge 1 && test $1 = {2} || exit 7; mv -f {1} {0} || exit 8' -f $destination,$temp,$hash
$command = "run-as org.remotecontrolmcp.android sh -c '$script'"
$psi = [Diagnostics.ProcessStartInfo]::new($adb)
if ($PSVersionTable.PSEdition -eq 'Desktop') {
    $psi.Arguments = "-s $Serial shell -T " + '"' + $command + '"'
} else {
    foreach ($arg in ($adbArgs + @('shell','-T',$command))) { $psi.ArgumentList.Add($arg) }
}
$psi.RedirectStandardInput = $true
$psi.RedirectStandardOutput = $true
$psi.RedirectStandardError = $true
$psi.UseShellExecute = $false
$psi.CreateNoWindow = $true
$proc = [Diagnostics.Process]::Start($psi)
$output = $proc.StandardOutput.ReadToEndAsync()
$errors = $proc.StandardError.ReadToEndAsync()
try {
    $proc.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
    $proc.StandardInput.BaseStream.Flush()
    $proc.StandardInput.Close()
    if (!$proc.WaitForExit(15000)) { $proc.Kill(); throw 'ADB private instruction deployment timed out.' }
    if ($proc.ExitCode) { throw "App-private atomic deployment failed (exit $($proc.ExitCode)): $($errors.Result)" }
} finally {
    if (!$proc.HasExited) {$proc.Kill()}
    $proc.Dispose()
    # Delete only this invocation's private temporary file, if a failure left it.
    & $adb @adbArgs shell run-as org.remotecontrolmcp.android rm -f $temp | Out-Null
}
$deviceHash = (& $adb @adbArgs shell run-as org.remotecontrolmcp.android sha256sum $destination).Trim() -split '\s+'
if ($LASTEXITCODE -or $deviceHash[0] -ne $hash) { throw 'Final LOCAL.md SHA-256 verification failed.' }
$mode = (& $adb @adbArgs shell run-as org.remotecontrolmcp.android stat -c %a $destination).Trim()
if ($LASTEXITCODE -or $mode -ne '600') { throw 'Final LOCAL.md mode verification failed.' }
Write-Output "Deployed $($bytes.Length) bytes; SHA-256=$hash; mode=$mode."
Write-Output 'The next Start session loads the new snapshot. Stop and Start normally if already running, then call get_instructions again. No APK rebuild needed.'
