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
    $ldflags = "-s -w -X github.com/openai/tunnel-client/pkg/version.GitSHA=72a71696 -X github.com/openai/tunnel-client/pkg/version.Flavor=runtime -X github.com/openai/tunnel-client/pkg/version.GoVersion=go1.27.5"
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
    $hash = (Get-FileHash $artifact -Algorithm SHA256).Hash
    @("Upstream repository: https://github.com/openai/tunnel-client","Commit: $commit","Target: android/arm64; API 28; cgo/bionic","Go: $version","SHA256: $hash") |
        Set-Content -Encoding utf8 (Join-Path $metadata 'PROVENANCE.txt')
    Write-Output "Built and inspected native Android tunnel runtime (SHA256: $hash)."
} finally { Pop-Location }
