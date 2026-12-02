$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$playScript = Join-Path $PSScriptRoot 'play.ps1'
$exampleConfig = Join-Path $root 'victory.example.toml'
$config = Join-Path $root 'victory.toml'
$logDir = Join-Path $root 'logs'
$logPath = Join-Path $logDir ("launcher-{0}.log" -f (Get-Date -Format 'yyyyMMdd-HHmmss'))
$victory = Join-Path $root 'victory.exe'
if (-not (Test-Path $victory)) { $victory = Join-Path $root 'target\release\victory.exe' }
$bg = [Drawing.Color]::FromArgb(10, 7, 24)
$panel = [Drawing.Color]::FromArgb(24, 15, 45)
$pink = [Drawing.Color]::FromArgb(255, 45, 205)
$cyan = [Drawing.Color]::FromArgb(76, 207, 255)
$white = [Drawing.Color]::FromArgb(246, 239, 255)
$muted = [Drawing.Color]::FromArgb(185, 166, 211)
$green = [Drawing.Color]::FromArgb(74, 225, 143)
$yellow = [Drawing.Color]::FromArgb(255, 197, 75)
$form = New-Object Windows.Forms.Form
$form.Text = 'Xboxx · VIctory Launcher'
$form.StartPosition = 'CenterScreen'
$form.ClientSize = New-Object Drawing.Size(1040, 660)
$form.MinimumSize = New-Object Drawing.Size(900, 600)
$form.BackColor = $bg
$form.Font = New-Object Drawing.Font('Segoe UI', 10)
$form.AutoScaleMode = 'Dpi'
$banner = New-Object Windows.Forms.Panel
$banner.Location = New-Object Drawing.Point(0, 0)
$banner.Size = New-Object Drawing.Size(1040, 165)
$banner.Anchor = 'Top, Left, Right'
$banner.Add_Paint({
    param($sender, $eventArgs)
    $bounds = New-Object Drawing.Rectangle(0, 0, $sender.Width, $sender.Height)
    $brush = New-Object Drawing.Drawing2D.LinearGradientBrush($bounds, [Drawing.Color]::FromArgb(12, 7, 39), [Drawing.Color]::FromArgb(112, 18, 104), 0)
    $eventArgs.Graphics.FillRectangle($brush, $bounds)
    $brush.Dispose()
    $eventArgs.Graphics.DrawLine((New-Object Drawing.Pen($pink, 2)), 0, 163, $sender.Width, 163)
})
$form.Controls.Add($banner)
$brand = New-Object Windows.Forms.Label
$brand.Text = 'XBOXX'
$brand.Location = New-Object Drawing.Point(30, 18)
$brand.Size = New-Object Drawing.Size(480, 70)
$brand.Font = New-Object Drawing.Font('Segoe UI Black', 44, [Drawing.FontStyle]::Bold)
$brand.ForeColor = $pink
$brand.BackColor = [Drawing.Color]::Transparent
$banner.Controls.Add($brand)
$tagline = New-Object Windows.Forms.Label
$tagline.Text = 'COMPILEZ. EXPLOREZ. PROGRESSEZ.'
$tagline.Location = New-Object Drawing.Point(38, 96)
$tagline.Size = New-Object Drawing.Size(500, 28)
$tagline.Font = New-Object Drawing.Font('Segoe UI', 12, [Drawing.FontStyle]::Bold)
$tagline.ForeColor = $cyan
$tagline.BackColor = [Drawing.Color]::Transparent
$banner.Controls.Add($tagline)
$edition = New-Object Windows.Forms.Label
$edition.Text = 'VICTORY  ·  NVIDIA RTX 5060' + [Environment]::NewLine + 'WINDOWS 10 / 11  ·  DIRECT3D 12'
$edition.Location = New-Object Drawing.Point(650, 42)
$edition.Size = New-Object Drawing.Size(350, 60)
$edition.TextAlign = [Drawing.ContentAlignment]::MiddleRight
$edition.Font = New-Object Drawing.Font('Segoe UI Semibold', 12, [Drawing.FontStyle]::Bold)
$edition.ForeColor = $white
$edition.BackColor = [Drawing.Color]::Transparent
$banner.Controls.Add($edition)
$left = New-Object Windows.Forms.Panel
$left.Location = New-Object Drawing.Point(18, 184)
$left.Size = New-Object Drawing.Size(315, 390)
$left.BackColor = $panel
$left.BorderStyle = 'FixedSingle'
$form.Controls.Add($left)
$right = New-Object Windows.Forms.Panel
$right.Location = New-Object Drawing.Point(350, 184)
$right.Size = New-Object Drawing.Size(672, 390)
$right.BackColor = $panel
$right.BorderStyle = 'FixedSingle'
$right.Anchor = 'Top, Left, Right'
$form.Controls.Add($right)
$gpu = 'Carte graphique non détectée'
$cpu = 'Processeur non détecté'
$ram = 'RAM non détectée'
try {
    $video = Get-CimInstance Win32_VideoController -ErrorAction Stop | Select-Object -First 1
    if ($video) { $gpu = $video.Name }
    $processor = Get-CimInstance Win32_Processor -ErrorAction Stop | Select-Object -First 1
    if ($processor) { $cpu = $processor.Name.Trim() }
    $computer = Get-CimInstance Win32_ComputerSystem -ErrorAction Stop
    if ($computer) { $ram = '{0:N0} Go de RAM' -f ($computer.TotalPhysicalMemory / 1GB) }
} catch {}
$gpuLabel = New-Object Windows.Forms.Label
$gpuLabel.Text = '01  ·  TON PC' + [Environment]::NewLine + [Environment]::NewLine + $gpu + [Environment]::NewLine + $cpu + [Environment]::NewLine + $ram
$gpuLabel.Location = New-Object Drawing.Point(18, 20)
$gpuLabel.Size = New-Object Drawing.Size(278, 150)
$gpuLabel.ForeColor = $white
$gpuLabel.Font = New-Object Drawing.Font('Segoe UI', 10)
$left.Controls.Add($gpuLabel)
$profileLabel = New-Object Windows.Forms.Label
$profileLabel.Text = 'PROFIL DE LANCEMENT'
$profileLabel.Location = New-Object Drawing.Point(18, 195)
$profileLabel.Size = New-Object Drawing.Size(280, 28)
$profileLabel.ForeColor = $pink
$profileLabel.Font = New-Object Drawing.Font('Segoe UI', 11, [Drawing.FontStyle]::Bold)
$left.Controls.Add($profileLabel)
$profileInfo = New-Object Windows.Forms.Label
$profileInfo.Text = 'Normal : optimisations expérimentales activées.' + [Environment]::NewLine + [Environment]::NewLine + 'Sécurisé : désactive les optimisations expérimentales en cas de problème.'
$profileInfo.Location = New-Object Drawing.Point(18, 232)
$profileInfo.Size = New-Object Drawing.Size(278, 105)
$profileInfo.ForeColor = $muted
$profileInfo.Font = New-Object Drawing.Font('Segoe UI', 9)
$left.Controls.Add($profileInfo)
$rightTitle = New-Object Windows.Forms.Label
$rightTitle.Text = '02  ·  CENTRE DE LANCEMENT'
$rightTitle.Location = New-Object Drawing.Point(22, 20)
$rightTitle.Size = New-Object Drawing.Size(600, 32)
$rightTitle.ForeColor = $cyan
$rightTitle.Font = New-Object Drawing.Font('Segoe UI', 13, [Drawing.FontStyle]::Bold)
$right.Controls.Add($rightTitle)
$description = New-Object Windows.Forms.Label
$description.Text = 'Prépare ton environnement, sélectionne ton exécutable et choisis ton profil.'
$description.Location = New-Object Drawing.Point(22, 70)
$description.Size = New-Object Drawing.Size(610, 42)
$description.ForeColor = $white
$description.Font = New-Object Drawing.Font('Segoe UI', 11)
$right.Controls.Add($description)
$continueButton = New-Object Windows.Forms.Button
$continueButton.Text = '▶   SÉLECTIONNER UN JEU'
$continueButton.Location = New-Object Drawing.Point(22, 145)
$continueButton.Size = New-Object Drawing.Size(300, 54)
$continueButton.FlatStyle = 'Flat'
$continueButton.FlatAppearance.BorderColor = $pink
$continueButton.FlatAppearance.BorderSize = 1
$continueButton.BackColor = [Drawing.Color]::FromArgb(91, 20, 128)
$continueButton.ForeColor = $white
$continueButton.Font = New-Object Drawing.Font('Segoe UI Semibold', 11, [Drawing.FontStyle]::Bold)
$continueButton.Cursor = [Windows.Forms.Cursors]::Hand
$right.Controls.Add($continueButton)
$state = New-Object Windows.Forms.Label
$state.Text = '●  Prêt · aucun jeu sélectionné'
$state.Location = New-Object Drawing.Point(22, 230)
$state.Size = New-Object Drawing.Size(610, 30)
$state.ForeColor = $green
$state.Font = New-Object Drawing.Font('Segoe UI', 10, [Drawing.FontStyle]::Bold)
$right.Controls.Add($state)
$hint = New-Object Windows.Forms.Label
$hint.Text = 'Les fichiers du jeu restent dans leur dossier initial.' + [Environment]::NewLine + 'Les performances RTX 5060 ne sont pas présumées : les mesures se font sur le PC réel.'
$hint.Location = New-Object Drawing.Point(22, 285)
$hint.Size = New-Object Drawing.Size(610, 55)
$hint.ForeColor = $yellow
$hint.Font = New-Object Drawing.Font('Segoe UI', 9)
$right.Controls.Add($hint)
$footer = New-Object Windows.Forms.Label
$footer.Text = 'XBOXX LAUNCHER     ·     SESSION LOCALE     ·     DIAGNOSTICS GPU'
$footer.Location = New-Object Drawing.Point(18, 600)
$footer.Size = New-Object Drawing.Size(1000, 28)
$footer.ForeColor = $muted
$footer.Font = New-Object Drawing.Font('Segoe UI', 9, [Drawing.FontStyle]::Bold)
$footer.Anchor = 'Bottom, Left, Right'
$form.Controls.Add($footer)
$script:Continue = $false
$continueButton.Add_Click({
    $script:Continue = $true
    $form.Close()
})
[void]$form.ShowDialog()
if (-not $script:Continue) { exit 0 }
try {
    if (-not (Test-Path $playScript)) { throw "Lanceur absent : $playScript" }
    if (-not (Test-Path $exampleConfig)) { throw "Configuration modèle absente : $exampleConfig" }
    if (-not (Test-Path $victory)) { throw 'VIctory.exe est introuvable. Extrais le paquet Windows complet.' }
    if (-not (Test-Path $config)) { Copy-Item -LiteralPath $exampleConfig -Destination $config }
    $picker = New-Object Windows.Forms.OpenFileDialog
    $picker.Title = 'Sélectionne le fichier exécutable de ton jeu'
    $picker.Filter = 'Exécutable Windows (*.exe)|*.exe|Tous les fichiers (*.*)|*.*'
    $picker.CheckFileExists = $true
    $picker.Multiselect = $false
    $picker.InitialDirectory = [Environment]::GetFolderPath('UserProfile')
    if ($picker.ShowDialog() -ne [Windows.Forms.DialogResult]::OK) { exit 0 }
    $gameExe = (Resolve-Path -LiteralPath $picker.FileName).Path
    if ([IO.Path]::GetExtension($gameExe) -ine '.exe') { throw 'Le fichier sélectionné doit être un exécutable .exe.' }
    if ($gameExe.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) { throw 'Garde les fichiers du jeu en dehors du dossier VIctory et sélectionne le fichier EXE depuis son dossier initial.' }
    $choice = [Windows.Forms.MessageBox]::Show(
        ("Jeu sélectionné :" + [Environment]::NewLine + $gameExe + [Environment]::NewLine + [Environment]::NewLine + "Oui : profil normal" + [Environment]::NewLine + "Non : profil sécurisé" + [Environment]::NewLine + "Annuler : quitter"),
        'VIctory · profil de lancement',
        [Windows.Forms.MessageBoxButtons]::YesNoCancel,
        [Windows.Forms.MessageBoxIcon]::Question
    )
    if ($choice -eq [Windows.Forms.DialogResult]::Cancel) { exit 0 }
    $safe = $choice -eq [Windows.Forms.DialogResult]::No
    New-Item -ItemType Directory -Force -Path $logDir | Out-Null
    Start-Transcript -LiteralPath $logPath -Force | Out-Null
    Write-Host '=== XBOXX / VIctory launcher ==='
    Write-Host "Date : $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')"
    Write-Host "Windows : $([Environment]::OSVersion.VersionString)"
    Write-Host "CPU : $cpu"
    Write-Host "RAM : $ram"
    Write-Host "GPU : $gpu"
    Write-Host "Jeu : $gameExe"
    Write-Host "Profil : $(if ($safe) { 'sécurisé' } else { 'normal' })"
    $env:VICTORY_GAME_DIR = Split-Path -Parent $gameExe
    Write-Host ''
    Write-Host 'Vérification de la configuration VIctory...'
    & $victory config
    if ($LASTEXITCODE -ne 0) { throw "La vérification de configuration a échoué (code $LASTEXITCODE)." }
    Write-Host ''
    Write-Host 'Démarrage du jeu...'
    if ($safe) { & $playScript -Exe $gameExe -Build release -Safe }
    else { & $playScript -Exe $gameExe -Build release }
    $gameExit = $LASTEXITCODE
    Write-Host "VIctory s'est terminé avec le code $gameExit."
    Stop-Transcript | Out-Null
    [Windows.Forms.MessageBox]::Show(("Session terminée (code $gameExit)." + [Environment]::NewLine + "Journal :" + [Environment]::NewLine + $logPath), 'VIctory · résultat') | Out-Null
    exit $gameExit
}
catch {
    $message = $_.Exception.Message
    try {
        if (-not (Test-Path $logDir)) { New-Item -ItemType Directory -Force -Path $logDir | Out-Null }
        $message | Add-Content -LiteralPath $logPath -Encoding UTF8
    } catch {}
    [Windows.Forms.MessageBox]::Show($message, 'VIctory · erreur', [Windows.Forms.MessageBoxButtons]::OK, [Windows.Forms.MessageBoxIcon]::Error) | Out-Null
    exit 1
}
