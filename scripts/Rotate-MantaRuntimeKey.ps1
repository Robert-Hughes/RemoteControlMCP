# Rotate only the local MANTA runtime credential, not its tunnel profile/ID.
# Run interactively after confirming the independent replacement access path.
$ErrorActionPreference='Stop'
try{$Host.UI.RawUI.WindowTitle='Remote Control MCP - MANTA runtime key rotation (direct entry)'}catch{}
# Import the shell's own module, rather than autoloading an inherited PS7/5 module path.
$utility=Join-Path $PSHOME 'Modules\Microsoft.PowerShell.Utility\Microsoft.PowerShell.Utility.psd1'
if([IO.File]::Exists($utility)){Import-Module -Name $utility -ErrorAction Stop}
$config=if($env:XDG_CONFIG_HOME){$env:XDG_CONFIG_HOME}elseif($env:HOME){Join-Path $env:HOME '.config'}else{$env:APPDATA}
$keyFile=Join-Path $config 'tunnel-client\remote-control-mcp.key'
if(!(Test-Path -LiteralPath $keyFile -PathType Leaf)){throw 'Existing tunnel runtime key is missing. Do not use rotation script for initial provisioning.'}
$metadata=Get-Item -LiteralPath $keyFile
if($metadata.Length -eq 0 -or $metadata.Length -gt 65536){throw 'Existing runtime key file size is invalid.'}
$sid=[Security.Principal.WindowsIdentity]::GetCurrent().User
$acl=if($PSVersionTable.PSEdition -eq 'Desktop'){[IO.File]::GetAccessControl($keyFile)}else{[IO.FileSystemAclExtensions]::GetAccessControl([IO.FileInfo]::new($keyFile))}
$allowed=@($sid.Value,'S-1-5-18','S-1-5-32-544') # owner, SYSTEM, local administrators
$unexpected=$acl.GetAccessRules($true,$true,[Security.Principal.SecurityIdentifier]) | Where-Object {$_.IdentityReference.Value -notin $allowed}
if($unexpected){throw 'Existing key ACL grants an unexpected identity; inspect permissions separately before rotating.'}
Write-Host 'Rotate MANTA runtime key. This leaves its tunnel profile and ID untouched.'
Write-Host 'Paste the dedicated restricted MANTA runtime key at the masked prompt.'
Write-Host 'The old key stays only in this process memory until you commit or restore; do not close this window before verification.'
# No extra cleartext file, no key in command arguments or output.
$old=[IO.File]::ReadAllBytes($keyFile)
$new=$null
$secure=$null
$changed=$false
$keep=$false
function Write-Directly([byte[]]$bytes){
    # Preserve the existing restricted file ACL and identity, avoiding any staging file.
    $stream=[IO.File]::Open($keyFile,[IO.FileMode]::Truncate,[IO.FileAccess]::Write,[IO.FileShare]::Read)
    try{$stream.Write($bytes,0,$bytes.Length);$stream.Flush($true)}finally{$stream.Dispose()}
}
try {
    $secure=Read-Host 'MANTA restricted runtime API key' -AsSecureString
    $bstr=[Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
    try{
        $value=[Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr).Trim()
        if(!$value -or $value.Length -gt 65536 -or $value -match '\s'){throw 'Key must be nonempty and contain no whitespace.'}
        $new=[Text.Encoding]::UTF8.GetBytes($value)
    } finally {
        [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)
        $value=$null
    }
    $changed=$true
    Write-Directly $new
    Write-Host 'New key written directly to final storage. The running tunnel has not been restarted.'
    Write-Host 'After the replacement is verified end-to-end, enter KEEP. To restore the prior key, enter RESTORE.'
    do{$decision=Read-Host '[KEEP / RESTORE]'}until($decision -in @('KEEP','RESTORE'))
    $keep=$decision -eq 'KEEP'
} finally {
    if($changed -and !$keep){
        Write-Directly $old
        Write-Host 'Prior key restored. Restart the existing tunnel only if needed.'
    } elseif($keep) {
        Write-Host 'Replacement key retained.'
    }
    if($new){[Array]::Clear($new,0,$new.Length)}
    [Array]::Clear($old,0,$old.Length)
    if($secure){$secure.Dispose()}
    $value=$null
}
