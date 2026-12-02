using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Text;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace VIctory.Launcher;

internal static class Program
{
    [STAThread]
    private static void Main()
    {
        ApplicationConfiguration.Initialize();
        Application.Run(new LauncherForm());
    }
}

internal sealed class LauncherForm : Form
{
    private readonly Label status = new();
    private readonly Label selectedGame = new();
    private readonly Button chooseButton = new();
    private readonly Button launchButton = new();
    private readonly ComboBox profile = new();
    private string? gamePath;
    private readonly string root = AppContext.BaseDirectory;
    private readonly Color background = Color.FromArgb(10, 7, 24);
    private readonly Color panel = Color.FromArgb(24, 15, 45);
    private readonly Color pink = Color.FromArgb(255, 45, 205);
    private readonly Color cyan = Color.FromArgb(76, 207, 255);
    private readonly Color white = Color.FromArgb(246, 239, 255);
    private readonly Color muted = Color.FromArgb(185, 166, 211);

    public LauncherForm()
    {
        Text = "Xboxx · VIctory Launcher";
        StartPosition = FormStartPosition.CenterScreen;
        ClientSize = new Size(1000, 620);
        MinimumSize = new Size(850, 560);
        BackColor = background;
        ForeColor = white;
        Font = new Font("Segoe UI", 10);
        FormBorderStyle = FormBorderStyle.FixedSingle;
        MaximizeBox = false;

        var banner = new Panel { Dock = DockStyle.Top, Height = 150 };
        banner.Paint += (_, e) =>
        {
            using var brush = new System.Drawing.Drawing2D.LinearGradientBrush(
                banner.ClientRectangle, Color.FromArgb(12, 7, 39),
                Color.FromArgb(112, 18, 104), System.Drawing.Drawing2D.LinearGradientMode.Horizontal);
            e.Graphics.FillRectangle(brush, banner.ClientRectangle);
            using var pen = new Pen(pink, 2);
            e.Graphics.DrawLine(pen, 0, banner.Height - 2, banner.Width, banner.Height - 2);
        };
        Controls.Add(banner);

        var logo = new Label
        {
            Text = "XBOXX", ForeColor = pink, BackColor = Color.Transparent,
            Font = new Font("Segoe UI Black", 42, FontStyle.Bold),
            Location = new Point(28, 12), AutoSize = true
        };
        banner.Controls.Add(logo);
        var tagline = new Label
        {
            Text = "COMPILEZ. EXPLOREZ. PROGRESSEZ.",
            ForeColor = cyan, BackColor = Color.Transparent,
            Font = new Font("Segoe UI", 11, FontStyle.Bold),
            Location = new Point(36, 92), AutoSize = true
        };
        banner.Controls.Add(tagline);
        var edition = new Label
        {
            Text = "VICTORY  ·  WINDOWS x64\r\nDIRECT3D 12  ·  BUILD EXPÉRIMENTAL",
            ForeColor = white, BackColor = Color.Transparent,
            TextAlign = ContentAlignment.MiddleRight,
            Font = new Font("Segoe UI Semibold", 11, FontStyle.Bold),
            Location = new Point(570, 40), Size = new Size(390, 58)
        };
        banner.Controls.Add(edition);

        var left = MakePanel(new Rectangle(18, 170, 300, 360));
        Controls.Add(left);
        var right = MakePanel(new Rectangle(335, 170, 647, 360));
        Controls.Add(right);

        AddLabel(left, "01  ·  TON PC", 18, 18, 260, 28, pink, 12, true);
        AddLabel(left, Environment.OSVersion.VersionString, 18, 62, 260, 54, white, 10, false);
        AddLabel(left, "Lanceur Windows natif\r\nAucun script PowerShell requis\r\nAucun fichier du jeu modifié",
            18, 145, 260, 110, muted, 10, false);

        AddLabel(right, "02  ·  CENTRE DE LANCEMENT", 22, 20, 580, 32, cyan, 13, true);
        AddLabel(right, "Sélectionne le fichier exécutable de ton jeu, puis choisis un profil.",
            22, 68, 590, 45, white, 10, false);

        chooseButton.Text = "▶   SÉLECTIONNER UN JEU";
        StyleButton(chooseButton, new Rectangle(22, 130, 280, 50));
        chooseButton.Click += ChooseGame;
        right.Controls.Add(chooseButton);

        selectedGame.Text = "Aucun jeu sélectionné";
        selectedGame.Location = new Point(22, 198);
        selectedGame.Size = new Size(590, 42);
        selectedGame.ForeColor = muted;
        selectedGame.AutoEllipsis = true;
        right.Controls.Add(selectedGame);

        var profileLabel = new Label
        {
            Text = "PROFIL", Location = new Point(22, 250), AutoSize = true,
            ForeColor = pink, Font = new Font("Segoe UI", 10, FontStyle.Bold)
        };
        right.Controls.Add(profileLabel);
        profile.DropDownStyle = ComboBoxStyle.DropDownList;
        profile.Items.AddRange(new object[] { "Normal", "Sécurisé" });
        profile.SelectedIndex = 0;
        profile.Location = new Point(105, 246);
        profile.Size = new Size(190, 32);
        profile.BackColor = Color.FromArgb(43, 26, 68);
        profile.ForeColor = white;
        right.Controls.Add(profile);

        launchButton.Text = "LANCER VICTORY";
        StyleButton(launchButton, new Rectangle(22, 300, 250, 46));
        launchButton.Enabled = false;
        launchButton.Click += async (_, _) => await LaunchGame();
        right.Controls.Add(launchButton);

        status.Text = "●  Prêt · en attente d'un jeu";
        status.Location = new Point(22, 565);
        status.Size = new Size(940, 28);
        status.ForeColor = Color.FromArgb(74, 225, 143);
        status.Font = new Font("Segoe UI", 10, FontStyle.Bold);
        Controls.Add(status);

        var footer = new Label
        {
            Text = "XBOXX LAUNCHER  ·  SESSION LOCALE  ·  DIAGNOSTICS",
            Location = new Point(18, 600), Size = new Size(940, 20),
            ForeColor = muted, Font = new Font("Segoe UI", 8, FontStyle.Bold)
        };
        Controls.Add(footer);
    }

    private Panel MakePanel(Rectangle bounds) => new()
    {
        Bounds = bounds, BackColor = panel, BorderStyle = BorderStyle.FixedSingle
    };

    private static void AddLabel(Control parent, string text, int x, int y, int w, int h,
        Color color, float size, bool bold)
    {
        parent.Controls.Add(new Label
        {
            Text = text, Location = new Point(x, y), Size = new Size(w, h),
            ForeColor = color, BackColor = Color.Transparent,
            Font = new Font("Segoe UI", size, bold ? FontStyle.Bold : FontStyle.Regular)
        });
    }

    private void StyleButton(Button button, Rectangle bounds)
    {
        button.Bounds = bounds;
        button.FlatStyle = FlatStyle.Flat;
        button.FlatAppearance.BorderColor = pink;
        button.FlatAppearance.BorderSize = 1;
        button.BackColor = Color.FromArgb(91, 20, 128);
        button.ForeColor = white;
        button.Font = new Font("Segoe UI Semibold", 10, FontStyle.Bold);
        button.Cursor = Cursors.Hand;
    }

    private void ChooseGame(object? sender, EventArgs e)
    {
        using var picker = new OpenFileDialog
        {
            Title = "Sélectionne l'exécutable de ton jeu",
            Filter = "Exécutable Windows (*.exe)|*.exe",
            CheckFileExists = true,
            Multiselect = false
        };
        if (picker.ShowDialog(this) != DialogResult.OK) return;
        var fullPath = Path.GetFullPath(picker.FileName);
        if (fullPath.StartsWith(root, StringComparison.OrdinalIgnoreCase))
        {
            MessageBox.Show(this, "Sélectionne le fichier EXE depuis le dossier d'origine du jeu, en dehors du dossier VIctory.",
                "Xboxx · sélection du jeu", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }
        gamePath = fullPath;
        selectedGame.Text = fullPath;
        launchButton.Enabled = true;
        status.Text = "●  Jeu sélectionné · prêt à lancer";
    }

    private async Task LaunchGame()
    {
        if (string.IsNullOrWhiteSpace(gamePath)) return;
        var victory = Path.Combine(root, "victory.exe");
        var template = Path.Combine(root, "victory.example.toml");
        var config = Path.Combine(root, "victory.toml");
        if (!File.Exists(victory))
        {
            MessageBox.Show(this, "victory.exe est introuvable. Extrais le package Windows complet.",
                "Xboxx · fichier manquant", MessageBoxButtons.OK, MessageBoxIcon.Error);
            return;
        }
        if (!File.Exists(config) && File.Exists(template)) File.Copy(template, config);
        var safe = profile.SelectedIndex == 1;
        var logDir = Path.Combine(root, "logs");
        Directory.CreateDirectory(logDir);
        var logPath = Path.Combine(logDir, $"launcher-{DateTime.Now:yyyyMMdd-HHmmss}.log");
        var start = new ProcessStartInfo(victory)
        {
            WorkingDirectory = root,
            UseShellExecute = false,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            CreateNoWindow = true
        };
        start.ArgumentList.Add("run");
        start.ArgumentList.Add(gamePath);
        start.ArgumentList.Add("--execute");
        start.Environment["VICTORY_GAME_DIR"] = Path.GetDirectoryName(gamePath)!;
        var settings = new Dictionary<string, string>
        {
            ["VICTORY_TEXTURE_NO_WAIT"]="1", ["VICTORY_RELAY"]="2", ["VICTORY_WIDE_BACK"]="1",
            ["VICTORY_CARD_REHASH_RUNS"]="1", ["VICTORY_JOIN_COPIES"]="1",
            ["VICTORY_INDIRECT_WINDOW"]="1", ["VICTORY_RELAY_COPY"]="1",
            ["VICTORY_CARD_STEPS"]="2", ["VICTORY_INDIRECT_BATCH"]="2",
            ["VICTORY_MAP_THREADS"]="1", ["VICTORY_TITLE_PRIORITIES"]="0",
            ["VICTORY_CARD_AWAKE"]="1", ["VICTORY_SHOW_AFTER"]="1", ["VICTORY_AMBIENT"]="0.8"
        };
        if (safe)
        {
            settings["VICTORY_UNDER_WIDE"] = "0";
            settings["VICTORY_LAND_ECHO"] = "0";
        }
        else
        {
            settings["VICTORY_THIN"] = "1";
            settings["VICTORY_JOIN_PARTS"] = "8";
            settings["VICTORY_UPLOAD_AHEAD"] = "1";
        }
        foreach (var item in settings) start.Environment[item.Key] = item.Value;

        chooseButton.Enabled = false;
        launchButton.Enabled = false;
        profile.Enabled = false;
        status.Text = "●  VIctory est en cours…";
        try
        {
            using var process = new Process { StartInfo = start };
            var output = new StringBuilder();
            process.OutputDataReceived += (_, a) => { if (a.Data is not null) lock (output) output.AppendLine(a.Data); };
            process.ErrorDataReceived += (_, a) => { if (a.Data is not null) lock (output) output.AppendLine(a.Data); };
            if (!process.Start()) throw new InvalidOperationException("Impossible de démarrer victory.exe.");
            process.BeginOutputReadLine();
            process.BeginErrorReadLine();
            await process.WaitForExitAsync();
            await File.WriteAllTextAsync(logPath, output.ToString(), Encoding.UTF8);
            status.Text = $"●  Session terminée · code {process.ExitCode} · journal enregistré";
            MessageBox.Show(this, $"Code de sortie : {process.ExitCode}\r\nJournal :\r\n{logPath}",
                "Xboxx · résultat", MessageBoxButtons.OK,
                process.ExitCode == 0 ? MessageBoxIcon.Information : MessageBoxIcon.Warning);
        }
        catch (Exception ex)
        {
            status.Text = "●  Erreur de lancement";
            MessageBox.Show(this, ex.Message, "Xboxx · erreur", MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
        finally
        {
            chooseButton.Enabled = true;
            launchButton.Enabled = gamePath is not null;
            profile.Enabled = true;
        }
    }
}
