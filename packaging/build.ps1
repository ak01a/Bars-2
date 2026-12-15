param([string]$BuildVersion)
$ErrorActionPreference='Stop'
Set-Location (Split-Path $PSScriptRoot)
if(!$BuildVersion){$BuildVersion=([regex]::Match((Get-Content Cargo.toml -Raw),'(?m)^version\s*=\s*"([^"]+)"')).Groups[1].Value}
if($BuildVersion -notmatch '^[0-9][a-zA-Z0-9.-]+$'){throw 'Invalid version'}
cargo test --release --locked
if($LASTEXITCODE){throw 'Tests failed'}
cargo build --release --locked
if($LASTEXITCODE){throw 'Build failed'}
$dir=(Resolve-Path 'target/release').Path
$setup="$dir\Bars-2-Setup-$BuildVersion.exe"
(Get-Content packaging/Setup.cs -Raw).Replace('__VERSION__',$BuildVersion) | Set-Content "$dir\Setup.cs" -Encoding UTF8
Compress-Archive -LiteralPath "$dir\bars2.exe" -DestinationPath "$dir\BarsPackage.zip" -Force
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe /platform:x64 /r:System.IO.Compression.dll /r:System.IO.Compression.FileSystem.dll "/resource:$dir\BarsPackage.zip,BarsPackage.zip" "/out:$setup" "$dir\Setup.cs"
if($LASTEXITCODE){throw 'Installer compile failed'}
Get-FileHash $setup

