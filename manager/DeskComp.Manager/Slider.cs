using System.ComponentModel;

namespace DeskComp.Manager;

/// <summary>A track bar with its percentage written beside it.</summary>
sealed class Slider : FlowLayoutPanel
{
    private readonly TrackBar _bar = new() { AutoSize = false, Width = 190, Height = 28, TickStyle = TickStyle.None };
    private readonly Label _value = new() { AutoSize = true, Anchor = AnchorStyles.Left };

    public event Action? Changed;

    public Slider(string title, int minimum, int maximum)
    {
        AutoSize = true;
        WrapContents = false;
        Margin = Padding.Empty;
        _bar.Minimum = minimum;
        _bar.Maximum = maximum;
        _bar.SmallChange = 5;
        _bar.LargeChange = 25;
        _bar.AccessibleName = title;
        _bar.ValueChanged += (_, _) =>
        {
            ShowValue();
            Changed?.Invoke();
        };
        Controls.Add(_bar);
        Controls.Add(_value);
        ShowValue();
    }

    [DesignerSerializationVisibility(DesignerSerializationVisibility.Hidden)]
    public int Value
    {
        get => _bar.Value;
        set => _bar.Value = Math.Clamp(value, _bar.Minimum, _bar.Maximum);
    }

    private void ShowValue() => _value.Text = $"{_bar.Value}%";
}
