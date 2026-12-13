using System.Text.Json;

namespace DeskComp.Manager;

/// <summary>A sprite pack: its folder name, which the config stores, and its display name.</summary>
public sealed record Pack(string Folder, string Name)
{
    public override string ToString() => Name;
}

public static class Packs
{
    /// <summary>Packs in any <c>assets/packs</c> at or above a folder, as the engine searches.</summary>
    public static List<Pack> Find(string start)
    {
        var found = new Dictionary<string, Pack>(StringComparer.OrdinalIgnoreCase);
        for (var folder = new DirectoryInfo(start); folder is not null; folder = folder.Parent)
        {
            var packs = new DirectoryInfo(Path.Combine(folder.FullName, "assets", "packs"));
            if (!packs.Exists)
            {
                continue;
            }
            foreach (var pack in packs.EnumerateDirectories())
            {
                string manifest = Path.Combine(pack.FullName, "manifest.json");
                if (File.Exists(manifest))
                {
                    found.TryAdd(pack.Name, new Pack(pack.Name, DisplayName(manifest) ?? pack.Name));
                }
            }
        }
        return found.Values.OrderBy(pack => pack.Name, StringComparer.CurrentCulture).ToList();
    }

    private static string? DisplayName(string manifest)
    {
        try
        {
            using var document = JsonDocument.Parse(File.ReadAllText(manifest));
            return document.RootElement.ValueKind == JsonValueKind.Object
                && document.RootElement.TryGetProperty("name", out var name)
                && name.ValueKind == JsonValueKind.String
                    ? name.GetString()
                    : null;
        }
        catch (Exception error) when (error is JsonException or IOException or UnauthorizedAccessException)
        {
            return null;
        }
    }
}
