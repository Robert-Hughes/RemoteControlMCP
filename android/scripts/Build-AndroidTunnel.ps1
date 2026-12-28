param(
    [Parameter(Mandatory)][string]$SourceDirectory,
    [string]$GoExe = 'go',
    [string]$Ndk = "$env:ANDROID_NDK_ROOT"
)
$ErrorActionPreference = 'Stop'
$commit = '72a71696e39463b60e1b9a9eb87fe98d75c3aec1'
$source = (Resolve-Path -LiteralPath $SourceDirectory).Path
if ((git -C $source rev-parse HEAD).Trim() -ne $commit) { throw "Expected upstream v0.0.23 ($commit)." }
if (git -C $source status --porcelain) { throw 'Tunnel source checkout must be clean.' }
$llvm = Join-Path $Ndk 'toolchains\llvm\prebuilt\windows-x86_64\bin'
$clang = Join-Path $llvm 'clang.exe'
if (!(Test-Path -LiteralPath $clang)) { throw 'NDK clang missing.' }
$prebuilt = Join-Path $PSScriptRoot '..\prebuilt'
$destination = Join-Path $prebuilt 'arm64-v8a'
$metadata = Join-Path $prebuilt 'tunnel-provenance'
New-Item -ItemType Directory -Force $destination,$metadata | Out-Null
$artifact = Join-Path $destination 'libtunnel_client.so'
$env:GOOS='android'
$env:GOARCH='arm64'
$env:CGO_ENABLED='1'
$env:CC=('"'+$clang+'" --target=aarch64-linux-android28')
$env:GOENV='off'
$env:GOTOOLCHAIN='local'
$env:CGO_LDFLAGS='-Wl,-z,max-page-size=16384'
Push-Location $source
try {
    $version = & $GoExe version
    if ($version -notmatch 'go1\.27\.5 ') { throw 'Use the pinned Go 1.27.5 toolchain.' }
    $ldflags = '-s -w -X github.com/openai/tunnel-client/pkg/version.GitSHA=72a71696 -X github.com/openai/tunnel-client/pkg/version.Flavor=runtime -X github.com/openai/tunnel-client/pkg/version.GoVersion=go1.27.5 -X ''github.com/openai/tunnel-client/pkg/version.BuildFlags=-trimpath -buildvcs=false'''
    # Native bionic resolver (rather than pure Go DNS config assumptions), narrow runtime only.
    & $GoExe build -trimpath -buildvcs=false -mod=readonly -tags netcgo -buildmode=pie -ldflags $ldflags -o $artifact ./cmd/client-runtime
    if ($LASTEXITCODE) { throw 'Native Android tunnel build failed.' }
    & "$llvm\llvm-readelf.exe" -l -h -d $artifact | Set-Content -Encoding utf8 (Join-Path $metadata 'elf.txt')
    if ($LASTEXITCODE) { throw 'ELF inspection failed.' }
    & $GoExe version -m $artifact | Set-Content -Encoding utf8 (Join-Path $metadata 'go-build-info.txt')
    & $GoExe list -mod=readonly -tags netcgo -deps -f '{{if .Module}}{{.Module.Path}}|{{.Module.Version}}{{end}}' ./cmd/client-runtime |
        Where-Object {$_} | Sort-Object -Unique | Set-Content -Encoding utf8 (Join-Path $metadata 'android-dependencies.txt')
    if ($LASTEXITCODE) { throw 'Dependency inventory failed.' }
    Copy-Item -LiteralPath (Join-Path $source 'LICENSE'),(Join-Path $source 'NOTICE'),(Join-Path $source 'compliance\oss-license-report-runtime.txt') -Destination $metadata
    # Assemble the licence texts for the actual Android dependency graph, not
    # just the upstream desktop report. Fail closed if an Android dependency
    # lacks a corresponding reviewed upstream licence path.
    $report = Get-Content -LiteralPath (Join-Path $source 'compliance\oss-license-report-runtime.txt')
    $reviewed = $report | Where-Object { ($_ -split '\|').Length -eq 6 -and $_ -notmatch '^DEPENDENCY\|' } | ForEach-Object {
        $parts = $_ -split '\|'
        [pscustomobject]@{ Dependency=$parts[0]; Version=$parts[2]; LicensePath=$parts[4] }
    }
    $modcache = (& $GoExe env GOMODCACHE).Trim()
    $goroot = (& $GoExe env GOROOT).Trim()
    $notices = Join-Path $metadata 'android-tunnel-notices.txt'
    $text = [Text.StringBuilder]::new()
    foreach($notice in @(@{Title='OpenAI LICENSE';Path=(Join-Path $source 'LICENSE')},
                         @{Title='OpenAI NOTICE';Path=(Join-Path $source 'NOTICE')},
                         @{Title='Go LICENSE';Path=(Join-Path $goroot 'LICENSE')},
                         @{Title='Go PATENTS';Path=(Join-Path $goroot 'PATENTS')})) {
        [void]$text.AppendLine("===== $($notice.Title) =====")
        [void]$text.AppendLine([IO.File]::ReadAllText($notice.Path))
    }
    $paths=[Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach($module in (Get-Content -LiteralPath (Join-Path $metadata 'android-dependencies.txt'))) {
        $parts=$module -split '\|',2
        if($parts.Length -ne 2 -or !$parts[1]) {continue}
        $prefix=$parts[0]+'@'+$parts[1]+'/'
        $matches=$reviewed|Where-Object {$_.LicensePath.StartsWith($prefix,[StringComparison]::Ordinal)}
        if(!$matches){throw "Android dependency not covered by upstream reviewed notice: $module"}
        foreach($item in $matches) {
            if(!$paths.Add($item.LicensePath)){continue}
            # Go module cache encodes each uppercase ASCII letter as ! + lowercase.
            $pathParts=[regex]::Match($item.LicensePath,'^(.*?@[^/]+)/(.*)$')
            if(!$pathParts.Success){throw "Invalid reviewed licence path: $($item.LicensePath)"}
            $escaped=[regex]::Replace($pathParts.Groups[1].Value,'[A-Z]',{param($m) '!'+$m.Value.ToLowerInvariant()})
            $file=Join-Path $modcache ($escaped+'/'+$pathParts.Groups[2].Value)
            if(!(Test-Path -LiteralPath $file -PathType Leaf)){throw "Required licence missing: $($item.LicensePath)"}
            [void]$text.AppendLine("===== $($item.LicensePath) =====")
            [void]$text.AppendLine([IO.File]::ReadAllText($file))
        }
    }
    [IO.File]::WriteAllText($notices,$text.ToString(),[Text.UTF8Encoding]::new($false))
    $hash = (Get-FileHash $artifact -Algorithm SHA256).Hash
    @("Upstream repository: https://github.com/openai/tunnel-client","Commit: $commit","Target: android/arm64; API 28; cgo/bionic","Go: $version","SHA256: $hash") |
        Set-Content -Encoding utf8 (Join-Path $metadata 'PROVENANCE.txt')
    Write-Output "Built and inspected native Android tunnel runtime (SHA256: $hash)."
} finally { Pop-Location }
