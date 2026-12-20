param([switch]$CheckOnly,[switch]$Stop)
$ErrorActionPreference = 'Stop'
$root=Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $root
$url='http://127.0.0.1:5882/play/'
$log=Join-Path $root 'work\game'
[void](New-Item -Path $log -ItemType Directory -Force)
$marker=Join-Path $log 'garden.pid'
function Test-GardenReady {
  try {
    $r=Invoke-WebRequest -Uri $url -UseBasicParsing -TimeoutSec 3
    return ($r.StatusCode -eq 200 -and $r.Content.Contains('/play/load.mjs'))
  } catch {return $false}
}
if($Stop){
  if(Test-Path -LiteralPath $marker) {
    $owner=[int](Get-Content -LiteralPath $marker -TotalCount 1)
    $instance=Get-CimInstance Win32_Process -Filter "ProcessId=$owner"
    $script=Join-Path $PSScriptRoot 'server.mjs'
    if($instance -and $instance.Name -eq 'node.exe' -and $instance.CommandLine.Contains($script)){
      Stop-Process -Id $owner
    }
  }
  exit 0
}
if(!(Test-GardenReady)){
  foreach($file in @('humanoit\node_modules\vite','vendor\ThreadFit\ThreadFit\runtime\src\Accelerated.dll','vendor\ThreadFit\ThreadFit\runtime\src\ThreadFit.dll','game\controls.json','output\Lilia-Contact.humanoit','output\Contact\weights.bin')){
    if(!(Test-Path -LiteralPath $file)){throw "Missing required file: $file"}
  }
  $node=(Get-Command node.exe -ErrorAction Stop).Source
  & python -B -c 'import numpy'
  if($LASTEXITCODE -ne 0){throw 'Python with NumPy is required for ThreadFit.'}
  $script=Join-Path $PSScriptRoot 'server.mjs'
  $service=Start-Process -FilePath $node -ArgumentList ('"'+$script+'"') -WorkingDirectory $root -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $log 'service.log') -RedirectStandardError (Join-Path $log 'service.err')
  Set-Content -LiteralPath $marker -Value $service.Id -Encoding Ascii
  for($k=0;$k -lt 60;$k++){
    Start-Sleep -Milliseconds 500
    if($service.HasExited){throw "Server failed. Check $log\service.err"}
    if(Test-GardenReady){break}
  }
  if(!(Test-GardenReady)){throw "Could not start. Check $log\service.err"}
}
Write-Host $url
if(!$CheckOnly){
  $browsers=@("$env:ProgramFiles\Google\Chrome\Application\chrome.exe","$env:LOCALAPPDATA\Google\Chrome\Application\chrome.exe","${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe")
  foreach($browser in $browsers){
    if(Test-Path -LiteralPath $browser){Start-Process -FilePath $browser -ArgumentList $url -WindowStyle Normal;exit 0}
  }
  Start-Process -FilePath $url -WindowStyle Normal
}
