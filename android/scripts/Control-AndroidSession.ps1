param(
    [ValidateSet('Start','Stop','Restart')][string]$Action='Restart',
    [string]$Serial
)
$ErrorActionPreference='Stop'
$adb=(Get-Command adb.exe -ErrorAction SilentlyContinue).Source
if(!$adb){$adb=Join-Path $env:LOCALAPPDATA 'Android\Sdk\platform-tools\adb.exe'}
if(!(Test-Path -LiteralPath $adb -PathType Leaf)){throw 'ADB executable not found.'}
if(!$Serial){
    $devices=@(& $adb devices -l | Where-Object {$_ -match '^\S+\s+device\s.*\bmodel:motorola_razr_fold\b'})
    if($devices.Count -ne 1){throw 'No unique authorised Razr target. Supply -Serial.'}
    $Serial=($devices[0] -split '\s+')[0]
}
if($Serial -notmatch '^[A-Za-z0-9._:-]+$'){throw 'Invalid ADB serial.'}
$state=(& $adb -s $Serial get-state).Trim()
if($LASTEXITCODE -or $state -ne 'device'){throw 'ADB target is not connected/authorised.'}
$pkg='org.remotecontrolmcp.android'
$component="$pkg/.SessionReceiver"
$service="$pkg/.RemoteService"
function ReadService {
    $output=& $adb -s $Serial shell dumpsys activity services $service
    if($LASTEXITCODE){throw 'Could not query Android service status.'}
    return ($output -join "`n")
}
function HasService { return ((ReadService) -match 'ServiceRecord\{[^\r\n]*org\.remotecontrolmcp\.android/\.RemoteService') }
function SendControl($verb){
    $output=& $adb -s $Serial shell am broadcast --receiver-foreground -a "$pkg.${verb}_SESSION" -n $component
    if($LASTEXITCODE -or ($output -join "`n") -notmatch 'Broadcast completed: result=-1'){throw "Session $verb was not accepted: $output"}
}
function Await($test,$failure){
    for($i=0;$i -lt 40;$i++){
        if(& $test){return}
        Start-Sleep -Milliseconds 500
    }
    throw $failure
}
if($Action -eq 'Stop' -or $Action -eq 'Restart'){
    SendControl 'STOP'
    Await { !(HasService) } 'Session did not stop.'
    Write-Output 'Session stopped.'
}
if($Action -eq 'Start' -or $Action -eq 'Restart'){
    if(HasService){
        Write-Output 'Session already present; use Restart for a fresh helper and instruction snapshot.'
        return
    }
    SendControl 'START'
    Await { (ReadService) -match 'isForeground=true' } 'Session did not become foreground; check notification permission/background restrictions.'
    # Debug development installs can verify the private listener before bootstrapping.
    $debugAccess=$false
    try { & $adb -s $Serial shell run-as $pkg true 2>$null; $debugAccess=$LASTEXITCODE -eq 0 } catch {}
    if($debugAccess){
        Await { & $adb -s $Serial shell run-as $pkg test -S files/session/mcp.sock; return ($LASTEXITCODE -eq 0) } 'MCP listener did not appear.'
    } else {
        Start-Sleep -Seconds 2
    }
    & "$PSScriptRoot\Start-AndroidHelper.ps1" -Serial $Serial
    if($debugAccess){
        Await {
            $log=(& $adb -s $Serial shell run-as $pkg tail -n 40 files/audit.log) -join "`n"
            $start=$log.LastIndexOf('ADB started shell-capable session')
            $attached=$log.LastIndexOf('Android shell helper authenticated')
            return ($start -ge 0 -and $attached -gt $start)
        } 'Helper was not authenticated within 20 seconds.'
        Write-Output 'Session and shell helper ready.'
    } else {
        Write-Output 'Session started; helper launcher invoked.'
    }
    Write-Output 'Verify external Razr MCP ping and helper_status after the tunnel reconnects.'
}
