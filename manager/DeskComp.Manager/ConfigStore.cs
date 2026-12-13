using System.Globalization;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace DeskComp.Manager;

/// <summary>
/// The settings file the engine reads. It is kept as a JSON tree, so fields this
/// version does not know about survive a save.
/// </summary>
public sealed class ConfigStore
{
    public const string DefaultPack = "orange-cream-cat";

    /// <summary>The same place the engine looks.</summary>
    public static string DefaultPath => Path.Combine(
        Environment.GetEnvironmentVariable("APPDATA") ?? "", "DeskComp", "config.json");

    private static readonly JsonSerializerOptions Format = new()
    {
        WriteIndented = true,
        Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
    };

    private readonly string _path;
    private readonly JsonObject _root;
    private readonly JsonObject _general;
    private readonly JsonArray _petNodes;
    private readonly List<Pet> _pets;

    /// <summary>
    /// The file held something the engine cannot read. It is copied to
    /// <see cref="BackupPath"/> before being replaced.
    /// </summary>
    public bool Damaged { get; private set; }

    public string BackupPath => _path + ".bak";

    public IReadOnlyList<Pet> Pets => _pets;

    private ConfigStore(string path, JsonObject root, bool damaged)
    {
        _path = path;
        _root = root;
        Damaged = damaged;

        Require(_root, "general", JsonValueKind.Object);
        _general = Child(_root, "general");
        Require(_general, "hideOnFullscreen", JsonValueKind.True, JsonValueKind.False);
        Require(_general, "paused", JsonValueKind.True, JsonValueKind.False);
        if (_general.TryGetPropertyValue("moveFps", out var rate)
            && !uint.TryParse(rate?.ToJsonString(), out _))
        {
            _general.Remove("moveFps");
            Damaged = true;
        }

        CheckReminders();

        // No list means one default pet; an empty list means none.
        if (_root["pets"] is not null)
        {
            Require(_root, "pets", JsonValueKind.Array);
        }
        if (_root["pets"] is not JsonArray)
        {
            _root["pets"] = new JsonArray(new JsonObject { ["name"] = "Pet 1" });
        }
        _petNodes = (JsonArray)_root["pets"]!;
        for (int i = _petNodes.Count - 1; i >= 0; i--)
        {
            if (_petNodes[i] is not JsonObject)
            {
                _petNodes.RemoveAt(i);
                Damaged = true;
            }
        }
        _pets = _petNodes.Select(node => Check((JsonObject)node!)).ToList();
        GiveIds();
    }

    public static ConfigStore Load(string path)
    {
        string text;
        try
        {
            text = File.ReadAllText(path);
        }
        catch (Exception error) when (error is FileNotFoundException or DirectoryNotFoundException)
        {
            return new ConfigStore(path, new JsonObject(), damaged: false);
        }

        JsonObject? root = null;
        try
        {
            var options = new JsonDocumentOptions { AllowDuplicateProperties = false };
            root = JsonNode.Parse(text, documentOptions: options) as JsonObject;
        }
        catch (JsonException)
        {
        }
        return new ConfigStore(path, root ?? new JsonObject(), damaged: root is null);
    }

    public bool HideOnFullscreen
    {
        get => _general["hideOnFullscreen"]?.GetValue<bool>() ?? true;
        set => _general["hideOnFullscreen"] = value;
    }

    /// <summary>How often a moving pet is updated, per second.</summary>
    public int MoveFps
    {
        get => (int)Math.Clamp(Number(_general, "moveFps") ?? 30, 10, 60);
        set => _general["moveFps"] = value;
    }

    public Reminders Reminders => new(_general);

    /// <summary>A record only: the registry is what starts the engine.</summary>
    public void RecordStartWithWindows(bool value) => _general["startWithWindows"] = value;

    public Pet AddPet(string name, string pack)
    {
        var node = new JsonObject
        {
            ["id"] = Guid.NewGuid().ToString("N"),
            ["name"] = name,
            ["pack"] = pack,
            ["scale"] = 1.0,
            ["monitor"] = "primary",
            ["behaviour"] = new JsonObject
            {
                ["speed"] = 1.0,
                ["chase"] = true,
                ["personality"] = "balanced",
            },
        };
        _petNodes.Add((JsonNode)node);
        var pet = new Pet(node);
        _pets.Add(pet);
        return pet;
    }

    public void RemovePet(Pet pet)
    {
        _petNodes.Remove(pet.Node);
        _pets.Remove(pet);
    }

    /// <summary>Write a temporary file, then swap it in, so the engine never reads half a file.</summary>
    public void Save()
    {
        Directory.CreateDirectory(Path.GetDirectoryName(_path)!);
        if (Damaged && File.Exists(_path))
        {
            File.Copy(_path, BackupPath, overwrite: true);
        }
        _root["version"] ??= 1;
        string temporary = _path + ".tmp";
        File.WriteAllText(temporary, _root.ToJsonString(Format));
        File.Move(temporary, _path, overwrite: true);
        Damaged = false;
    }

    private void CheckReminders()
    {
        Require(_general, "reminders", JsonValueKind.Object);
        if (_general["reminders"] is not JsonObject reminders)
        {
            return;
        }
        Require(reminders, "pet", JsonValueKind.String);
        foreach (var name in Reminders.Kinds.Select(kind => kind.Key).Append("workingHours"))
        {
            Require(reminders, name, JsonValueKind.Object);
            if (reminders[name] is not JsonObject rule)
            {
                continue;
            }
            Require(rule, "enabled", JsonValueKind.True, JsonValueKind.False);
            Require(rule, "text", JsonValueKind.String);
            Require(rule, "from", JsonValueKind.String);
            Require(rule, "to", JsonValueKind.String);
            if (rule.TryGetPropertyValue("minutes", out var minutes)
                && !uint.TryParse(minutes?.ToJsonString(), out _))
            {
                rule.Remove("minutes");
                Damaged = true;
            }
        }
    }

    private Pet Check(JsonObject pet)
    {
        Require(pet, "id", JsonValueKind.String);
        Require(pet, "pack", JsonValueKind.String);
        Require(pet, "scale", JsonValueKind.Number);
        Require(pet, "behaviour", JsonValueKind.Object);
        if (pet["behaviour"] is JsonObject behaviour)
        {
            Require(behaviour, "speed", JsonValueKind.Number);
            Require(behaviour, "chase", JsonValueKind.True, JsonValueKind.False);
            Require(behaviour, "personality", JsonValueKind.String);
        }
        return new Pet(pet);
    }

    /// <summary>
    /// Fill in missing and repeated ids the way the engine does, so that saving
    /// does not make it think these are new pets.
    /// </summary>
    private void GiveIds()
    {
        var seen = new HashSet<string>();
        for (int number = 0; number < _pets.Count; number++)
        {
            string id = _pets[number].Id;
            while (id.Length == 0 || !seen.Add(id))
            {
                id = string.Create(CultureInfo.InvariantCulture, $"{id}#{number}");
            }
            _pets[number].Node["id"] = id;
        }
    }

    /// <summary>Drop a field of the wrong type, which would stop the engine reading the file.</summary>
    private void Require(JsonObject parent, string name, params JsonValueKind[] kinds)
    {
        if (parent.TryGetPropertyValue(name, out var node)
            && !kinds.Contains(node?.GetValueKind() ?? JsonValueKind.Null))
        {
            parent.Remove(name);
            Damaged = true;
        }
    }

    internal static JsonObject Child(JsonObject parent, string name)
    {
        if (parent[name] is not JsonObject child)
        {
            parent[name] = child = new JsonObject();
        }
        return child;
    }

    internal static double? Number(JsonObject? parent, string name) =>
        parent?[name] is { } node && node.GetValueKind() == JsonValueKind.Number
            ? double.Parse(node.ToJsonString(), CultureInfo.InvariantCulture)
            : null;

    internal static string? Text(JsonObject parent, string name) =>
        parent[name] is { } node && node.GetValueKind() == JsonValueKind.String
            ? node.GetValue<string>()
            : null;
}
