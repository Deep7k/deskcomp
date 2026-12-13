using System.Text.Json.Nodes;

namespace DeskComp.Manager.Tests;

public sealed class ConfigStoreTests : IDisposable
{
    private readonly string _folder = Directory.CreateTempSubdirectory("deskcomp-tests").FullName;

    private string ConfigPath => Path.Combine(_folder, "DeskComp", "config.json");

    public void Dispose() => Directory.Delete(_folder, recursive: true);

    private ConfigStore Load(string? text = null)
    {
        if (text is not null)
        {
            Directory.CreateDirectory(Path.GetDirectoryName(ConfigPath)!);
            File.WriteAllText(ConfigPath, text);
        }
        return ConfigStore.Load(ConfigPath);
    }

    private JsonNode Saved() => JsonNode.Parse(File.ReadAllText(ConfigPath))!;

    [Fact]
    public void NoFileIsOneDefaultPetWithTheEnginesId()
    {
        var store = Load();

        var pet = Assert.Single(store.Pets);
        Assert.Equal(("#0", "Pet 1"), (pet.Id, pet.Name));
        Assert.Equal((ConfigStore.DefaultPack, 1.0, 1), (pet.Pack, pet.Scale, pet.Monitor));
        Assert.True(store.HideOnFullscreen);
        Assert.Equal(30, store.MoveFps);
        Assert.False(store.Damaged);
        Assert.False(File.Exists(ConfigPath), "loading must not write");
    }

    [Fact]
    public void FieldsItDoesNotKnowSurviveASave()
    {
        var store = Load("""
            { "version": 7, "theme": "dark", "general": { "future": [1, 2] },
              "pets": [ { "id": "a", "hat": "red", "behaviour": { "purrs": true } } ] }
            """);
        store.Pets[0].Speed = 1.5;
        store.Save();

        var saved = Saved();
        Assert.Equal(7, (int)saved["version"]!);
        Assert.Equal("dark", (string)saved["theme"]!);
        Assert.Equal(2, saved["general"]!["future"]!.AsArray().Count);
        Assert.Equal("red", (string)saved["pets"]![0]!["hat"]!);
        Assert.True((bool)saved["pets"]![0]!["behaviour"]!["purrs"]!);
        Assert.Equal(1.5, (double)saved["pets"]![0]!["behaviour"]!["speed"]!);
    }

    [Fact]
    public void ChangesAreReadBack()
    {
        var store = Load();
        var pet = store.AddPet("Miso", "other-pack");
        pet.Scale = 1.25;
        pet.Monitor = 2;
        pet.Chase = false;
        pet.Personality = "grumpy";
        store.MoveFps = 15;
        store.HideOnFullscreen = false;
        store.Save();

        var again = Load();
        Assert.Equal(2, again.Pets.Count);
        var read = again.Pets[1];
        Assert.Equal(("Miso", "other-pack", 1.25, 2), (read.Name, read.Pack, read.Scale, read.Monitor));
        Assert.Equal((false, "grumpy"), (read.Chase, read.Personality));
        Assert.Equal((15, false), (again.MoveFps, again.HideOnFullscreen));
        Assert.NotEqual(again.Pets[0].Id, read.Id);
        Assert.False(File.Exists(ConfigPath + ".tmp"));
        Assert.False(File.Exists(store.BackupPath));
    }

    [Fact]
    public void RemovingEveryPetIsKeptAsAnEmptyList()
    {
        var store = Load();
        store.RemovePet(store.Pets[0]);
        store.Save();

        Assert.Empty(Saved()["pets"]!.AsArray());
        Assert.Empty(Load().Pets);
    }

    [Theory]
    [InlineData("{ \"pets\": [")]
    [InlineData("[]")]
    [InlineData("{ \"pets\": [], \"pets\": [] }")]
    public void ABrokenFileIsBackedUpBeforeItIsReplaced(string broken)
    {
        var store = Load(broken);
        Assert.True(store.Damaged);
        Assert.Equal(broken, File.ReadAllText(ConfigPath));

        store.Save();

        Assert.Equal(broken, File.ReadAllText(store.BackupPath));
        Assert.Single(Load().Pets);
    }

    [Fact]
    public void ValuesOfTheWrongTypeAreDropped()
    {
        var store = Load("""
            { "general": { "moveFps": -5, "paused": "yes" },
              "pets": [ 3, { "id": "a", "scale": "big", "pack": null, "behaviour": { "chase": 1 } } ] }
            """);

        Assert.True(store.Damaged);
        var pet = Assert.Single(store.Pets);
        Assert.Equal((1.0, ConfigStore.DefaultPack, true), (pet.Scale, pet.Pack, pet.Chase));
        store.Save();
        Assert.False(Load().Damaged);
    }

    [Fact]
    public void OutOfRangeValuesAreShownWithinTheEnginesLimits()
    {
        var store = Load("""
            { "general": { "moveFps": 500 },
              "pets": [ { "scale": 40, "monitor": "3", "behaviour": { "speed": 0 } } ] }
            """);

        var pet = store.Pets[0];
        Assert.Equal((1.5, 3, 0.5, 60), (pet.Scale, pet.Monitor, pet.Speed, store.MoveFps));
        Assert.False(store.Damaged);
    }

    [Fact]
    public void AnUnknownPersonalityIsShownAsBalancedAndKept()
    {
        var store = Load("""{ "pets": [ { "id": "a", "behaviour": { "personality": "robot" } } ] }""");

        Assert.Equal("balanced", store.Pets[0].Personality);
        store.Save();
        Assert.Equal("robot", (string)Saved()["pets"]![0]!["behaviour"]!["personality"]!);
    }

    [Fact]
    public void RemindersAreOffUntilTurnedOnAndAreReadBack()
    {
        var store = Load();
        Assert.All(Reminders.Kinds, kind => Assert.False(store.Reminders.IsOn(kind.Key)));
        Assert.Equal(45, store.Reminders.Minutes("water"));
        store.Save();
        Assert.Null(Saved()["general"]!["reminders"]);

        store.Reminders.SetOn("water", true);
        store.Reminders.SetMinutes("water", 20);
        store.Reminders.SetMessage("water", "Chai time");
        store.Reminders.WorkingHoursOnly = true;
        store.Reminders.From = new TimeOnly(8, 30);
        store.Reminders.PetId = "#0";
        store.Save();

        var read = Load().Reminders;
        Assert.Equal((true, 20, "Chai time"), (read.IsOn("water"), read.Minutes("water"), read.Message("water")));
        Assert.Equal((true, new TimeOnly(8, 30), new TimeOnly(18, 0), "#0"),
            (read.WorkingHoursOnly, read.From, read.To, read.PetId));
    }

    [Fact]
    public void ReminderValuesTheEngineCannotReadAreDropped()
    {
        var store = Load("""
            { "general": { "reminders": { "water": { "enabled": "yes", "minutes": -1 }, "rest": 5, "pet": 3 } } }
            """);

        Assert.True(store.Damaged);
        Assert.False(store.Reminders.IsOn("water"));
        Assert.Equal((45, ""), (store.Reminders.Minutes("water"), store.Reminders.PetId));
    }

    [Fact]
    public void RepeatedIdsAreMadeUniqueAsTheEngineDoes()
    {
        var store = Load("""{ "pets": [ { "id": "a" }, { "id": "a" }, {} ] }""");

        Assert.Equal(["a", "a#1", "#2"], store.Pets.Select(pet => pet.Id));
    }

    [Fact]
    public void PacksAreFoundInFoldersAbove()
    {
        string pack = Path.Combine(_folder, "assets", "packs", "tabby");
        Directory.CreateDirectory(pack);
        File.WriteAllText(Path.Combine(pack, "manifest.json"), """{ "name": "Tabby cat" }""");
        string below = Directory.CreateDirectory(Path.Combine(_folder, "bin", "debug")).FullName;

        var found = Assert.Single(Packs.Find(below), p => p.Folder == "tabby");
        Assert.Equal("Tabby cat", found.Name);
    }
}
