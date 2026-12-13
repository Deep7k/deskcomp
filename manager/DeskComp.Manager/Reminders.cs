using System.Globalization;
using System.Text.Json.Nodes;

namespace DeskComp.Manager;

/// <summary>One of the engine's reminders, as the manager lists it.</summary>
public sealed record ReminderKind(string Key, string Label, int Minutes, string Message);

/// <summary>The <c>general.reminders</c> settings. The engine does the reminding.</summary>
public sealed class Reminders
{
    /// <summary>The standard intervals and messages are the engine's.</summary>
    public static readonly IReadOnlyList<ReminderKind> Kinds =
    [
        new("water", "Drink water", 45, "Time to drink water"),
        new("rest", "Take a break (rest your eyes)", 30, "Rest your eyes for a moment"),
        new("walk", "Get up and walk", 60, "Stand up and walk a little"),
    ];

    public const int Shortest = 1, Longest = 480;

    private readonly JsonObject _general;

    internal Reminders(JsonObject general) => _general = general;

    public bool IsOn(string key) => Flag(key);

    public void SetOn(string key, bool value) => Write(key)["enabled"] = value;

    /// <summary>Minutes at the PC between one reminder and the next.</summary>
    public int Minutes(string key) => (int)Math.Clamp(
        ConfigStore.Number(Read(key), "minutes") ?? Kinds.First(kind => kind.Key == key).Minutes,
        Shortest, Longest);

    public void SetMinutes(string key, int value) => Write(key)["minutes"] = value;

    /// <summary>The user's own message; empty means the standard one.</summary>
    public string Message(string key) => Read(key) is { } rule ? ConfigStore.Text(rule, "text") ?? "" : "";

    public void SetMessage(string key, string value) => Write(key)["text"] = value;

    public bool WorkingHoursOnly
    {
        get => Flag("workingHours");
        set => Write("workingHours")["enabled"] = value;
    }

    public TimeOnly From
    {
        get => Time("from", new TimeOnly(9, 0));
        set => Write("workingHours")["from"] = value.ToString("HH:mm", CultureInfo.InvariantCulture);
    }

    public TimeOnly To
    {
        get => Time("to", new TimeOnly(18, 0));
        set => Write("workingHours")["to"] = value.ToString("HH:mm", CultureInfo.InvariantCulture);
    }

    /// <summary>The id of the pet that delivers reminders; empty means any.</summary>
    public string PetId
    {
        get => Node is { } node ? ConfigStore.Text(node, "pet") ?? "" : "";
        set => ConfigStore.Child(_general, "reminders")["pet"] = value;
    }

    private JsonObject? Node => _general["reminders"] as JsonObject;

    // Reading never adds anything to the file.
    private JsonObject? Read(string key) => Node?[key] as JsonObject;

    private JsonObject Write(string key) => ConfigStore.Child(ConfigStore.Child(_general, "reminders"), key);

    private bool Flag(string key) => Read(key)?["enabled"]?.GetValue<bool>() ?? false;

    private TimeOnly Time(string name, TimeOnly otherwise) =>
        Read("workingHours") is { } hours
        && TimeOnly.TryParseExact(ConfigStore.Text(hours, name), "H:mm", CultureInfo.InvariantCulture,
            DateTimeStyles.None, out var time)
            ? time
            : otherwise;
}
