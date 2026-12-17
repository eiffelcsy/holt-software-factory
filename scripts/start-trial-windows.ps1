param([switch]$Stop)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$trial = Join-Path $repo 'trial'
$trialState = Join-Path $trial 'windows-state'
$demo = Join-Path $trial 'windows-demo'
$app = Join-Path $repo 'dist\windows\Holt.exe'
$bin = Join-Path $repo 'dist\windows\bin'
$holt = Join-Path $bin 'holt.exe'
if (-not (Test-Path -LiteralPath $app) -or -not (Test-Path -LiteralPath $holt)) { throw 'Build first: scripts\build-app.ps1' }
New-Item -ItemType Directory -Force -Path $trialState | Out-Null
$env:HOLT_HOME = $trialState
$env:PATH = "$bin;$env:APPDATA\npm;$env:PATH"
$OutputEncoding = New-Object System.Text.UTF8Encoding($false)
Set-Location $repo

function Invoke-Holt([string]$Method, $Params = @{}) {
    $data = $Params | ConvertTo-Json -Depth 50 -Compress
    $oldPreference = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $response = $data | & $holt api $Method -
    $code = $LASTEXITCODE
    $ErrorActionPreference = $oldPreference
    if ($code -ne 0) { throw "Holt API failed: $Method" }
    if ($response) { return (($response -join "`n") | ConvertFrom-Json) }
}
function Write-Utf8([string]$Path, [string]$Text) { [IO.File]::WriteAllText($Path, $Text, (New-Object Text.UTF8Encoding($false))) }

$appPidFile = Join-Path $trialState 'app.pid'
if ($Stop) {
    try { $null = Invoke-Holt 'pause' } catch { }
    if (Test-Path -LiteralPath $appPidFile) {
        $existing = Get-Process -Id ([int](Get-Content -LiteralPath $appPidFile)) -ErrorAction SilentlyContinue
        if ($existing -and $existing.Path -eq $app) { $existing | Stop-Process }
    }
    & $holt foreman uninstall
    if ($LASTEXITCODE -ne 0) { throw 'The trial backend could not stop.' }
    Write-Output 'Stopped the native Windows trial.'
    exit 0
}

if (Test-Path -LiteralPath $appPidFile) {
    $existing = Get-Process -Id ([int](Get-Content -LiteralPath $appPidFile)) -ErrorAction SilentlyContinue
    if ($existing -and $existing.Path -eq $app) {
        if (-not ('HoltTrialWindow' -as [type])) {
            Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class HoltTrialWindow {
  private delegate bool Visitor(IntPtr window, IntPtr data);
  [DllImport("user32.dll")] private static extern bool EnumWindows(Visitor visit, IntPtr data);
  [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, StringBuilder text, int count);
  [DllImport("user32.dll")] private static extern bool ShowWindowAsync(IntPtr window, int state);
  [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr window);
  public static void Show(int pid) {
    EnumWindows((window, data) => {
      uint owner; GetWindowThreadProcessId(window, out owner);
      if (owner != pid) return true;
      var text = new StringBuilder(64); GetWindowText(window, text, text.Capacity);
      if (text.ToString() != "Holt") return true;
      ShowWindowAsync(window, 9); SetForegroundWindow(window); return false;
    }, IntPtr.Zero);
  }
}
'@
        }
        [HoltTrialWindow]::Show($existing.Id)
        Write-Output "Holt is already running ($($existing.Id))."
        exit 0
    }
}

if (-not (Test-Path -LiteralPath (Join-Path $demo '.git'))) {
    if ((Test-Path -LiteralPath $demo) -and (Get-ChildItem -LiteralPath $demo -Force | Select-Object -First 1)) { throw 'The trial folder is occupied by files that are not the prepared Git demo.' }
    New-Item -ItemType Directory -Force -Path (Join-Path $demo 'tests') | Out-Null
    Write-Utf8 (Join-Path $demo 'index.html') '<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Holt Windows trial</title><style>body{background:#1c1b1a;color:#cecdc3;font:18px/1.7 system-ui;max-width:780px;margin:100px auto;padding:24px}h1{font-size:56px;font-weight:300}</style></head><body><h1>Small things, well made.</h1><p>A local Windows software-factory trial.</p></body></html>'
    Write-Utf8 (Join-Path $demo 'package.json') '{"name":"holt-windows-trial","private":true,"scripts":{"test":"node --test"}}'
    Write-Utf8 (Join-Path $demo 'tests\site.test.mjs') @'
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
test('the page has a title, heading and language', () => {
  assert.ok(html.includes('<title>Holt Windows trial</title>'));
  assert.ok(html.includes('<h1>'));
  assert.ok(html.includes('<html lang="en">'));
});
'@
    & git -C $demo init -q -b main
    & git -C $demo config user.name 'Holt Trial'
    & git -C $demo config user.email 'holt-trial@localhost'
    & git -C $demo config core.autocrlf false
    & git -C $demo add .
    & git -C $demo commit -qm 'Start the native Windows trial'
    if ($LASTEXITCODE -ne 0) { throw 'Could not initialize the demo repository.' }
}

& $holt foreman install
if ($LASTEXITCODE -ne 0) { throw 'Could not start the Windows backend.' }
$ready = $false
for ($attempt = 0; $attempt -lt 50; $attempt++) {
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & $holt api status *> $null
    $ready = $LASTEXITCODE -eq 0
    $ErrorActionPreference = $previous
    if ($ready) { break }
    Start-Sleep -Milliseconds 100
}
if (-not $ready) { throw "Backend startup failed; see $trialState\foreman.log" }
$projects = @(Invoke-Holt 'projects')
if (-not ($projects | Where-Object { $_.name -eq 'windows-demo' })) {
    $null = Invoke-Holt 'add_project' @{path=$demo;name='windows-demo'}
    $null = Invoke-Holt 'write_direction' @{project='windows-demo';text="# Direction`n`n## Vision`nA small website demonstrating native Windows agent development.`n`n## Pillars`n- **Clarity**: accessible HTML and plain copy.`n- **Simplicity**: no runtime dependencies.`n`n## Now`nMake one contained improvement and verify it with Node tests.`n`n## Never`nNo remote pushes, deployments, tracking or added dependencies.`n"}
    $null = Invoke-Holt 'new_item' @{project='windows-demo';title='Add an About section to the demo page';kind='plan';body='Add an accessible About section in the existing style, and a built-in Node test for it.'}
    $item = @(Invoke-Holt 'items' @{project='windows-demo'})[0]
    $text = @"
---
id: $($item.id)
title: Add an About section to the demo page
kind: plan
status: planned
impact: H
effort: S
source: owner
pillar: clarity
depends_on: []
done_when:
  - index.html has an accessible About section explaining the demo.
  - A Node test checks the new section, and npm test passes.
steps:
  - { n: 1, title: Add and test the About section, effort: S, status: planned }
---
Add a short About section to index.html in its current style. Use semantic HTML and a heading. Add a built-in Node test covering the section. Do not add dependencies or change project configuration.
"@
    $null = Invoke-Holt 'write_item' @{project='windows-demo';id=$item.id;text=$text}
    $null = Invoke-Holt 'write_machine_config' @{
        agents=@{codex=@{adapter=(Join-Path $bin 'holt-agent-codex.exe');accounts=@('windows-subscription')}}
        accounts=@{'windows-subscription'=@{windows=@('5h','7d');guess=@{'5h'=25000000;'7d'=250000000}}}
        projects=@{'windows-demo'=@{path=$demo;share=1}}
        limits=@{max_parallel_runs=2;verify_tries=2;run_max_tokens=3000000;run_timeout_seconds=900}
    }
}
$process = Start-Process -FilePath $app -WorkingDirectory $repo -RedirectStandardOutput (Join-Path $trialState 'app.log') -RedirectStandardError (Join-Path $trialState 'app-errors.log') -PassThru
Write-Utf8 $appPidFile ([string]$process.Id)
Write-Output "Opened native Windows Holt ($($process.Id)). Demo remains paused; no model calls were made."
