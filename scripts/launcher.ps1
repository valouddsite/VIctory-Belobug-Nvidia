$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()
$script:Root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$script:Play=Join-Path $PSScriptRoot 'play.ps1'
$script:Example=Join-Path $script:Root 'victory.example.toml'
$script:Config=Join-Path $script:Root 'victory.toml'
$script:Victory=Join-Path $script:Root 'victory.exe'
if( -not (Test-Path $script:Victory)){$script:Victory=Join-Path $script:Root 'target\release\victory.exe'}
$script:Game=$null;$script:Process=$null;$script:LogDir=Join-Path $script:Root 'logs'
$bg=[Drawing.Color]::FromArgb(10,7,24);$panel=[Drawing.Color]::FromArgb(24,15,45)
$panel2=[Drawing.Color]::FromArgb(40,20,66);$pink=[Drawing.Color]::FromArgb(255,45,205)
$cyan=[Drawing.Color]::FromArgb(76,207,255);$white=[Drawing.Color]::FromArgb(246,239,255)
$muted=[Drawing.Color]::FromArgb(185,166,211);$green=[Drawing.Color]::FromArgb(74,225,143)
$yellow=[Drawing.Color]::FromArgb(255,197,75)
function L($t,$x,$y,$w,$h,$size=10,$color=$white,$bold=$false){
 $o=New-Object Windows.Forms.Label;$o.Text=$t;$o.Location=New-Object Drawing.Point($x,$y);$o.Size=New-Object Drawing.Size($w,$h)
 $o.ForeColor=$color;$o.BackColor=[Drawing.Color]::Transparent;$style=if($bold){[Drawing.FontStyle]::Bold}else{[Drawing.FontStyle]::Regular}
 $o.Font=New-Object Drawing.Font('Segoe UI',$size,$style);$o.AutoEllipsis=$true;return $o
}
function P($x,$y,$w,$h){
 $o=New-Object Windows.Forms.Panel;$o.Location=New-Object Drawing.Point($x,$y);$o.Size=New-Object Drawing.Size($w,$h)
 $o.BackColor=$panel;$o.BorderStyle='FixedSingle';return $o
}
function B($t,$x,$y,$w,$h,$primary=$false){
 $o=New-Object Windows.Forms.Button;$o.Text=$t;$o.Location=New-Object Drawing.Point($x,$y);$o.Size=New-Object Drawing.Size($w,$h)
 $o.FlatStyle='Flat';$o.FlatAppearance.BorderSize=1;$o.FlatAppearance.BorderColor=if($primary){$pink}else{[Drawing.Color]::FromArgb(103,42,151)}
 $o.BackColor=if($primary){[Drawing.Color]::FromArgb(91,20,128)}else{$panel2};$o.ForeColor=$white
 $o.Font=New-Object Drawing.Font('Segoe UI Semibold',10,[Drawing.FontStyle]::Bold);$o.Cursor='Hand';return $o
}
$form=New-Object Windows.Forms.Form;$form.Text='Xboxx · VIctory Launcher';$form.StartPosition='CenterScreen'
$form.ClientSize=New-Object Drawing.Size(1080,700);$form.MinimumSize=New-Object Drawing.Size(960,650)
$form.BackColor=$bg;$form.Font=New-Object Drawing.Font('Segoe UI',10);$form.AutoScaleMode='Dpi'
$head=New-Object Windows.Forms.Panel;$head.Location=New-Object Drawing.Point(0,0);$head.Size=New-Object Drawing.Size(1080,165);$head.Anchor='Top,Left,Right'
$head.Add_Paint({param($s,$e)
 $r=New-Object Drawing.Rectangle(0,0,$s.Width,$s.Height)
 $g=New-Object Drawing.Drawing2D.LinearGradientBrush($r,[Drawing.Color]::FromArgb(12,7,39),[Drawing.Color]::FromArgb(112,18,104),0)
 $e.Graphics.FillRectangle($g,$r);$g.Dispose();$e.Graphics.SmoothingMode='AntiAlias'
 $hs=@(45,76,58,112,83,133,67,98,53,120,75,105,60,90,48,116,72,130);$x=0
 foreach($h in $hs){$e.Graphics.FillRectangle((New-Object Drawing.SolidBrush([Drawing.Color]::FromArgb(110,31,34,100))),$x,(160-$h),26,$h);$x+=43}
 $e.Graphics.DrawLine((New-Object Drawing.Pen($pink,2)),0,163,$s.Width,163)
})
$form.Controls.Add($head)
$logo=L 'XBOXX' 28 16 450 78 46 $pink $true;$logo.Font=New-Object Drawing.Font('Segoe UI Black',46,[Drawing.FontStyle]::Bold);$head.Controls.Add($logo)
$head.Controls.Add((L 'COMPILEZ. EXPLOREZ. PROGRESSEZ.' 37 97 520 30 12 $cyan $true))
$head.Controls.Add((L 'VICTORY  ·  NVIDIA RTX 5060' 690 35 350 30 15 $white $true))
$head.Controls.Add((L 'WINDOWS 10 / 11  ·  DIRECT3D 12' 690 69 350 25 9 $muted $true))
$head.Controls.Add((L 'BUILD EXPÉRIMENTAL  ·  DIAGNOSTICS GPU' 610 119 430 24 9 $yellow $true))
$left=P 18 183 330 455;$left.Anchor='Top,Bottom,Left';$form.Controls.Add($left)
$right=P 365 183 697 455;$right.Anchor='Top,Bottom,Left,Right';$form.Controls.Add($right)
$left.Controls.Add((L '01  ·  TON PC' 18 16 280 28 13 $cyan $true))
$gpu='Carte graphique non détectée';$cpu='Processeur non détecté';$ram='RAM non détectée'
try{$v=Get-CimInstance Win32_VideoController|Select-Object -First 1;if($v){$gpu=$v.Name}}catch{}
try{$v=Get-CimInstance Win32_Processor|Select-Object -First 1;if($v){$cpu=$v.Name.Trim()};$m=Get-CimInstance Win32_ComputerSystem;$ram='{0:N0} Go de RAM' -f ($m.TotalPhysicalMemory/1GB)}catch{}
$left.Controls.Add((L $gpu 18 63 292 42 11 $white $true));$left.Controls.Add((L $cpu 18 112 292 38 9 $muted));$left.Controls.Add((L $ram 18 153 292 25 9 $muted))
$left.Controls.Add((L 'PROFIL DE LANCEMENT' 18 211 290 25 11 $pink $true))
$normal=New-Object Windows.Forms.RadioButton;$normal.Text='Normal · optimisations activées';$normal.Location=New-Object Drawing.Point(20,250);$normal.Size=New-Object Drawing.Size(290,28);$normal.Checked=$true;$normal.ForeColor=$white;$normal.BackColor=[Drawing.Color]::Transparent;$left.Controls.Add($normal)
$safe=New-Object Windows.Forms.RadioButton;$safe.Text='Sécurisé · optimisations expérimentales coupées';$safe.Location=New-Object Drawing.Point(20,286);$safe.Size=New-Object Drawing.Size(292,42);$safe.ForeColor=$white;$safe.BackColor=[Drawing.Color]::Transparent;$left.Controls.Add($safe)
$left.Controls.Add((L 'Les fichiers du jeu restent dans leur dossier d’origine. Commence par le profil sécurisé en cas de problème.' 18 350 292 68 9 $muted))
$right.Controls.Add((L '02  ·  LANCEMENT DU JEU' 22 16 450 28 13 $cyan $true))
$right.Controls.Add((L 'Sélectionne le fichier exécutable (.exe)' 22 62 620 25 11 $white $true))
$path=New-Object Windows.Forms.TextBox;$path.Location=New-Object Drawing.Point(22,96);$path.Size=New-Object Drawing.Size(485,34);$path.ReadOnly=$true
$path.BackColor=[Drawing.Color]::FromArgb(12,8,28);$path.ForeColor=$muted;$right.Controls.Add($path)
$browse=B 'PARCOURIR…' 520 94 150 38;$right.Controls.Add($browse)
$picker=New-Object Windows.Forms.OpenFileDialog;$picker.Title='Sélectionne le fichier exécutable de ton jeu';$picker.Filter='Exécutable Windows (*.exe)|*.exe';$picker.CheckFileExists=$true
$browse.Add_Click({
    $dialogResult = $picker.ShowDialog($form)
    if ($dialogResult -eq [Windows.Forms.DialogResult]::OK) {
        $candidate = (Resolve-Path -LiteralPath $picker.FileName).Path
        if ($candidate.StartsWith($script:Root, [StringComparison]::OrdinalIgnoreCase)) {
            [Windows.Forms.MessageBox]::Show('Choisis le jeu depuis son dossier d’origine, en dehors du dossier VIctory.', 'Fichier non autorisé') | Out-Null
            return
        }
        $script:Game = $candidate
        $path.Text = $candidate
        $status.Text = 'Exécutable sélectionné · prêt à vérifier'
        $status.ForeColor = $green
        $launch.Enabled = $true
    }
})
$right.Controls.Add((L 'La configuration est vérifiée avant chaque démarrage.' 22 148 620 25 9 $muted))
$launch=B '▶   LANCER VICTORY' 22 190 310 50 $true;$launch.Enabled=$false;$right.Controls.Add($launch)
$config=B 'VÉRIFIER LA CONFIGURATION' 350 190 320 50;$right.Controls.Add($config)
$right.Controls.Add((L 'ÉTAT DE LA SESSION' 22 270 300 24 10 $pink $true))
$status=L 'En attente de sélection du jeu.' 22 299 640 30 10 $muted $true;$right.Controls.Add($status)
$right.Controls.Add((L 'JOURNAUX ET DIAGNOSTICS' 22 350 330 24 10 $pink $true))
$log=L 'Aucun lancement effectué.' 22 379 640 25 9 $muted;$right.Controls.Add($log)
$logs=B 'OUVRIR LE DOSSIER DES JOURNAUX' 22 412 310 30;$logs.Enabled=$false;$right.Controls.Add($logs)
$right.Controls.Add((L 'Aucune performance RTX 5060 n’est présumée : les mesures se font sur le PC réel.' 350 410 320 40 8 $yellow))
$foot=P 18 650 1044 38;$foot.Anchor='Bottom,Left,Right';$foot.BackColor=[Drawing.Color]::FromArgb(18,11,37)
$foot.Controls.Add((L '●  XBOXX LAUNCHER' 14 8 230 22 9 $green $true));$foot.Controls.Add((L 'SESSION LOCALE  ·  AUCUN FICHIER DE JEU MODIFIÉ' 260 8 550 22 8 $muted))
$quit=B 'QUITTER' 890 3 135 30;$foot.Controls.Add($quit);$form.Controls.Add($foot)
$timer=New-Object Windows.Forms.Timer;$timer.Interval=800
$timer.Add_Tick({if($null -ne $script:Process -and $script:Process.HasExited){
 $code=$script:Process.ExitCode;$script:Process.Dispose();$script:Process=$null;$timer.Stop()
 if($code-eq 0){$status.Text='Session terminée correctement.';$status.ForeColor=$green}else{$status.Text="VIctory s’est terminé avec le code $code.";$status.ForeColor=$yellow}
 $launch.Enabled=$true;$browse.Enabled=$true;$config.Enabled=$true
}})
$config.Add_Click({if( -not (Test-Path $script:Victory)){[Windows.Forms.MessageBox]::Show('VIctory.exe est introuvable. Extrais le paquet Windows complet.','Binaire manquant')|Out-Null;return}
 try{$out=& $script:Victory config 2>&1;if($LASTEXITCODE-ne 0){throw($out-join [Environment]::NewLine)}
 [Windows.Forms.MessageBox]::Show(($out-join [Environment]::NewLine),'Configuration valide')|Out-Null;$status.Text='Configuration vérifiée.';$status.ForeColor=$green
 }catch{[Windows.Forms.MessageBox]::Show($_.Exception.Message,'Erreur de configuration')|Out-Null}
})
$launch.Add_Click({if( -not $script:Game -or  -not (Test-Path -LiteralPath $script:Game)){[Windows.Forms.MessageBox]::Show('Sélectionne un exécutable valide.','Jeu manquant')|Out-Null;return}
 if( -not (Test-Path $script:Victory) -or  -not (Test-Path $script:Play) -or  -not (Test-Path $script:Example)){[Windows.Forms.MessageBox]::Show('Installation incomplète : vérifie victory.exe, play.ps1 et victory.example.toml.','Erreur')|Out-Null;return}
 try{if( -not (Test-Path $script:Config)){Copy-Item $script:Example $script:Config};New-Item -ItemType Directory -Force -Path $script:LogDir|Out-Null
 $stamp=Get-Date -Format 'yyyyMMdd-HHmmss';$logFile=Join-Path $script:LogDir "launcher-$stamp.log";$metaFile=Join-Path $script:LogDir "launcher-$stamp-info.log";$errFile=Join-Path $script:LogDir "launcher-$stamp-error.log"
 @("Date : $(Get-Date)","GPU : $gpu","CPU : $cpu","RAM : $ram","Jeu : $script:Game","Profil : $(if($safe.Checked){'sécurisé'}else{'normal'})",'')|Set-Content -LiteralPath $metaFile -Encoding UTF8
 $out=& $script:Victory config 2>&1;$code=$LASTEXITCODE;$out|Out-File -LiteralPath $logFile -Append -Encoding UTF8;if($code-ne 0){throw "La vérification de configuration a échoué (code $code)."}
 $env:VICTORY_GAME_DIR=Split-Path -Parent $script:Game
 $arg='-NoLogo -NoProfile -ExecutionPolicy Bypass -File "{0}" -Exe "{1}" -Build release{2}' -f $script:Play,$script:Game,$(if($safe.Checked){' -Safe'}else{''})
 $ps=Join-Path $PSHOME 'powershell.exe';if( -not (Test-Path $ps)){$ps='powershell.exe'}
 $script:Process=Start-Process -FilePath $ps -ArgumentList $arg -WorkingDirectory $script:Root -PassThru -RedirectStandardOutput $logFile -RedirectStandardError $errFile
 $status.Text='VIctory est en cours d’exécution…';$status.ForeColor=$cyan;$log.Text="Journal : $logFile";$launch.Enabled=$false;$browse.Enabled=$false;$config.Enabled=$false;$logs.Enabled=$true;$timer.Start()
 }catch{$status.Text='Impossible de démarrer VIctory.';$status.ForeColor=$yellow;[Windows.Forms.MessageBox]::Show($_.Exception.Message,'Erreur de lancement')|Out-Null}
})
$logs.Add_Click({if(Test-Path $script:LogDir){Start-Process explorer.exe -ArgumentList ('"{0}"' -f $script:LogDir)}})
$quit.Add_Click({$form.Close()})
$form.Add_FormClosing({if($null -ne $script:Process -and  -not $script:Process.HasExited){
 $answer=[Windows.Forms.MessageBox]::Show('Le jeu est toujours en cours. Fermer le lanceur ne fermera pas le jeu. Continuer ?','Session active','YesNo','Warning')
 if($answer -ne [Windows.Forms.DialogResult]::Yes){$_.Cancel=$true}
}})
$form.Add_FormClosed({$timer.Stop();if($null -ne $script:Process){$script:Process.Dispose()}})
if( -not (Test-Path $script:Victory)){$status.Text='VIctory.exe introuvable · vérifie le paquet Windows.';$status.ForeColor=$yellow}
[void]$form.ShowDialog()
