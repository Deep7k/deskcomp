using System.Diagnostics;
using System.Runtime.InteropServices;

namespace DeskComp.Manager;

/// <summary>Talking to the engine: finding it, starting it and telling it to reload.</summary>
static class Engine
{
    /// <summary>The engine installed beside the manager, if it is there.</summary>
    public static string? ExePath
    {
        get
        {
            string path = Path.Combine(AppContext.BaseDirectory, "deskcomp-engine.exe");
            return File.Exists(path) ? path : null;
        }
    }

    public static bool Running => Window != IntPtr.Zero;

    private static IntPtr Window => FindWindow("DeskComp.Engine", null);

    public static void Reload() => Post("DeskComp.Reload");

    public static void ShowReminder() => Post("DeskComp.Remind");

    private static void Post(string message)
    {
        IntPtr window = Window;
        if (window != IntPtr.Zero)
        {
            PostMessage(window, RegisterWindowMessage(message), IntPtr.Zero, IntPtr.Zero);
        }
    }

    public static void Start()
    {
        if (ExePath is { } path)
        {
            Process.Start(new ProcessStartInfo(path) { UseShellExecute = true })?.Dispose();
        }
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr FindWindow(string className, string? title);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern uint RegisterWindowMessage(string name);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
}
