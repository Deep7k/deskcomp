using Microsoft.Win32;

namespace DeskComp.Manager;

/// <summary>"Start with Windows": the current user's Run key.</summary>
static class Startup
{
    private const string Run = @"Software\Microsoft\Windows\CurrentVersion\Run";
    // Task Manager records here the entries the user has switched off.
    private const string Approved =
        @"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    private const string Name = "DeskComp";

    public static bool IsEnabled(string exe)
    {
        using var run = Registry.CurrentUser.OpenSubKey(Run);
        using var approved = Registry.CurrentUser.OpenSubKey(Approved);
        bool switchedOff = approved?.GetValue(Name) is byte[] { Length: > 0 } state && (state[0] & 1) != 0;
        return !switchedOff
            && string.Equals(run?.GetValue(Name) as string, Quote(exe), StringComparison.OrdinalIgnoreCase);
    }

    public static void Set(string exe, bool enabled)
    {
        using var run = Registry.CurrentUser.CreateSubKey(Run);
        if (enabled)
        {
            run.SetValue(Name, Quote(exe));
        }
        else
        {
            run.DeleteValue(Name, throwOnMissingValue: false);
        }
        using var approved = Registry.CurrentUser.OpenSubKey(Approved, writable: true);
        approved?.DeleteValue(Name, throwOnMissingValue: false);
    }

    private static string Quote(string exe) => $"\"{exe}\"";
}
