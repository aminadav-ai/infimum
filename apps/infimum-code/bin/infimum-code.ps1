# Infimum Code Launcher for Windows (PowerShell)
$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$StudioRoot = Split-Path -Parent $ScriptDir
$env:PATH = "$ScriptDir;$env:PATH"
$env:INFIMUM_CODE_HOME = $StudioRoot

$AgentdBin = Join-Path $ScriptDir "infimum-agentd.exe"
$WebBin = Join-Path $ScriptDir "infimum-web.exe"
$CapsulePath = Join-Path $StudioRoot "capsule\infimum_code.ifw"

if (-not (Test-Path $AgentdBin)) { throw "infimum-agentd.exe not found at $AgentdBin" }
if (-not (Test-Path $WebBin)) { throw "infimum-web.exe not found at $WebBin" }

# Generate 256-bit random session token
$bytes = New-Object byte[] 32
[System.Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
$Token = -join ($bytes | ForEach-Object { $_.ToString("x2") })
$env:INFIMUM_AGENT_TOKEN = $Token

$ReadyFile = [System.IO.Path]::GetTempFileName()
$AgentArgs = @("--port=0", "--allow-user-workspaces", "--allow-proc")
$WebExtra = @()
foreach ($a in $args) {
  if ($a -eq "--dev-mode" -or $a -eq "--turbo" -or $a -eq "--turbo-mode") {
    $AgentArgs += $a
  } else {
    $WebExtra += $a
  }
}

$AgentProc = Start-Process -FilePath $AgentdBin -ArgumentList $AgentArgs -RedirectStandardOutput $ReadyFile -WindowStyle Hidden -PassThru
try {
  $Port = ""
  for ($i = 0; $i -lt 60; $i++) {
    if (Test-Path $ReadyFile) {
      $content = Get-Content -Path $ReadyFile -Raw -ErrorAction SilentlyContinue
      if ($content -match "INFIMUM_AGENTD_READY port=([0-9]+)") {
        $Port = $Matches[1]
        break
      }
    }
    Start-Sleep -Milliseconds 50
  }
  if (-not $Port) { throw "infimum-agentd failed to start on localhost" }

  $WebArgs = @(
    $CapsulePath,
    "--title=Infimum Code",
    "--app-id=infimum-code",
    "--allow-clipboard",
    "--allow-net=127.0.0.1:$Port",
    "--allow-net=infimum-lang.org",
    "--cap-arg=AGENT_URL=http://127.0.0.1:$Port",
    "--cap-arg=AGENT_TOKEN=$Token"
  ) + $WebExtra

  & $WebBin @WebArgs
} finally {
  if ($AgentProc -and -not $AgentProc.HasExited) {
    Stop-Process -Id $AgentProc.Id -Force -ErrorAction SilentlyContinue
  }
  Remove-Item -Path $ReadyFile -Force -ErrorAction SilentlyContinue
}
