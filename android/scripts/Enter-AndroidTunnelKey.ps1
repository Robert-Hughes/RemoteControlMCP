# Direct owner credential entry into the development app's final private key file.
# Existing authorised ADB hosts can extract this key; use only a separate revocable Android key.
param([string]$Serial)
$ErrorActionPreference='Stop'
try{$Host.UI.RawUI.WindowTitle='Remote Control MCP - Razr runtime key direct entry'}catch{}
$utility=Join-Path $PSHOME 'Modules\Microsoft.PowerShell.Utility\Microsoft.PowerShell.Utility.psd1'
if([IO.File]::Exists($utility)){Import-Module -Name $utility -ErrorAction Stop}
$adb=Join-Path $env:LOCALAPPDATA 'Android\Sdk\platform-tools\adb.exe'
if(![IO.File]::Exists($adb)){$adb=(Get-Command adb.exe).Source}
$adbArgs=@()
if($Serial){if($Serial -notmatch '^[A-Za-z0-9_.:-]+$'){throw 'Invalid ADB serial'};$adbArgs=@('-s',$Serial)}
& $adb @adbArgs shell run-as org.remotecontrolmcp.android test -e files/tunnel.key
if($LASTEXITCODE -eq 0){throw 'An Android key is already stored; do not overwrite it.'}
& $adb @adbArgs shell run-as org.remotecontrolmcp.android test -e files/session/mcp.sock
if($LASTEXITCODE -eq 0){throw 'Stop the current Android session first.'}
Write-Host 'This debug build permits authorised ADB hosts to extract the key.'
Write-Host 'Paste only the separately created, revocable Razr runtime key, not the MANTA key.'
Write-Host 'It will be saved directly into the final private app file, without any temporary secret file.'
$secure=Read-Host 'Razr restricted runtime API key' -AsSecureString
$bstr=[Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
$bytes=$null
try {
    $value=[Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr).Trim()
    if(!$value -or $value.Length -gt 65536 -or $value -match '\s'){throw 'Key must be nonempty and contain no whitespace.'}
    $bytes=[Text.Encoding]::UTF8.GetBytes($value)
    # Fixed path; noclobber guarantees an existing key is not replaced.
    $command="run-as org.remotecontrolmcp.android sh -c 'umask 077; test ! -e files/session/mcp.sock || exit 2; test ! -e files/tunnel.key || exit 3; mkdir -p files || exit 4; set -C; cat > files/tunnel.key || exit 5; chmod 600 files/tunnel.key || exit 6'"
    $psi=[Diagnostics.ProcessStartInfo]::new($adb)
    if($PSVersionTable.PSEdition -eq 'Desktop'){
        # Arguments are non-secret and consist only of fixed shell syntax and validated serial.
        $prefix=if($Serial){"-s $Serial "}else{''}
        $psi.Arguments=$prefix+'shell -T "'+$command+'"'
    }else{foreach($arg in ($adbArgs+@('shell','-T',$command))){$psi.ArgumentList.Add($arg)}}
    $psi.RedirectStandardInput=$true;$psi.RedirectStandardOutput=$true;$psi.RedirectStandardError=$true
    $psi.UseShellExecute=$false;$psi.CreateNoWindow=$true
    $proc=[Diagnostics.Process]::Start($psi)
    $output=$proc.StandardOutput.ReadToEndAsync();$errors=$proc.StandardError.ReadToEndAsync()
    try{
        $proc.StandardInput.BaseStream.Write($bytes,0,$bytes.Length);$proc.StandardInput.BaseStream.Flush();$proc.StandardInput.Close()
        if(!$proc.WaitForExit(15000)){ $proc.Kill();throw 'ADB direct entry timed out; check/forget partial key in the app before retrying.'}
        if($proc.ExitCode){throw 'ADB direct entry failed; check/forget any partial key in the app before retrying.'}
        $size=(& $adb @adbArgs shell run-as org.remotecontrolmcp.android stat -c '%s' files/tunnel.key).Trim()
        $mode=(& $adb @adbArgs shell run-as org.remotecontrolmcp.android stat -c '%a' files/tunnel.key).Trim()
        if([string]$bytes.Length -ne $size -or $mode -ne '600'){throw 'Stored key size/permission did not verify; forget it in the app before retrying.'}
        Write-Host 'Razr key saved directly to app-private storage. Open app, enable tunnel and confirm risk to start.'
    }finally{if(!$proc.HasExited){$proc.Kill()};$proc.Dispose()}
} finally {
    [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)
    if($bytes){[Array]::Clear($bytes,0,$bytes.Length)}
    $value=$null
    $secure.Dispose()
}
