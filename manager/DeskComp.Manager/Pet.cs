using System.Text.Json.Nodes;

namespace DeskComp.Manager;

/// <summary>One pet's entry in the settings. The limits are the engine's.</summary>
public sealed class Pet
{
    internal Pet(JsonObject node) => Node = node;

    internal JsonObject Node { get; }

    public string Id => ConfigStore.Text(Node, "id") ?? "";

    public string Name
    {
        get => ConfigStore.Text(Node, "name") ?? "";
        set => Node["name"] = value;
    }

    public string Pack
    {
        get => ConfigStore.Text(Node, "pack") ?? ConfigStore.DefaultPack;
        set => Node["pack"] = value;
    }

    public double Scale
    {
        get => Math.Clamp(ConfigStore.Number(Node, "scale") ?? 1, 0.25, 3);
        set => Node["scale"] = value;
    }

    /// <summary>1 is the primary monitor.</summary>
    public int Monitor
    {
        get
        {
            double number = ConfigStore.Number(Node, "monitor")
                ?? (int.TryParse(ConfigStore.Text(Node, "monitor"), out int parsed) ? parsed : 1);
            return (int)Math.Clamp(number, 1, 64);
        }
        set => Node["monitor"] = value <= 1 ? JsonValue.Create("primary") : JsonValue.Create(value);
    }

    public double Speed
    {
        get => Math.Clamp(Read("speed") ?? 1, 0.25, 3);
        set => Behaviour["speed"] = value;
    }

    public double Sleepiness
    {
        get => Math.Clamp(Read("sleepiness") ?? 0.5, 0, 1);
        set => Behaviour["sleepiness"] = value;
    }

    public double Playfulness
    {
        get => Math.Clamp(Read("playfulness") ?? 0.5, 0, 1);
        set => Behaviour["playfulness"] = value;
    }

    public bool Chase
    {
        get => (Node["behaviour"] as JsonObject)?["chase"]?.GetValue<bool>() ?? true;
        set => Behaviour["chase"] = value;
    }

    public override string ToString() => Name.Length > 0 ? Name : "Unnamed pet";

    private JsonObject Behaviour => ConfigStore.Child(Node, "behaviour");

    private double? Read(string name) => ConfigStore.Number(Node["behaviour"] as JsonObject, name);
}
