using System;
using System.IO;
using System.Runtime.InteropServices;

internal static class ConfluaConsoleShim
{
    private const uint Infinite = 0xFFFFFFFF;

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct StartupInfo
    {
        public int cb;
        public string lpReserved;
        public string lpDesktop;
        public string lpTitle;
        public int dwX;
        public int dwY;
        public int dwXSize;
        public int dwYSize;
        public int dwXCountChars;
        public int dwYCountChars;
        public int dwFillAttribute;
        public int dwFlags;
        public short wShowWindow;
        public short cbReserved2;
        public IntPtr lpReserved2;
        public IntPtr hStdInput;
        public IntPtr hStdOutput;
        public IntPtr hStdError;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ProcessInformation
    {
        public IntPtr hProcess;
        public IntPtr hThread;
        public int dwProcessId;
        public int dwThreadId;
    }

    private delegate bool ConsoleCtrlHandler(uint ctrlType);

    private static readonly ConsoleCtrlHandler IgnoreCtrlHandler = _ => true;

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr GetCommandLineW();

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool CreateProcessW(
        string lpApplicationName,
        string lpCommandLine,
        IntPtr lpProcessAttributes,
        IntPtr lpThreadAttributes,
        bool bInheritHandles,
        uint dwCreationFlags,
        IntPtr lpEnvironment,
        string lpCurrentDirectory,
        ref StartupInfo lpStartupInfo,
        out ProcessInformation lpProcessInformation
    );

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern uint WaitForSingleObject(IntPtr hHandle, uint dwMilliseconds);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetExitCodeProcess(IntPtr hProcess, out uint lpExitCode);

    [DllImport("kernel32.dll")]
    private static extern bool CloseHandle(IntPtr hObject);

    [DllImport("kernel32.dll")]
    private static extern bool SetConsoleCtrlHandler(ConsoleCtrlHandler handler, bool add);

    private static string ExtractArguments(string rawCommandLine)
    {
        if (string.IsNullOrEmpty(rawCommandLine))
        {
            return string.Empty;
        }
        int index = 0;
        while (index < rawCommandLine.Length && char.IsWhiteSpace(rawCommandLine[index]))
        {
            index++;
        }
        if (index < rawCommandLine.Length && rawCommandLine[index] == '"')
        {
            index++;
            while (index < rawCommandLine.Length && rawCommandLine[index] != '"')
            {
                index++;
            }
            if (index < rawCommandLine.Length)
            {
                index++;
            }
        }
        else
        {
            while (index < rawCommandLine.Length && !char.IsWhiteSpace(rawCommandLine[index]))
            {
                index++;
            }
        }
        while (index < rawCommandLine.Length && char.IsWhiteSpace(rawCommandLine[index]))
        {
            index++;
        }
        return index < rawCommandLine.Length ? rawCommandLine.Substring(index) : string.Empty;
    }

    private static int Main()
    {
        string target = Path.ChangeExtension(typeof(ConfluaConsoleShim).Assembly.Location, ".exe");
        string rawArgs = ExtractArguments(Marshal.PtrToStringUni(GetCommandLineW()) ?? string.Empty);
        if (!string.IsNullOrEmpty(rawArgs))
        {
            string cli = Path.Combine(Path.GetDirectoryName(target), "_internal", "conflua-cli.exe");
            if (File.Exists(cli))
            {
                target = cli;
            }
        }
        string commandLine = string.IsNullOrEmpty(rawArgs)
            ? "\"" + target + "\""
            : "\"" + target + "\" " + rawArgs;

        StartupInfo startup = new StartupInfo();
        startup.cb = Marshal.SizeOf(startup);
        SetConsoleCtrlHandler(IgnoreCtrlHandler, true);

        ProcessInformation process;
        if (
            !CreateProcessW(
                target,
                commandLine,
                IntPtr.Zero,
                IntPtr.Zero,
                true,
                0,
                IntPtr.Zero,
                null,
                ref startup,
                out process
            )
        )
        {
            int error = Marshal.GetLastWin32Error();
            Console.Error.WriteLine("Failed to start " + target + " (Win32 error " + error + ")");
            return 1;
        }

        CloseHandle(process.hThread);
        WaitForSingleObject(process.hProcess, Infinite);
        uint exitCode;
        bool ok = GetExitCodeProcess(process.hProcess, out exitCode);
        CloseHandle(process.hProcess);
        return ok ? unchecked((int)exitCode) : 1;
    }
}
