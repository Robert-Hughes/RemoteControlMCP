param([string]$Serial,[switch]$ExpectHelper,[switch]$ExpectShell)
$ErrorActionPreference='Stop'
$adb=(Get-Command adb).Source
$adbArgs=@(); if($Serial){$adbArgs=@('-s',$Serial)}
$package='org.remotecontrolmcp.android'
$path='/data/user/0/org.remotecontrolmcp.android/files/session/mcp.sock'

function Invoke-Mcp([hashtable]$message,[string]$session) {
    $body=$message|ConvertTo-Json -Compress -Depth 20
    $http="POST /mcp HTTP/1.1`r`nHost: localhost`r`nContent-Type: application/json`r`nAccept: application/json, text/event-stream`r`nConnection: close`r`n"
    if($session){$http+="Mcp-Session-Id: $session`r`nMCP-Protocol-Version: 2025-03-26`r`n"}
    $http+="Content-Length: $([Text.Encoding]::UTF8.GetByteCount($body))`r`n`r`n$body"
    $psi=[Diagnostics.ProcessStartInfo]::new($adb)
    foreach($arg in ($adbArgs + @('shell','-T','run-as',$package,'toybox','nc','-U','-q','15','-W','15',$path))) { $psi.ArgumentList.Add($arg) }
    $psi.RedirectStandardInput=$true; $psi.RedirectStandardOutput=$true
    $psi.RedirectStandardError=$true; $psi.UseShellExecute=$false; $psi.CreateNoWindow=$true
    $p=[Diagnostics.Process]::Start($psi)
    $output=$p.StandardOutput.ReadToEndAsync()
    $stderr=$p.StandardError.ReadToEndAsync()
    $bytes=[Text.Encoding]::UTF8.GetBytes($http)
    $p.StandardInput.BaseStream.Write($bytes,0,$bytes.Length)
    $p.StandardInput.BaseStream.Flush()
    if(!$p.WaitForExit(20000)){ $p.Kill(); throw 'MCP smoke request timed out' }
    $p.StandardInput.Close()
    $output.GetAwaiter().GetResult()
}

function Read-Result($http) {
    $line=$http -split "`n" | Where-Object {$_ -match '^data: \{'} | Select-Object -Last 1
    if(!$line){ throw 'No MCP response' }
    ($line -replace '^data: ','') | ConvertFrom-Json
}
$initial=Invoke-Mcp @{jsonrpc='2.0';id=1;method='initialize';params=@{protocolVersion='2025-03-26';capabilities=@{};clientInfo=@{name='android-local-smoke';version='1'}}} ''
$session=[regex]::Match($initial,'(?im)^mcp-session-id: ([^\r\n]+)').Groups[1].Value.Trim()
if(!$session){throw 'No MCP session; open the app and start a local session.'}
Invoke-Mcp @{jsonrpc='2.0';method='notifications/initialized'} $session | Out-Null
$tools=(Read-Result (Invoke-Mcp @{jsonrpc='2.0';id=2;method='tools/list'} $session)).result.tools
$expected=@('create_shared_file','device_info','get_instructions','helper_status','input_text','key','launch_app','list_packages','list_shared_files','ping','read_shared_file','receive_file','screenshot','shell','swipe','tap')
if(Compare-Object ($tools.name|Sort-Object) $expected){throw 'Unexpected exposed tool list'}
Write-Output 'PASS: exact MCP tool allowlist'
function Invoke-Tool($name,$arguments) {
    (Read-Result (Invoke-Mcp @{jsonrpc='2.0';id=3;method='tools/call';params=@{name=$name;arguments=$arguments}} $session)).result
}
$ping=Invoke-Tool 'ping' @{}
if($ping.isError -or $ping.content[0].text -ne 'pong'){throw 'ping failed'}
Write-Output 'PASS: ping'
$helper=Invoke-Tool 'helper_status' @{}
if ($ExpectHelper -eq $helper.isError) { throw 'Unexpected helper status' }
Write-Output "PASS: helper attachment expectation ($ExpectHelper)"
if($ExpectHelper) {
    $info=Invoke-Tool 'device_info' @{}
    if($info.isError -or $info.content[0].text -notmatch '^Android '){throw 'device_info failed'}
    Write-Output "PASS: $($info.content[0].text)"
}
$invalid=Invoke-Tool 'tap' @{x=99999;y=0}
if(!$invalid.isError){throw 'Invalid coordinate unexpectedly accepted'}
Write-Output 'PASS: out-of-range input rejected without simulation'
$invalidPackage=Invoke-Tool 'launch_app' @{package='x;id'}
if(!$invalidPackage.isError){throw 'Invalid package accepted'}
$invalidText=Invoke-Tool 'input_text' @{text='%s'}
if(!$invalidText.isError){throw 'Reserved text accepted'}
$invalidPath=Invoke-Tool 'read_shared_file' @{path='/sdcard/Android/data/example';offset=0;max_bytes=10}
if(!$invalidPath.isError){throw 'Private storage path accepted'}
Write-Output 'PASS: invalid package, reserved text and private storage path rejected'
$invalidFile=Invoke-Tool 'receive_file' @{file=@{download_url='https://localhost/not-a-file';file_id='synthetic'};destination='rcmcp-test-invalid-url.bin'}
if(!$invalidFile.isError){throw 'Disallowed file download host accepted'}
Write-Output 'PASS: disallowed file download host rejected without network request'
if($ExpectHelper){
    $packages=Invoke-Tool 'list_packages' @{include_system=$false}
    if($packages.isError -or $packages.content[0].text -notmatch 'org.remotecontrolmcp.android'){throw 'Package list failed'}
    Write-Output 'PASS: own installed package present'
}
# No screenshot or simulated input; optional shell check only uses harmless commands.
$shell=Invoke-Tool 'shell' @{command='id';timeout_ms=1000}
if ($ExpectShell) {
    if ($shell.isError -or $shell.content[0].text -notmatch 'uid=2000') { throw 'Shell UID test failed' }
    Write-Output 'PASS: shell UID 2000'
    $errorOutput=Invoke-Tool 'shell' @{command='printf output; printf error >&2; exit 7';timeout_ms=1000}
    if ($errorOutput.isError -or $errorOutput.content[0].text -notmatch 'Exit code: 7' -or $errorOutput.content[0].text -notmatch 'output' -or $errorOutput.content[0].text -notmatch 'error') { throw 'Shell stdout/stderr test failed' }
    $timed=Invoke-Tool 'shell' @{command='sleep 3';timeout_ms=100}
    if ($timed.content[0].text -notmatch 'Timed out') { throw 'Shell timeout test failed' }
    Write-Output 'PASS: shell stdout/stderr, exit status and timeout'
} else {
    if (!$shell.isError) { throw 'Shell unexpectedly enabled' }
    Write-Output 'PASS: shell denied without explicit opt-in'
}
