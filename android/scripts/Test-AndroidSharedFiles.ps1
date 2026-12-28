param([string]$Serial)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'Test-AndroidMcp.ps1') -Serial $Serial -ExpectHelper -ExpectShell | Out-Null
$adbArgs=@();if($Serial){$adbArgs=@('-s',$Serial)}
$folder='/sdcard/Download/rcmcp-test-'+[guid]::NewGuid().ToString('N')
$small="$folder/small.txt";$big="$folder/big.bin"
$local=Join-Path $env:TEMP ('rcmcp-file-test-'+[guid]::NewGuid().ToString('N')+'.bin')
$sample=[Text.Encoding]::UTF8.GetBytes('Remote Control MCP test fixture')
$created=$false
try {
    & adb @adbArgs shell mkdir $folder
    if($LASTEXITCODE){throw 'Could not create unique test directory'}
    $created=$true
    $result=Invoke-Tool 'create_shared_file' @{path=$small;data_base64=[Convert]::ToBase64String($sample)}
    if($result.isError){throw 'Create fixture failed'}
    $result=Invoke-Tool 'create_shared_file' @{path=$small;data_base64=[Convert]::ToBase64String($sample)}
    if(!$result.isError){throw 'Overwrite was accepted'}
    $result=Invoke-Tool 'read_shared_file' @{path=$small;offset=0;max_bytes=100}
    if($result.isError){throw 'Read fixture failed'}
    $content=$result.content[0].text|ConvertFrom-Json
    if(!$content.eof -or $content.data_base64 -ne [Convert]::ToBase64String($sample)){throw 'Read fixture mismatch'}
    # Synthetic bytes only; never inspect any existing user file.
    $bytes=[byte[]]::new(1048576);[Random]::new(421).NextBytes($bytes)
    [IO.File]::WriteAllBytes($local,$bytes)
    & adb @adbArgs push $local $big|Out-Null
    if($LASTEXITCODE){throw 'Could not stage synthetic fixture'}
    $result=Invoke-Tool 'list_shared_files' @{path=$folder;limit=10}
    if($result.isError){throw 'List fixture directory failed'}
    $entries=($result.content[0].text|ConvertFrom-Json).entries
    if(@($entries).Count -ne 2 -or $entries.name -notcontains 'big.bin' -or $entries.name -notcontains 'small.txt'){throw 'List mismatch'}
    $result=Invoke-Tool 'read_shared_file' @{path=$big;offset=0;max_bytes=1048576}
    if($result.isError){throw 'Large PFD response failed'}
    $content=$result.content[0].text|ConvertFrom-Json
    if(!$content.eof -or $content.data_base64 -ne [Convert]::ToBase64String($bytes)){throw 'Large PFD transfer mismatch'}
    Write-Output 'PASS: create, overwrite refusal, list, small read and exact 1 MiB PFD/base64 round trip'
    $result=Invoke-Tool 'launch_app' @{package='org.remotecontrolmcp.android'}
    if($result.isError){throw 'Own app launch failed'}
    Write-Output 'PASS: own app launcher resolved and started'
} finally {
    if($created){
        & adb @adbArgs shell rm -f $small $big|Out-Null
        & adb @adbArgs shell rmdir $folder|Out-Null
    }
    if(Test-Path -LiteralPath $local){Remove-Item -LiteralPath $local}
}
