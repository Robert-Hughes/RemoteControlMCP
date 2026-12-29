param([string]$Serial,[switch]$ExpectHelper,[switch]$ExpectShell,[switch]$ExpectParity,[switch]$ExpectLineFiles,[switch]$ExpectMaxLineFiles,[switch]$SkipParityProcessTests,[switch]$ExpectSymlinkCheck,[switch]$ExpectIcon,[switch]$InstructionsOnly,[string]$ExpectLocalInstructionsPath)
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
    $psi.RedirectStandardInput=$true; $psi.RedirectStandardOutput=$true; $psi.StandardOutputEncoding=[Text.Encoding]::UTF8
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
if($ExpectIcon) {
    $metadata=(Read-Result $initial).result.serverInfo
    if($metadata.name -ne 'remote-control-mcp-android' -or $metadata.icons.Count -ne 1){throw 'Unexpected server identity/icon count'}
    $icon=$metadata.icons[0]
    if($icon.mimeType -ne 'image/png' -or $icon.sizes[0] -ne '256x256' -or !$icon.src.StartsWith('data:image/png;base64,')){throw 'Invalid icon metadata'}
    $expectedIcon=Join-Path (Split-Path (Split-Path $PSScriptRoot -Parent) -Parent) 'assets/mcp-android-icon.png'
    if($icon.src -ne ('data:image/png;base64,'+[Convert]::ToBase64String([IO.File]::ReadAllBytes($expectedIcon)))){throw 'Android initialize icon differs from approved PNG'}
    Write-Output 'PASS: actual initialize embeds exact approved Android device badge'
}
$session=[regex]::Match($initial,'(?im)^mcp-session-id: ([^\r\n]+)').Groups[1].Value.Trim()
if(!$session){throw 'No MCP session; open the app and start a local session.'}
Invoke-Mcp @{jsonrpc='2.0';method='notifications/initialized'} $session | Out-Null
$tools=(Read-Result (Invoke-Mcp @{jsonrpc='2.0';id=2;method='tools/list'} $session)).result.tools
$expected=@('create_shared_file','device_info','get_instructions','helper_status','input_text','key','launch_app','list_packages','list_shared_files','ping','read_shared_file','receive_file','screenshot','shell','swipe','tap')
if($ExpectParity){$expected += @('launch_process','process_status','read_binary_file','stop_process');$expected=$expected|Sort-Object}
if($ExpectLineFiles){$expected += @('read_file','write_file','insert_before_line','insert_after_line','list_directory','file_info');$expected=$expected|Sort-Object}
if(Compare-Object ($tools.name|Sort-Object) $expected){throw 'Unexpected exposed tool list'}
Write-Output 'PASS: exact MCP tool allowlist'
function Invoke-Tool($name,$arguments) {
    (Read-Result (Invoke-Mcp @{jsonrpc='2.0';id=3;method='tools/call';params=@{name=$name;arguments=$arguments}} $session)).result
}
if($InstructionsOnly -or $ExpectLocalInstructionsPath) {
    $shellTool=$tools | Where-Object name -eq 'shell'
    foreach($marker in 'UID 2000','cmd -l','cmd <service> help','get_instructions','https://developer.android.com/tools/adb','https://developer.android.com/tools/dumpsys') {
        if(!$shellTool.description.Contains($marker)){throw "Shell metadata missing $marker"}
    }
    $instructionResult=Invoke-Tool 'get_instructions' @{}
    $instructionText=$instructionResult.structuredContent.instructions
    if($instructionResult.isError -or !$instructionText -or $instructionText -ne $instructionResult.content[0].text){throw 'Instructions result missing or inconsistent'}
    foreach($marker in '# Remote Control MCP instructions','## Android-specific instructions','10 MiB','UID 2000') {
        if(!$instructionText.Contains($marker)){throw "General/Android guidance missing $marker"}
    }
    if($instructionText.Contains('100,000,000 bytes') -or $instructionText.Contains('Maximum request timeout')){throw 'Desktop instructions leaked into Android guidance'}
    if($ExpectLocalInstructionsPath) {
        $expectedLocal=[IO.File]::ReadAllText((Get-Item -LiteralPath $ExpectLocalInstructionsPath).FullName).Trim()
        if(!$instructionText.EndsWith($expectedLocal)){throw 'Loaded local instructions do not match master'}
    }
    Write-Output 'PASS: actual tools/list shell metadata, get_instructions common/platform and requested local snapshot'
    if($InstructionsOnly){return}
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

if($ExpectParity -and $ExpectHelper -and $ExpectShell -and !$SkipParityProcessTests) {
    function Start-TestProcess($argsList,[bool]$detached=$true,$timeout=10000,$action='stop') {
        $p=Invoke-Tool 'launch_process' @{process_name='/system/bin/sh'; arguments=$argsList; environment=@{inherit=$true;variables=@{}};detached=$detached;timeout_ms=$timeout;timeout_action=$action;max_output_bytes=16384}
        if($p.isError){throw "Process failed: $($p.content[0].text)"}
        $p.content[0].text | ConvertFrom-Json
    }
    $job=Start-TestProcess @('-c','printf first; sleep 1; printf last; printf err >&2; exit 7') $true
    if($job.status -notmatch '^detached' -or !$job.pid){throw 'Detached process did not start'}
    Start-Sleep -Seconds 2
    $state=(Invoke-Tool 'process_status' @{pid=$job.pid}).content[0].text | ConvertFrom-Json
    if($state.status -ne 'completed' -or $state.exit_code -ne 7 -or $state.stdout -ne 'firstlast' -or $state.stderr -ne 'err'){throw 'Detached process result mismatch'}
    $binary=Invoke-Tool 'read_binary_file' @{path=$state.stdout_file;max_bytes=1024}
    if($binary.isError -or ($binary.content[1].resource.blob -ne [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes('firstlast')))){throw 'Native resource did not preserve job output bytes'}
    Write-Output 'PASS: detached process, durable stdout/stderr, exit code, native resource'
    $cancel=Start-TestProcess @('-c','sleep 10; printf should_not_complete') $true
    $stopped=(Invoke-Tool 'stop_process' @{pid=$cancel.pid}).content[0].text | ConvertFrom-Json
    if($stopped.status -ne 'timed_out_stopped' -or $stopped.stdout -match 'should_not_complete'){throw 'Managed cancellation failed'}
    Write-Output 'PASS: detached process cancellation'
    $wait=Start-TestProcess @('-c','printf synchronous; exit 5') $false
    if($wait.status -ne 'completed' -or $wait.exit_code -ne 5 -or $wait.stdout -ne 'synchronous'){throw 'Synchronous process failed'}
    $detached=Start-TestProcess @('-c','sleep 1; printf detached') $false 100 'detach'
    if($detached.status -ne 'timed_out_detached'){throw 'Timeout detach failed'}
    Start-Sleep -Seconds 2
    $state=(Invoke-Tool 'process_status' @{pid=$detached.pid}).content[0].text | ConvertFrom-Json
    if($state.status -ne 'completed' -or $state.stdout -ne 'detached'){throw 'Timeout-detached process did not complete'}
    Write-Output 'PASS: synchronous process, timeout detach'
}
if($ExpectLineFiles -and $ExpectHelper -and $ExpectShell) {
    $dir="/sdcard/Download/rcmcp-line-test-$([guid]::NewGuid().ToString('N'))"
    $fixturePath="$dir/fixture.txt"
    $newPath="$fixturePath-new"
    $original="first"+[char]13+[char]10+"caf$([char]0xe9)"+[char]13+[char]10+"last"
    $bytes=[Text.Encoding]::UTF8.GetBytes($original)
    $mkdir=Invoke-Tool 'shell' @{command="mkdir '$dir'";timeout_ms=1000}
    if($mkdir.isError -or $mkdir.content[0].text -notmatch 'Exit code: 0'){throw 'Synthetic directory creation failed'}
    try {
        $result=Invoke-Tool 'create_shared_file' @{path=$fixturePath;data_base64=[Convert]::ToBase64String($bytes)}
        if($result.isError){throw 'Synthetic file create failed'}
        $read=(Invoke-Tool 'read_file' @{path=$fixturePath;start_line=1;end_line=3}).structuredContent
        if($read.text -ne ("1: first"+[char]10+"2: caf$([char]0xe9)"+[char]10+"3: last")){throw ("UTF-8/CRLF synthetic read mismatch: "+($read|ConvertTo-Json -Compress -Depth 5))}
        $wrong=(Invoke-Tool 'write_file' @{path=$fixturePath;start_line=2;end_line=2;expected_text='wrong';text='bad';create_if_missing=$false}).structuredContent
        if($wrong.status -ne 'content_mismatch'){throw 'Optimistic guard failed'}
        $new=(Invoke-Tool 'insert_before_line' @{path=$fixturePath;line=2;expected_anchor_text="caf$([char]0xe9)";text='inserted'}).structuredContent
        if($new.status -ne 'completed'){throw 'Before insertion failed'}
        $new=(Invoke-Tool 'insert_after_line' @{path=$fixturePath;line=3;expected_anchor_text="caf$([char]0xe9)";text='after'}).structuredContent
        if($new.status -ne 'completed'){throw 'After insertion failed'}
        $text='X'*20000
        $new=(Invoke-Tool 'write_file' @{path=$fixturePath;start_line=2;end_line=2;expected_text='inserted';text=$text;create_if_missing=$false}).structuredContent
        if($new.status -ne 'completed'){throw "Large PFD write failed: $($new.status)"}
        $read=Invoke-Tool 'read_binary_file' @{path=$fixturePath}
        $actual=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($read.content[1].resource.blob))
        $expected="first"+[char]13+[char]10+$text+[char]13+[char]10+"caf$([char]0xe9)"+[char]13+[char]10+"after"+[char]13+[char]10+"last"
        # The existing shared algorithm inherits the anchor/selected line terminator.
        if($actual -ne $expected){throw 'Exact edited byte content mismatch'}
        $info=(Invoke-Tool 'file_info' @{path=$fixturePath}).structuredContent
        if($info.kind -ne 'file' -or $info.size -ne [Text.Encoding]::UTF8.GetByteCount($actual)){throw 'File info mismatch'}
        $directory=(Invoke-Tool 'list_directory' @{path=$dir;limit=500}).structuredContent
        if(!$directory.entries -or !($directory.entries.name -contains (Split-Path -Leaf $fixturePath))){throw 'Directory listing did not find fixture'}
        $bad=Invoke-Tool 'write_file' @{path='/sdcard/Android/data/rcmcp-forbidden.txt';start_line=1;end_line=1;expected_text='';text='forbidden';create_if_missing=$true}
        if(!$bad.isError){throw 'Private storage path accepted'}
        $created=(Invoke-Tool 'write_file' @{path=$newPath;start_line=1;end_line=1;expected_text='';text='new';create_if_missing=$true}).structuredContent
        if($created.status -ne 'created'){throw "Exclusive file creation failed: $($created.status)"}
        $overwrite=(Invoke-Tool 'write_file' @{path=$newPath;start_line=1;end_line=1;expected_text='';text='overwrite';create_if_missing=$true}).structuredContent
        if($overwrite.status -ne 'content_mismatch'){throw 'Create must not overwrite existing content'}
        Write-Output 'PASS: shared exact reads/inserts/replacement, large PFD, native bytes, metadata, exclusive create and private path rejection'
    } finally {
        Invoke-Tool 'shell' @{command="rm -f '$fixturePath' '$newPath'; rmdir '$dir'";timeout_ms=1000}|Out-Null
    }
}
if($ExpectMaxLineFiles -and $ExpectLineFiles -and $ExpectHelper -and $ExpectShell) {
    $maxPath="/sdcard/Download/rcmcp-max-line-$([guid]::NewGuid().ToString('N')).txt"
    # Two maximum allowed UTF-8 fields, ~512 KiB request before JSON framing.
    $first=([string][char]0xe9)*131072
    $replacement=([string][char]0x3b2)*131072
    try {
        $created=(Invoke-Tool 'write_file' @{path=$maxPath;start_line=1;end_line=1;expected_text='';text=$first;create_if_missing=$true}).structuredContent
        if($created.status -ne 'created' -or $created.inserted_bytes -ne 262144){throw "Max 256KiB create failed: $($created.status)"}
        $edit=(Invoke-Tool 'write_file' @{path=$maxPath;start_line=1;end_line=1;expected_text=$first;text=$replacement;create_if_missing=$false}).structuredContent
        if($edit.status -ne 'completed' -or $edit.inserted_bytes -ne 262144){throw "Max PFD compare/replace failed: $($edit.status)"}
        $binary=Invoke-Tool 'read_binary_file' @{path=$maxPath;max_bytes=262144}
        if($binary.isError -or $binary.content[1].resource.blob -ne [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($replacement))){throw 'Max-size native resource bytes mismatch'}
        Write-Output 'PASS: 256 KiB create and 256 KiB exact compare + 256 KiB replacement in one PFD request; native resource byte-for-byte'
    } finally {
        Invoke-Tool 'shell' @{command="rm -f '$maxPath'";timeout_ms=1000}|Out-Null
    }
}
if($ExpectSymlinkCheck -and $ExpectLineFiles -and $ExpectHelper -and $ExpectShell) {
    $tag="rcmcp-symlink-test-$([guid]::NewGuid().ToString('N'))"
    $target="/data/local/tmp/$tag"
    $link="/data/local/tmp/remote-control-mcp-uploads/$tag"
    try {
        $stage=Invoke-Tool 'shell' @{command="umask 077; printf synthetic > '$target'; mkdir -p /data/local/tmp/remote-control-mcp-uploads; ln -s '$target' '$link'";timeout_ms=1000}
        if($stage.content[0].text -match 'Exit code: 0') {
            foreach($operation in 'read_file','read_binary_file','file_info'){
                $params=@{path=$link}
                if($operation -eq 'read_file'){$params.start_line=1;$params.end_line=1}
                $result=Invoke-Tool $operation $params
                if(!$result.isError){throw "$operation accepted out-of-scope symbolic link"}
            }
            Write-Output 'PASS: staged-path symlink escaping permitted roots rejected by all file read/metadata tools'
        } else { Write-Output 'SKIP: Android denied creation of synthetic symlink' }
    } finally {
        Invoke-Tool 'shell' @{command="rm -f '$link' '$target'";timeout_ms=1000}|Out-Null
    }
}