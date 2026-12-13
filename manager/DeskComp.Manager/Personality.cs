namespace DeskComp.Manager;

/// <summary>
/// The engine's personality presets, as the manager lists them. What each one
/// does is in the engine's <c>personality.rs</c>.
/// </summary>
public sealed record Personality(string Name, string Label, string About, bool Chases = true)
{
    public static readonly IReadOnlyList<Personality> All =
    [
        new("balanced", "Balanced", "A bit of everything."),
        new("playful", "Playful", "Paws and hops a lot, with short naps."),
        new("energetic", "Energetic", "Runs and jumps, and rarely sits."),
        new("lazy", "Lazy", "Long sleeps and slow strolls. Never chases.", Chases: false),
        new("curious", "Curious", "Roams far and comes to see what you are doing."),
        new("calm", "Calm", "Mostly sits and watches."),
        new("grumpy", "Grumpy", "Complains if clicked or dropped. Never chases.", Chases: false),
    ];

    /// <summary>The preset of that name; an unknown one means balanced, as in the engine.</summary>
    public static Personality Find(string? name) => All.FirstOrDefault(p => p.Name == name) ?? All[0];

    public override string ToString() => Label;
}
