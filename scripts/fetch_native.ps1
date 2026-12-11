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

$OrtVersion = "1.22.0"
$OrtZipName = "onnxruntime-win-x64-$OrtVersion.zip"
$OrtUrl = "https://github.com/microsoft/onnxruntime/releases/download/v$OrtVersion/$OrtZipName"
$TmpOrtZip = Join-Path ([System.IO.Path]::GetTempPath()) $OrtZipName
$TmpOrtDir = Join-Path ([System.IO.Path]::GetTempPath()) "ort-extract-$OrtVersion"

Write-Host "[1/4] Downloading $AssetName..."
Invoke-WebRequest -Uri $Url -OutFile $TmpArchive -UseBasicParsing

Write-Host "[2/4] Extracting transcribe.cpp runtime into $OutDir..."
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
tar -xzf $TmpArchive --strip-components=1 -C $OutDir

Write-Host "[3/4] Downloading ONNX Runtime ($OrtVersion) for Silero VAD v5..."
Invoke-WebRequest -Uri $OrtUrl -OutFile $TmpOrtZip -UseBasicParsing
Remove-Item -Recurse -Force $TmpOrtDir -ErrorAction SilentlyContinue
Expand-Archive -Path $TmpOrtZip -DestinationPath $TmpOrtDir -Force
Copy-Item -Force (Join-Path $TmpOrtDir "onnxruntime-win-x64-$OrtVersion\lib\onnxruntime.dll") (Join-Path $OutDir "onnxruntime.dll")

Write-Host "[4/4] Cleaning up temporary archives..."
Remove-Item -Force $TmpArchive, $TmpOrtZip -ErrorAction SilentlyContinue
Remove-Item -Recurse -Force $TmpOrtDir -ErrorAction SilentlyContinue

if ((Test-Path (Join-Path $OutDir "transcribe.dll")) -and (Test-Path (Join-Path $OutDir "onnxruntime.dll"))) {
    Write-Host "Done! Native runtime ($Variant) + onnxruntime.dll installed in: $(Resolve-Path $OutDir)"
} else {
    throw "Extraction succeeded, but transcribe.dll or onnxruntime.dll was not found in $OutDir"
}
