param([switch] $Compact)
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
npm.cmd run build
if ($LASTEXITCODE -ne 0) { throw 'React build failed.' }
cargo build --manifest-path src-tauri/Cargo.toml --bins --features ui-qa,tauri/custom-protocol
if ($LASTEXITCODE -ne 0) { throw 'WebView2 test build failed.' }
$data = Join-Path (Get-Location) ('.local\qa-' + [guid]::NewGuid().ToString('N'))
New-Item -Path $data -ItemType Directory | Out-Null
$env:BODYLEDGER_DATA_DIR = $data
$env:BODYLEDGER_QA_COMPACT = if ($Compact) { '1' } else { $null }
$exe = (Resolve-Path -LiteralPath 'src-tauri\target\debug\bodyledger.exe').Path
$job = Start-Process -FilePath $exe -PassThru -WindowStyle Hidden
if (-not $job.WaitForExit(150000)) { throw 'WebView2 test timed out.' }
$report = Join-Path $data 'ui-report.json'
Write-Output $report
Get-Content -LiteralPath $report -Encoding UTF8 -Raw
if ($job.ExitCode -ne 0) { throw 'WebView2 test failed.' }
