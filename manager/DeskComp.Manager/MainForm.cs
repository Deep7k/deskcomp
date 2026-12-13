using System.ComponentModel;
using System.Security;

namespace DeskComp.Manager;

/// <summary>The only window. Every change is saved and applied shortly after it is made.</summary>
sealed class MainForm : Form
{
    private readonly ConfigStore _store;
    private readonly List<Pack> _packs;

    private readonly ListBox _list = new() { Width = 160, IntegralHeight = false, Dock = DockStyle.Fill };
    private readonly Button _add = new() { Text = "&Add", AutoSize = true };
    private readonly Button _remove = new() { Text = "&Remove", AutoSize = true };

    private readonly GroupBox _petGroup;
    private readonly TextBox _name = new() { Width = 240, MaxLength = 40 };
    private readonly ComboBox _pack = DropDown();
    private readonly ComboBox _monitor = DropDown();
    private readonly Slider _size = new("Size", (int)(Pet.Smallest * 100), (int)(Pet.Largest * 100));
    private readonly Slider _speed = new("Speed", (int)(Pet.Smallest * 100), (int)(Pet.Largest * 100));
    private readonly ComboBox _personality = DropDown();
    private readonly Label _about = new() { AutoSize = true, MaximumSize = new Size(250, 0) };
    private readonly CheckBox _chase = Tick("Chase the mouse pointer");

    private readonly CheckBox _startWithWindows = Tick("Start with Windows");
    private readonly CheckBox _hideOnFullscreen = Tick("Hide pets while an app is full screen");
    private readonly ComboBox _smoothness = DropDown();

    private readonly RemindersPage _reminders;
    private readonly TabControl _tabs = new();
    private readonly List<Control> _pages = [];

    private readonly Label _status = new() { AutoSize = true, Anchor = AnchorStyles.Left };
    private readonly Button _start = new() { Text = "&Start pets", AutoSize = true };

    // Saving waits for a pause, so dragging a slider does not write on every step.
    private readonly System.Windows.Forms.Timer _save = new() { Interval = 400 };
    private readonly System.Windows.Forms.Timer _recheck = new() { Interval = 800 };
    private bool _unsaved;
    /// <summary>Set while the controls are being filled, which is not the user changing them.</summary>
    private bool _filling;

    private Pet? Selected => _list.SelectedItem as Pet;

    public MainForm(ConfigStore store, List<Pack> packs)
    {
        _store = store;
        _packs = packs;

        SuspendLayout();
        AutoScaleDimensions = new SizeF(96, 96);
        AutoScaleMode = AutoScaleMode.Dpi;
        Text = "DeskComp";
        using (var icon = typeof(MainForm).Assembly.GetManifestResourceStream("deskcomp.ico")!)
        {
            Icon = new Icon(icon);
        }
        Font = SystemFonts.MessageBoxFont!;
        FormBorderStyle = FormBorderStyle.FixedSingle;
        MaximizeBox = false;
        StartPosition = FormStartPosition.CenterScreen;
        AutoSize = true;
        AutoSizeMode = AutoSizeMode.GrowAndShrink;
        Padding = new Padding(8);

        _petGroup = Group("Pet",
            ("Name", _name),
            ("Character", _pack),
            ("Size", _size),
            ("Monitor", _monitor),
            ("Personality", _personality),
            ("", _about),
            ("Speed", _speed),
            ("", _chase));
        var general = Group("General",
            ("", _startWithWindows),
            ("", _hideOnFullscreen));
        var performance = Group("Performance",
            ("Movement", _smoothness),
            ("", new Label { Text = "Smoother movement uses more CPU.", AutoSize = true }));

        var buttons = new FlowLayoutPanel { AutoSize = true, Margin = Padding.Empty };
        buttons.Controls.AddRange([_add, _remove]);
        var left = new TableLayoutPanel { AutoSize = true, Dock = DockStyle.Fill, ColumnCount = 1 };
        left.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        left.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        left.Controls.Add(_list, 0, 0);
        left.Controls.Add(buttons, 0, 1);

        var pets = new TableLayoutPanel { AutoSize = true, ColumnCount = 2 };
        pets.Controls.Add(left, 0, 0);
        pets.Controls.Add(_petGroup, 1, 0);
        var settings = new FlowLayoutPanel { AutoSize = true, FlowDirection = FlowDirection.TopDown, WrapContents = false };
        settings.Controls.AddRange([general, performance]);
        _reminders = new RemindersPage(store);
        AddTab("Pets", pets);
        AddTab("Reminders", _reminders);
        AddTab("Settings", settings);

        var bottom = new FlowLayoutPanel { AutoSize = true, WrapContents = false };
        bottom.Controls.AddRange([_start, _status]);

        var page = new TableLayoutPanel { AutoSize = true, ColumnCount = 1 };
        page.Controls.Add(_tabs, 0, 0);
        page.Controls.Add(bottom, 0, 1);
        Controls.Add(page);

        ResumeLayout(performLayout: true);

        FillGeneral();
        Connect();
        foreach (var pet in _store.Pets)
        {
            _list.Items.Add(pet);
        }
        if (_list.Items.Count > 0)
        {
            _list.SelectedIndex = 0;
        }
        ShowPet();
        _reminders.ListPets();
        ShowStatus();
    }

    private void AddTab(string title, Control content)
    {
        var tab = new TabPage(title) { UseVisualStyleBackColor = true };
        tab.Controls.Add(content);
        _tabs.TabPages.Add(tab);
        _pages.Add(content);
    }

    /// <summary>A tab control does not size itself: make it fit the largest page.</summary>
    protected override void OnLoad(EventArgs e)
    {
        base.OnLoad(e);
        var sizes = _pages.Select(content => content.PreferredSize).ToList();
        var frame = _tabs.Size - _tabs.DisplayRectangle.Size;
        _tabs.Size = new Size(sizes.Max(s => s.Width), sizes.Max(s => s.Height)) + frame;
        CenterToScreen();
    }

    /// <summary>Describe the chosen personality, and whether chasing applies to it.</summary>
    private void ShowPersonality()
    {
        var chosen = _personality.SelectedItem as Personality ?? Personality.All[0];
        _about.Text = chosen.About;
        _chase.Enabled = chosen.Chases;
    }

    private void FillGeneral()
    {
        _filling = true;
        _personality.Items.AddRange([.. Personality.All]);
        _smoothness.Items.AddRange([
            new Rate(15, "Battery saver (15 per second)"),
            new Rate(30, "Normal (30 per second)"),
            new Rate(60, "Smooth (60 per second)"),
        ]);
        // A rate typed into the file by hand is kept as its own choice.
        int fps = _store.MoveFps;
        if (!_smoothness.Items.Cast<Rate>().Any(rate => rate.Fps == fps))
        {
            _smoothness.Items.Add(new Rate(fps, $"Custom ({fps} per second)"));
        }
        _smoothness.SelectedItem = _smoothness.Items.Cast<Rate>().First(rate => rate.Fps == fps);

        _hideOnFullscreen.Checked = _store.HideOnFullscreen;
        _startWithWindows.Enabled = Engine.ExePath is not null;
        _startWithWindows.Checked = Engine.ExePath is { } exe && Startup.IsEnabled(exe);
        _filling = false;
    }

    private void Connect()
    {
        _list.SelectedIndexChanged += (_, _) =>
        {
            if (!_filling)
            {
                ShowPet();
            }
        };
        _tabs.SelectedIndexChanged += (_, _) => _reminders.ListPets();
        _reminders.Changed += Changed;
        _reminders.ShowNow += ShowReminder;
        _add.Click += (_, _) => AddPet();
        _remove.Click += (_, _) => RemovePet();

        _name.TextChanged += (_, _) => Change(pet =>
        {
            pet.Name = _name.Text;
            // Setting an item again redraws its text.
            _filling = true;
            _list.Items[_list.SelectedIndex] = pet;
            _filling = false;
        });
        _pack.SelectedIndexChanged += (_, _) => Change(pet => pet.Pack = ((Pack)_pack.SelectedItem!).Folder);
        _monitor.SelectedIndexChanged += (_, _) =>
            Change(pet => pet.Monitor = ((MonitorChoice)_monitor.SelectedItem!).Number);
        _size.Changed += () => Change(pet => pet.Scale = _size.Value / 100.0);
        _speed.Changed += () => Change(pet => pet.Speed = _speed.Value / 100.0);
        _personality.SelectedIndexChanged += (_, _) =>
        {
            ShowPersonality();
            Change(pet => pet.Personality = ((Personality)_personality.SelectedItem!).Name);
        };
        _chase.CheckedChanged += (_, _) => Change(pet => pet.Chase = _chase.Checked);

        _hideOnFullscreen.CheckedChanged += (_, _) =>
            Change(() => _store.HideOnFullscreen = _hideOnFullscreen.Checked);
        _smoothness.SelectedIndexChanged += (_, _) =>
            Change(() => _store.MoveFps = ((Rate)_smoothness.SelectedItem!).Fps);
        _startWithWindows.CheckedChanged += (_, _) => Change(SetStartWithWindows);

        _start.Click += (_, _) => StartEngine();
        _save.Tick += (_, _) => Save();
        _recheck.Tick += (_, _) =>
        {
            _recheck.Stop();
            ShowStatus();
        };
        Activated += (_, _) => ShowStatus();
    }

    protected override void OnShown(EventArgs e)
    {
        base.OnShown(e);
        if (_store.Damaged)
        {
            MessageBox.Show(this,
                "Some of the settings file could not be read, so defaults are shown in its place.\n\n"
                + $"If you change anything, the old file is kept as:\n{_store.BackupPath}",
                Text, MessageBoxButtons.OK, MessageBoxIcon.Warning);
        }
    }

    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        if (_unsaved && !Save() && e.CloseReason == CloseReason.UserClosing)
        {
            e.Cancel = MessageBox.Show(this, "The last change could not be saved. Close anyway?", Text,
                MessageBoxButtons.YesNo, MessageBoxIcon.Warning) == DialogResult.No;
        }
        base.OnFormClosing(e);
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            _save.Dispose();
            _recheck.Dispose();
        }
        base.Dispose(disposing);
    }

    /// <summary>Put the selected pet's settings into the controls.</summary>
    private void ShowPet()
    {
        var pet = Selected;
        _petGroup.Enabled = _remove.Enabled = pet is not null;
        _filling = true;

        _name.Text = pet?.Name ?? "";

        _pack.Items.Clear();
        _pack.Items.AddRange([.. _packs]);
        if (pet is not null)
        {
            var current = _packs.Find(pack => pack.Folder.Equals(pet.Pack, StringComparison.OrdinalIgnoreCase));
            if (current is null)
            {
                current = new Pack(pet.Pack, $"{pet.Pack} (not found)");
                _pack.Items.Add(current);
            }
            _pack.SelectedItem = current;
        }

        // The engine also counts the primary monitor first.
        int screens = Screen.AllScreens.Length;
        _monitor.Items.Clear();
        _monitor.Items.Add(new MonitorChoice(1, "Primary"));
        for (int number = 2; number <= screens; number++)
        {
            _monitor.Items.Add(new MonitorChoice(number, $"Monitor {number}"));
        }
        int wanted = pet?.Monitor ?? 1;
        if (wanted > screens && wanted > 1)
        {
            _monitor.Items.Add(new MonitorChoice(wanted, $"Monitor {wanted} (not connected)"));
        }
        _monitor.SelectedItem = _monitor.Items.Cast<MonitorChoice>().First(choice => choice.Number == wanted);

        _size.Value = Percent(pet?.Scale ?? 1);
        _speed.Value = Percent(pet?.Speed ?? 1);
        _personality.SelectedItem = Personality.Find(pet?.Personality);
        _chase.Checked = pet?.Chase ?? true;
        ShowPersonality();

        _filling = false;
    }

    private void AddPet()
    {
        var names = _store.Pets.Select(pet => pet.Name).ToHashSet();
        int number = _store.Pets.Count + 1;
        while (names.Contains($"Pet {number}"))
        {
            number++;
        }
        var folder = Selected?.Pack ?? _packs.FirstOrDefault()?.Folder ?? ConfigStore.DefaultPack;
        var added = _store.AddPet($"Pet {number}", folder);
        _list.Items.Add(added);
        _list.SelectedItem = added;
        Changed();
    }

    private void RemovePet()
    {
        if (Selected is not { } pet
            || MessageBox.Show(this, $"Remove {pet}?", Text, MessageBoxButtons.YesNo,
                MessageBoxIcon.Question) != DialogResult.Yes)
        {
            return;
        }
        int index = _list.SelectedIndex;
        _store.RemovePet(pet);
        _list.Items.RemoveAt(index);
        if (_list.Items.Count > 0)
        {
            _list.SelectedIndex = Math.Min(index, _list.Items.Count - 1);
        }
        ShowPet();
        Changed();
    }

    private void SetStartWithWindows()
    {
        if (Engine.ExePath is not { } exe)
        {
            return;
        }
        try
        {
            Startup.Set(exe, _startWithWindows.Checked);
            _store.RecordStartWithWindows(_startWithWindows.Checked);
        }
        catch (Exception error) when (error is UnauthorizedAccessException or SecurityException or IOException)
        {
            MessageBox.Show(this, $"Windows did not allow the change.\n\n{error.Message}", Text,
                MessageBoxButtons.OK, MessageBoxIcon.Error);
            _filling = true;
            _startWithWindows.Checked = Startup.IsEnabled(exe);
            _filling = false;
        }
    }

    private void Change(Action<Pet> change)
    {
        if (!_filling && Selected is { } pet)
        {
            change(pet);
            Changed();
        }
    }

    private void Change(Action change)
    {
        if (!_filling)
        {
            change();
            Changed();
        }
    }

    private void Changed()
    {
        _unsaved = true;
        _save.Stop();
        _save.Start();
    }

    private bool Save()
    {
        _save.Stop();
        try
        {
            _store.Save();
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            _status.Text = $"Not saved: {error.Message}";
            return false;
        }
        _unsaved = false;
        Engine.Reload();
        ShowStatus();
        return true;
    }

    private void ShowReminder()
    {
        // The engine must have the latest wording first.
        if (_unsaved)
        {
            Save();
        }
        Engine.ShowReminder();
        ShowStatus();
    }

    private void StartEngine()
    {
        if (_unsaved)
        {
            Save();
        }
        try
        {
            Engine.Start();
        }
        catch (Win32Exception error)
        {
            MessageBox.Show(this, $"The pets could not be started.\n\n{error.Message}", Text,
                MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
        _recheck.Start();
    }

    private void ShowStatus()
    {
        bool running = Engine.Running;
        _start.Visible = !running && Engine.ExePath is not null;
        _status.Text = running
            ? "Changes apply straight away."
            : "The pets are not running. Changes apply when they start.";
    }

    private static int Percent(double value) => (int)Math.Round(value * 100);

    internal static ComboBox DropDown() => new() { Width = 240, DropDownStyle = ComboBoxStyle.DropDownList };

    internal static CheckBox Tick(string text) => new() { Text = text, AutoSize = true };

    internal static GroupBox Group(string title, params (string Label, Control Control)[] rows)
    {
        var table = new TableLayoutPanel
        {
            AutoSize = true,
            AutoSizeMode = AutoSizeMode.GrowAndShrink,
            ColumnCount = 2,
            Location = new Point(8, 20),
            Margin = Padding.Empty,
        };
        table.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 90));
        table.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 260));
        for (int row = 0; row < rows.Length; row++)
        {
            var (text, control) = rows[row];
            if (text.Length > 0)
            {
                table.Controls.Add(new Label { Text = text, AutoSize = true, Anchor = AnchorStyles.Left }, 0, row);
                // Screen readers announce the row's label.
                control.AccessibleName = text;
            }
            table.Controls.Add(control, 1, row);
        }
        var group = new GroupBox { Text = title, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink };
        group.Controls.Add(table);
        return group;
    }

    private sealed record Rate(int Fps, string Label)
    {
        public override string ToString() => Label;
    }

    private sealed record MonitorChoice(int Number, string Label)
    {
        public override string ToString() => Label;
    }
}
