param(
    [Parameter(Mandatory)][string]$Keystore,
    [string]$Alias='remote-control-mcp',
    [string]$BuildTools=(Join-Path $env:ANDROID_HOME 'build-tools\36.0.0')
)
$ErrorActionPreference='Stop'
$keystorePath=(Resolve-Path -LiteralPath $Keystore).Path
$repo=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path.TrimEnd('\')+'\'
if($keystorePath.StartsWith($repo,[StringComparison]::OrdinalIgnoreCase)){throw 'Keep signing keys outside the repository.'}
if($keystorePath -match '(?i)debug\.keystore$'){throw 'Do not use the Android debug signing key for a real tunnel.'}
$apkRoot=Join-Path $PSScriptRoot '..\app\build\outputs\apk\release'
$inputApk=Join-Path $apkRoot 'app-release-unsigned.apk'
$outputApk=Join-Path $apkRoot 'app-release-signed.apk'
if(!(Test-Path -LiteralPath $inputApk)){throw 'Build the release APK first.'}
$aapt=Join-Path $BuildTools 'aapt.exe'
$align=Join-Path $BuildTools 'zipalign.exe'
$signer=Join-Path $BuildTools 'apksigner.bat'
if((& $aapt dump badging $inputApk) -match 'application-debuggable'){throw 'Refusing to sign a debuggable APK for real tunnel use.'}
& $align -c -P 16 4 $inputApk
if($LASTEXITCODE){throw 'APK alignment failed.'}
# apksigner prompts the owner interactively; no password argument, environment variable or output log.
& $signer sign --ks $keystorePath --ks-key-alias $Alias --out $outputApk $inputApk
if($LASTEXITCODE){throw 'Signing failed.'}
& $signer verify --verbose --print-certs $outputApk
if($LASTEXITCODE){throw 'Signature verification failed.'}
Write-Output "Signed release: $outputApk"
