namespace DeskComp.Manager;

/// <summary>The Reminders tab.</summary>
sealed class RemindersPage : FlowLayoutPanel
{
    private readonly ConfigStore _store;
    private readonly ComboBox _pet = MainForm.DropDown();
    /// <summary>Set while the controls are being filled, which is not the user changing them.</summary>
    private bool _filling = true;

    /// <summary>A setting was changed by the user.</summary>
    public event Action? Changed;

    /// <summary>The user asked to see a reminder.</summary>
    public event Action? ShowNow;

    public RemindersPage(ConfigStore store)
    {
        _store = store;
        var reminders = store.Reminders;
        AutoSize = true;
        FlowDirection = FlowDirection.TopDown;
        WrapContents = false;

        var rows = new List<(string, Control)>();
        foreach (var kind in Reminders.Kinds)
        {
            var on = MainForm.Tick(kind.Label);
            var minutes = new NumericUpDown { Width = 70, Minimum = Reminders.Shortest, Maximum = Reminders.Longest };
            var message = new TextBox { Width = 240, MaxLength = 80, PlaceholderText = kind.Message };
            minutes.AccessibleName = $"{kind.Label}: minutes";
            message.AccessibleName = $"{kind.Label}: message";
            on.Checked = minutes.Enabled = message.Enabled = reminders.IsOn(kind.Key);
            minutes.Value = reminders.Minutes(kind.Key);
            message.Text = reminders.Message(kind.Key);

            on.CheckedChanged += (_, _) =>
            {
                minutes.Enabled = message.Enabled = on.Checked;
                Change(() => reminders.SetOn(kind.Key, on.Checked));
            };
            minutes.ValueChanged += (_, _) => Change(() => reminders.SetMinutes(kind.Key, (int)minutes.Value));
            message.TextChanged += (_, _) => Change(() => reminders.SetMessage(kind.Key, message.Text));

            var every = new FlowLayoutPanel { AutoSize = true, WrapContents = false, Margin = Padding.Empty };
            every.Controls.Add(minutes);
            every.Controls.Add(new Label { Text = "minutes at the PC", AutoSize = true, Anchor = AnchorStyles.Left });
            rows.Add(("", on));
            rows.Add(("Every", every));
            rows.Add(("Message", message));
        }

        var hoursOnly = MainForm.Tick("Only during working hours");
        var from = Clock("From", reminders.From);
        var to = Clock("To", reminders.To);
        hoursOnly.Checked = from.Enabled = to.Enabled = reminders.WorkingHoursOnly;
        hoursOnly.CheckedChanged += (_, _) =>
        {
            from.Enabled = to.Enabled = hoursOnly.Checked;
            Change(() => reminders.WorkingHoursOnly = hoursOnly.Checked);
        };
        from.ValueChanged += (_, _) => Change(() => reminders.From = TimeOnly.FromDateTime(from.Value));
        to.ValueChanged += (_, _) => Change(() => reminders.To = TimeOnly.FromDateTime(to.Value));

        _pet.SelectedIndexChanged += (_, _) =>
            Change(() => reminders.PetId = ((Deliverer)_pet.SelectedItem!).Id);
        var test = new Button { Text = "Show one &now", AutoSize = true };
        test.Click += (_, _) => ShowNow?.Invoke();

        Controls.Add(MainForm.Group("Remind me to", [.. rows]));
        Controls.Add(MainForm.Group("When", ("", hoursOnly), ("From", from), ("To", to)));
        Controls.Add(MainForm.Group("Delivery", ("Pet", _pet), ("", test)));
        _filling = false;
    }

    /// <summary>Fill the list of pets again, as they may have been added or renamed.</summary>
    public void ListPets()
    {
        _filling = true;
        _pet.Items.Clear();
        _pet.Items.Add(new Deliverer("", "Any pet"));
        _pet.Items.AddRange([.. _store.Pets.Select(pet => new Deliverer(pet.Id, pet.ToString()))]);
        string chosen = _store.Reminders.PetId;
        _pet.SelectedItem = _pet.Items.Cast<Deliverer>().FirstOrDefault(d => d.Id == chosen) ?? _pet.Items[0];
        _filling = false;
    }

    private static DateTimePicker Clock(string name, TimeOnly time) => new()
    {
        Format = DateTimePickerFormat.Custom,
        CustomFormat = "HH:mm",
        ShowUpDown = true,
        Width = 90,
        AccessibleName = name,
        Value = DateTime.Today + time.ToTimeSpan(),
    };

    private void Change(Action change)
    {
        if (!_filling)
        {
            change();
            Changed?.Invoke();
        }
    }

    private sealed record Deliverer(string Id, string Name)
    {
        public override string ToString() => Name;
    }
}
