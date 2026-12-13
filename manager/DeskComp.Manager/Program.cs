using System.Diagnostics;
using System.Runtime.InteropServices;

namespace DeskComp.Manager;

static class Program
{
    [STAThread]
    static void Main()
    {
        ApplicationConfiguration.Initialize();

        using var mutex = new Mutex(true, @"Local\DeskComp.Manager", out bool first);
        if (!first)
        {
            ShowRunningCopy();
            return;
        }

        ConfigStore store;
        try
        {
            store = ConfigStore.Load(ConfigStore.DefaultPath);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            // Saving over a file that could not be read would lose it.
            MessageBox.Show($"The settings could not be read.\n\n{error.Message}", "DeskComp",
                MessageBoxButtons.OK, MessageBoxIcon.Error);
            return;
        }
        Application.Run(new MainForm(store, Packs.Find(AppContext.BaseDirectory)));
    }

    /// <summary>Bring the manager that is already open to the front.</summary>
    static void ShowRunningCopy()
    {
        using var current = Process.GetCurrentProcess();
        foreach (var other in Process.GetProcessesByName(current.ProcessName))
        {
            if (other.Id != current.Id && other.MainWindowHandle != IntPtr.Zero)
            {
                const int restore = 9;
                if (IsIconic(other.MainWindowHandle))
                {
                    ShowWindow(other.MainWindowHandle, restore);
                }
                SetForegroundWindow(other.MainWindowHandle);
            }
            other.Dispose();
        }
    }

    [DllImport("user32.dll")]
    static extern bool IsIconic(IntPtr window);

    [DllImport("user32.dll")]
    static extern bool ShowWindow(IntPtr window, int command);

    [DllImport("user32.dll")]
    static extern bool SetForegroundWindow(IntPtr window);
}
