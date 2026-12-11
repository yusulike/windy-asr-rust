param(
    [ValidateSet("cpu-vulkan", "cuda")]
    [string]$Variant = "cpu-vulkan",
    [string]$OutDir = ".\native",
    [string]$Version = "0.6.0"
)

$ErrorActionPreference = "Stop"

$AssetName = "transcribe-native-$Version-windows-x86_64-$Variant.tar.gz"
$Url = "https://github.com/handy-computer/transcribe.cpp/releases/download/v$Version/$AssetName"
$TmpArchive = Join-Path ([System.IO.Path]::GetTempPath()) $AssetName

Write-Host "[1/3] Downloading $AssetName..."
Invoke-WebRequest -Uri $Url -OutFile $TmpArchive -UseBasicParsing

Write-Host "[2/3] Extracting into $OutDir..."
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
tar -xzf $TmpArchive --strip-components=1 -C $OutDir

Write-Host "[3/3] Cleaning up temporary archive..."
Remove-Item -Force $TmpArchive -ErrorAction SilentlyContinue

if (Test-Path (Join-Path $OutDir "transcribe.dll")) {
    Write-Host "Done! Native runtime ($Variant) installed in: $(Resolve-Path $OutDir)"
} else {
    throw "Extraction succeeded, but transcribe.dll was not found in $OutDir"
}
