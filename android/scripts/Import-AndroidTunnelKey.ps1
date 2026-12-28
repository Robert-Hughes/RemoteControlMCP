param(
    [Parameter(Mandatory)][string]$KeyFile,
    [string]$Serial
)
$ErrorActionPreference='Stop'
$adb=(Get-Command adb).Source
$adbArgs=@()
if($Serial){$adbArgs=@('-s',$Serial)}
$path=(Resolve-Path -LiteralPath $KeyFile).Path
$root=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path.TrimEnd('\')+'\'
if($path.StartsWith($root,[StringComparison]::OrdinalIgnoreCase)){throw 'Keep tunnel keys outside Git checkout.'}
$item=Get-Item -LiteralPath $path
if($item.PSIsContainer -or $item.Length -eq 0 -or $item.Length -gt 65536){throw 'Invalid runtime key file size.'}
# Explicit owner-authorized development import only; run-as is intentionally
# unavailable on non-debuggable builds. No key content enters argv or stdout.
# Refuse replacing keys or updating during a running local/tunnel session.
$command="run-as org.remotecontrolmcp.android sh -c 'umask 077; test ! -e files/session/mcp.sock || exit 2; test ! -e files/tunnel.key || exit 3; mkdir -p files || exit 4; cat > files/tunnel.key.importing || exit 5; test -s files/tunnel.key.importing || exit 6; chmod 600 files/tunnel.key.importing || exit 7; mv files/tunnel.key.importing files/tunnel.key || exit 8'"
$psi=[Diagnostics.ProcessStartInfo]::new($adb)
foreach($arg in ($adbArgs+@('shell','-T',$command))){$psi.ArgumentList.Add($arg)}
$psi.RedirectStandardInput=$true; $psi.RedirectStandardOutput=$true; $psi.RedirectStandardError=$true
$psi.UseShellExecute=$false; $psi.CreateNoWindow=$true
$proc=[Diagnostics.Process]::Start($psi)
$stdout=$proc.StandardOutput.ReadToEndAsync()
$stderr=$proc.StandardError.ReadToEndAsync()
try {
    $stream=[IO.File]::OpenRead($path)
    try{$stream.CopyTo($proc.StandardInput.BaseStream);$proc.StandardInput.BaseStream.Flush()}finally{$stream.Dispose();$proc.StandardInput.Close()}
    if(!$proc.WaitForExit(15000)){ $proc.Kill(); throw 'Key import timed out.'}
    if($proc.ExitCode){throw 'Key import refused or failed; stop the app and forget any existing development key before retrying.'}
    # Verify byte count only, without reading or printing the secret.
    $length=(& $adb @adbArgs shell run-as org.remotecontrolmcp.android stat -c '%s' files/tunnel.key).Trim()
    $mode=(& $adb @adbArgs shell run-as org.remotecontrolmcp.android stat -c '%a' files/tunnel.key).Trim()
    if([string]$item.Length -ne $length -or $mode -ne '600'){throw 'Imported file size or private permission did not verify.'}
    Write-Output 'Dedicated Android development key imported to private app storage (mode 0600). Confirm tunnel ID and explicit debug opt-in in the phone app.'
} finally {
    if(!$proc.HasExited){$proc.Kill()}
    $proc.Dispose()
    # Remove only the app-specific partial import, never any other file.
    & $adb @adbArgs shell run-as org.remotecontrolmcp.android rm -f files/tunnel.key.importing | Out-Null
}
