param([string]$Serial)
$ErrorActionPreference='Stop'
$adb=(Get-Command adb).Source
$adbArgs=@()
if($Serial){$adbArgs=@('-s',$Serial)}
else {
    $devices=@(& $adb devices -l|Where-Object {$_ -match '^\S+\s+device\s'})
    $razrs=@($devices|Where-Object {$_ -match '\bmodel:motorola_razr_fold\b'})
    if($razrs.Count -eq 1){$selected=$razrs[0]}
    elseif($devices.Count -eq 1){$selected=$devices[0]}
    else{throw 'No unambiguous authorised Android target. Specify -Serial.'}
    $adbArgs=@('-s',($selected -split '\s+')[0])
}
$apk=(& $adb @adbArgs shell pm path org.remotecontrolmcp.android|Select-Object -First 1).Trim()
if($apk -notmatch '^package:/data/app/.+/base\.apk$'){throw 'Installed base APK not found'}
$helper=($apk -replace '^package:','') -replace '/base\.apk$','/lib/arm64/libandroid_helper.so'
& $adb @adbArgs shell $helper
if($LASTEXITCODE){throw 'Helper launcher failed'}
Write-Output 'Helper launcher invoked. Check the phone session status for Binder attachment.'
