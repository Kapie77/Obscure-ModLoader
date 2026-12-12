using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Drawing.Text;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Win32;

namespace ObscureModLoader
{
    internal static class Program
    {
        public const string Version = "v1.7.0";

        [STAThread]
        private static int Main(string[] args)
        {
            bool install = false;
            bool uninstall = false;
            bool removeMods = false;
            bool? widescreen = null;
            bool? wrapper = null;
            string gamePath = null;
            string resultFile = null;
            string screenshot = null;

            for (int i = 0; i < args.Length; i++)
            {
                string a = args[i];
                if (a == "--install") install = true;
                else if (a == "--uninstall") uninstall = true;
                else if (a == "--remove-mods") removeMods = true;
                else if (a == "--widescreen") widescreen = true;
                else if (a == "--no-widescreen") widescreen = false;
                else if (a == "--wrapper") wrapper = true;
                else if (a == "--no-wrapper") wrapper = false;
                else if (a == "--game-path" && i + 1 < args.Length) gamePath = args[++i];
                else if (a.StartsWith("--game-path=")) gamePath = a.Substring(12);
                else if (a == "--result" && i + 1 < args.Length) resultFile = args[++i];
                else if (a.StartsWith("--result=")) resultFile = a.Substring(9);
                else if (a == "--screenshot" && i + 1 < args.Length) screenshot = args[++i];
                else if (a.StartsWith("--screenshot=")) screenshot = a.Substring(13);
            }

            if (install || uninstall)
                return RunHeadless(install, gamePath, removeMods, widescreen, wrapper, resultFile);

            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            SetProcessDPIAware();

            Application.Run(new InstallerForm(gamePath, screenshot));
            return 0;
        }

        private static int RunHeadless(bool install, string gamePath, bool removeMods,
            bool? widescreen, bool? wrapper, string resultFile)
        {
            StringBuilder log = new StringBuilder();
            int code = 0;
            try
            {
                string game = gamePath;
                if (string.IsNullOrEmpty(game)) game = GameLocator.Find();
                if (string.IsNullOrEmpty(game))
                    throw new Exception("Could not find a game folder. Use --game-path to point to it.");
                if (install) Installer.Install(game, widescreen, wrapper, log);
                else Installer.Uninstall(game, removeMods, log);
            }
            catch (Exception ex)
            {
                code = 1;
                log.AppendLine("ERROR: " + ex.Message);
            }

            string text = log.ToString().TrimEnd();
            try { Console.WriteLine(text); } catch { }
            if (!string.IsNullOrEmpty(resultFile))
            {
                try { File.WriteAllText(resultFile, text, new UTF8Encoding(false)); } catch { }
            }
            return code;
        }

        [DllImport("user32.dll")]
        public static extern bool SetProcessDPIAware();

        [DllImport("user32.dll")]
        public static extern bool ReleaseCapture();

        [DllImport("user32.dll")]
        public static extern IntPtr SendMessage(IntPtr hWnd, int msg, IntPtr wParam, IntPtr lParam);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        public static extern IntPtr SendMessage(IntPtr hWnd, int msg, IntPtr wParam, string lParam);
    }

    // -----------------------------------------------------------------------
    // Game detection (Steam registry + libraryfolders.vdf)
    // -----------------------------------------------------------------------
    internal static class GameLocator
    {
        public static string Find()
        {
            List<string> roots = new List<string>();
            AddRegistry(roots, Registry.CurrentUser, @"Software\Valve\Steam", "SteamPath");
            AddRegistry(roots, Registry.LocalMachine, @"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath");
            AddRegistry(roots, Registry.LocalMachine, @"SOFTWARE\Valve\Steam", "InstallPath");

            string pf86 = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86);
            string pf = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);
            if (!string.IsNullOrEmpty(pf86)) roots.Add(Path.Combine(pf86, "Steam"));
            if (!string.IsNullOrEmpty(pf)) roots.Add(Path.Combine(pf, "Steam"));

            List<string> libraries = new List<string>();
            HashSet<string> seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

            foreach (string rawRoot in roots)
            {
                string root = NormalizeDir(rawRoot);
                if (root == null || !seen.Add(root)) continue;
                if (Directory.Exists(Path.Combine(root, "steamapps")))
                    libraries.Add(ResolvePathCase(root));

                string vdf = Path.Combine(root, "steamapps", "libraryfolders.vdf");
                if (!File.Exists(vdf)) continue;
                try
                {
                    string text = File.ReadAllText(vdf);
                    foreach (Match m in Regex.Matches(text, "\"path\"\\s+\"([^\"]+)\""))
                        AddLibrary(libraries, seen, UnescapeVdf(m.Groups[1].Value));
                    foreach (Match m in Regex.Matches(text, "^\\s*\"\\d+\"\\s+\"([^\"]+)\"", RegexOptions.Multiline))
                        AddLibrary(libraries, seen, UnescapeVdf(m.Groups[1].Value));
                }
                catch { }
            }

            // Collect every install found anywhere (Steam, GOG, App Paths,
            // uninstall entries and the usual folders) and then pick one.
            // Priority: Obscure 2, Obscure 1, Final Exam.
            List<string> candidates = new List<string>();

            string[] folders = new string[] { "Obscure2", "Obscure", "Final Exam", "Final Exam Demo" };
            List<string> commons = new List<string>();
            foreach (string lib in libraries) commons.Add(Path.Combine(lib, "steamapps", "common"));
            if (!string.IsNullOrEmpty(pf86)) commons.Add(Path.Combine(pf86, "Steam", "steamapps", "common"));

            foreach (string folder in folders)
            {
                foreach (string common in commons)
                {
                    string found = SearchCommon(common, folder);
                    if (found != null) AddGameDir(candidates, found);
                }
            }

            AddGogGames(candidates);
            AddAppPaths(candidates);
            AddUninstallLocations(candidates);
            AddCommonPaths(candidates);

            return PickByPriority(candidates);
        }

        /// <summary>Picks a candidate using Obscure 2 > Obscure 1 > Final Exam.</summary>
        private static string PickByPriority(List<string> dirs)
        {
            foreach (string exe in new string[] { "Obscure2.exe", "Obscure.exe", "final_exam.exe" })
            {
                foreach (string dir in dirs)
                {
                    if (Installer.FindFile(dir, exe) != null)
                        return ResolvePathCase(dir);
                }
            }
            return null;
        }

        private static void AddGameDir(List<string> dirs, string path)
        {
            string dir = NormalizeDir(path);
            if (dir == null || !Installer.IsGameDir(dir)) return;
            foreach (string existing in dirs)
                if (string.Equals(existing, dir, StringComparison.OrdinalIgnoreCase)) return;
            dirs.Add(dir);
        }

        // GOG Galaxy keeps the install folder in HKLM/HKCU
        // \Software\GOG.com\Games\<id>\path (32-bit view on 64-bit Windows).
        private static void AddGogGames(List<string> dirs)
        {
            RegistryKey[] roots = new RegistryKey[] { Registry.LocalMachine, Registry.CurrentUser };
            string[] subs = new string[]
            {
                @"SOFTWARE\WOW6432Node\GOG.com\Games",
                @"SOFTWARE\GOG.com\Games"
            };
            foreach (RegistryKey root in roots)
            {
                foreach (string sub in subs)
                {
                    try
                    {
                        using (RegistryKey games = root.OpenSubKey(sub))
                        {
                            if (games == null) continue;
                            foreach (string id in games.GetSubKeyNames())
                            {
                                using (RegistryKey game = games.OpenSubKey(id))
                                {
                                    if (game == null) continue;
                                    object path = game.GetValue("path");
                                    if (path != null) AddGameDir(dirs, path.ToString());
                                }
                            }
                        }
                    }
                    catch { }
                }
            }
        }

        // "App Paths" is filled by the GOG/retail installers with the full EXE
        // path, so the folder is the parent directory.
        private static void AddAppPaths(List<string> dirs)
        {
            RegistryKey[] roots = new RegistryKey[] { Registry.LocalMachine, Registry.CurrentUser };
            string[] prefixes = new string[]
            {
                @"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\",
                @"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths\"
            };
            foreach (string exe in new string[] { "Obscure2.exe", "Obscure.exe", "final_exam.exe" })
            {
                foreach (RegistryKey root in roots)
                {
                    foreach (string prefix in prefixes)
                    {
                        try
                        {
                            using (RegistryKey key = root.OpenSubKey(prefix + exe))
                            {
                                if (key == null) continue;
                                object value = key.GetValue(null);
                                if (value == null) continue;
                                string dir = Path.GetDirectoryName(value.ToString().Trim('"'));
                                if (!string.IsNullOrEmpty(dir)) AddGameDir(dirs, dir);
                            }
                        }
                        catch { }
                    }
                }
            }
        }

        // Retail/GOG uninstall entries carry InstallLocation even when the
        // game is not registered anywhere else.
        private static void AddUninstallLocations(List<string> dirs)
        {
            RegistryKey[] roots = new RegistryKey[] { Registry.LocalMachine, Registry.CurrentUser };
            string[] subs = new string[]
            {
                @"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
                @"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"
            };
            foreach (RegistryKey root in roots)
            {
                foreach (string sub in subs)
                {
                    try
                    {
                        using (RegistryKey uninstall = root.OpenSubKey(sub))
                        {
                            if (uninstall == null) continue;
                            foreach (string name in uninstall.GetSubKeyNames())
                            {
                                using (RegistryKey app = uninstall.OpenSubKey(name))
                                {
                                    if (app == null) continue;
                                    object display = app.GetValue("DisplayName");
                                    string text = display == null ? "" : display.ToString();
                                    if (text.IndexOf("Obscure", StringComparison.OrdinalIgnoreCase) < 0 &&
                                        text.IndexOf("Final Exam", StringComparison.OrdinalIgnoreCase) < 0)
                                        continue;
                                    object loc = app.GetValue("InstallLocation");
                                    if (loc != null) AddGameDir(dirs, loc.ToString().Trim('"'));
                                }
                            }
                        }
                    }
                    catch { }
                }
            }
        }

        private static void AddCommonPaths(List<string> dirs)
        {
            List<string> bases = new List<string>();
            string pf86 = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86);
            string pf = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);
            if (!string.IsNullOrEmpty(pf86))
            {
                bases.Add(pf86);
                bases.Add(Path.Combine(pf86, "Steam", "steamapps", "common"));
            }
            if (!string.IsNullOrEmpty(pf)) bases.Add(pf);
            bases.Add(@"C:\GOG Games");
            bases.Add(@"C:\Games");
            bases.Add(@"C:\Program Files\GOG Games");

            string[] names = new string[]
            {
                "Obscure2", "Obscure 2", "Obscure", "Obscure 1", "Obscure1",
                "Final Exam", "Final Exam Demo", "FinalExam"
            };
            foreach (string baseDir in bases)
                foreach (string name in names)
                    AddGameDir(dirs, Path.Combine(baseDir, name));
        }

        private static void AddLibrary(List<string> libraries, HashSet<string> seen, string path)
        {
            string lib = NormalizeDir(path);
            if (lib == null || !seen.Add(lib)) return;
            if (Directory.Exists(Path.Combine(lib, "steamapps")))
                libraries.Add(ResolvePathCase(lib));
        }

        private static void AddRegistry(List<string> roots, RegistryKey key, string sub, string name)
        {
            try
            {
                using (RegistryKey k = key.OpenSubKey(sub))
                {
                    if (k == null) return;
                    object value = k.GetValue(name);
                    if (value != null) roots.Add(value.ToString());
                }
            }
            catch { }
        }

        private static string SearchCommon(string common, string folder)
        {
            try
            {
                if (!Directory.Exists(common)) return null;
                foreach (string dir in Directory.GetDirectories(common))
                {
                    if (!string.Equals(Path.GetFileName(dir), folder, StringComparison.OrdinalIgnoreCase)) continue;
                    if (Installer.IsGameDir(dir)) return ResolvePathCase(dir);
                }
            }
            catch { }
            return null;
        }

        // Restores the real casing of every path segment (Steam stores the
        // registry path in lowercase, which looks odd in the window).
        private static string ResolvePathCase(string path)
        {
            try
            {
                string full = Path.GetFullPath(path);
                if (full.Length >= 2 && full[1] == ':')
                    full = char.ToUpperInvariant(full[0]) + full.Substring(1);

                string root = Path.GetPathRoot(full);
                string current = root;
                foreach (string part in full.Substring(root.Length).Split(new char[] { '\\' }, StringSplitOptions.RemoveEmptyEntries))
                {
                    string match = null;
                    foreach (string dir in Directory.GetDirectories(current))
                    {
                        if (string.Equals(Path.GetFileName(dir), part, StringComparison.OrdinalIgnoreCase))
                        {
                            match = dir;
                            break;
                        }
                    }
                    if (match == null) return full;
                    current = match;
                }
                return current;
            }
            catch { return path; }
        }

        private static string UnescapeVdf(string value)
        {
            return value.Replace("\\\\", "\\");
        }

        private static string NormalizeDir(string path)
        {
            if (string.IsNullOrEmpty(path)) return null;
            string p = path.Trim().Trim('"').Replace('/', '\\');
            while (p.Length > 3 && p.EndsWith("\\")) p = p.Substring(0, p.Length - 1);
            return p;
        }
    }

    // -----------------------------------------------------------------------
    // Install / uninstall core (shared by GUI and command line)
    // -----------------------------------------------------------------------
    internal static class Installer
    {
        private const string IniText =
            "; Obscure Mod Loader\r\n" +
            "enabled  = 1\r\n" +
            "log      = 1\r\n" +
            "trace    = 0\r\n" +
            "videos   = 1\r\n" +
            "textures = 1\r\n" +
            "widescreen = 0\r\n";

        /// <summary>Current `widescreen` setting of an installed game.</summary>
        public static bool GetWidescreen(string game)
        {
            string mods = FindDir(game, "~mods");
            if (mods == null) return false;
            string ini = FindFile(mods, "modloader.ini");
            if (ini == null) return false;
            try
            {
                foreach (string raw in File.ReadAllLines(ini))
                {
                    string line = raw.Trim();
                    if (line.StartsWith(";") || line.StartsWith("#")) continue;
                    int eq = line.IndexOf('=');
                    if (eq < 0) continue;
                    if (!line.Substring(0, eq).Trim().Equals("widescreen", StringComparison.OrdinalIgnoreCase))
                        continue;
                    string value = line.Substring(eq + 1).Trim();
                    return value != "0" && value != "false" && value != "no" && value != "off";
                }
            }
            catch { }
            return false;
        }

        /// <summary>Sets one key in modloader.ini, preserving the other lines.</summary>
        public static void SetIniValue(string ini, string key, string value)
        {
            List<string> lines = new List<string>();
            try { lines.AddRange(File.ReadAllLines(ini)); } catch { }
            bool found = false;
            for (int i = 0; i < lines.Count; i++)
            {
                string line = lines[i];
                string trimmed = line.Trim();
                if (trimmed.StartsWith(";") || trimmed.StartsWith("#")) continue;
                int eq = line.IndexOf('=');
                if (eq < 0) continue;
                if (!line.Substring(0, eq).Trim().Equals(key, StringComparison.OrdinalIgnoreCase))
                    continue;
                lines[i] = key + " = " + value;
                found = true;
                break;
            }
            if (!found) lines.Add(key + " = " + value);
            File.WriteAllLines(ini, lines.ToArray(), new UTF8Encoding(false));
        }

        public static bool IsGameDir(string dir)
        {
            return FindFile(dir, "Obscure2.exe") != null || FindFile(dir, "Obscure.exe") != null
                || FindFile(dir, "final_exam.exe") != null;
        }

        /// <summary>Human label of the game installed in <paramref name="dir"/>.</summary>
        public static string GameLabel(string dir)
        {
            if (FindFile(dir, "Obscure2.exe") != null) return "Obscure 2";
            if (FindFile(dir, "Obscure.exe") != null) return "Obscure 1";
            return "Final Exam";
        }

        /// <summary>Main executable of a game folder, or null.</summary>
        public static string GameExe(string dir)
        {
            return FindFile(dir, "Obscure2.exe") ?? FindFile(dir, "Obscure.exe")
                ?? FindFile(dir, "final_exam.exe");
        }

        /// <summary>
        /// True when the executable imports the given DLL (ASCII import name).
        /// </summary>
        public static bool ImportsDll(string exe, string dll)
        {
            if (string.IsNullOrEmpty(exe)) return false;
            try
            {
                byte[] haystack = File.ReadAllBytes(exe);
                byte[] needle = Encoding.ASCII.GetBytes(dll);
                for (int i = 0; i <= haystack.Length - needle.Length; i++)
                {
                    int j = 0;
                    while (j < needle.Length && haystack[i + j] == needle[j]) j++;
                    if (j == needle.Length) return true;
                }
            }
            catch { }
            return false;
        }

        /// <summary>
        /// True when the executable imports Direct3D 9 (the Steam builds).
        /// Obscure 1 and Obscure 2 are supported on both Direct3D 9 and
        /// Direct3D 8 through engine-native patches, so the widescreen option
        /// no longer depends on this check.
        /// </summary>
        public static bool UsesD3D9(string exe)
        {
            return ImportsDll(exe, "d3d9.dll");
        }

        /// <summary>True when the executable imports Direct3D 8 (retail builds).</summary>
        public static bool UsesD3D8(string exe)
        {
            return ImportsDll(exe, "d3d8.dll");
        }

        /// <summary>
        /// Give normal users write access to the ~mods folder. Installs under
        /// Program Files inherit a read-only ACL, which sends the loader's log
        /// to VirtualStore and forces the player to elevate just to drop a mod.
        /// </summary>
        public static void GrantModsWrite(string mods, StringBuilder log)
        {
            try
            {
                DirectoryInfo di = new DirectoryInfo(mods);
                DirectorySecurity security = di.GetAccessControl();
                SecurityIdentifier users = new SecurityIdentifier(WellKnownSidType.BuiltinUsersSid, null);
                security.AddAccessRule(new FileSystemAccessRule(
                    users,
                    FileSystemRights.Modify | FileSystemRights.Synchronize,
                    InheritanceFlags.ContainerInherit | InheritanceFlags.ObjectInherit,
                    PropagationFlags.None,
                    AccessControlType.Allow));
                di.SetAccessControl(security);
                log.AppendLine("Write access: all users can add mods and write the log.");
            }
            catch (Exception ex)
            {
                log.AppendLine("Write access: could not change ~mods permissions (" + ex.Message + ")");
            }
        }

        public static string FindFile(string dir, string name)
        {
            if (string.IsNullOrEmpty(dir) || !Directory.Exists(dir)) return null;
            try
            {
                foreach (string f in Directory.GetFiles(dir))
                {
                    if (string.Equals(Path.GetFileName(f), name, StringComparison.OrdinalIgnoreCase)) return f;
                }
            }
            catch { }
            return null;
        }

        public static string FindDir(string dir, string name)
        {
            if (string.IsNullOrEmpty(dir) || !Directory.Exists(dir)) return null;
            try
            {
                foreach (string d in Directory.GetDirectories(dir))
                {
                    if (string.Equals(Path.GetFileName(d), name, StringComparison.OrdinalIgnoreCase)) return d;
                }
            }
            catch { }
            return null;
        }

        public static bool IsGameRunning()
        {
            try
            {
                return Process.GetProcessesByName("Obscure2").Length > 0 ||
                       Process.GetProcessesByName("Obscure").Length > 0 ||
                       Process.GetProcessesByName("final_exam").Length > 0;
            }
            catch { return false; }
        }

        public static bool CanWrite(string dir)
        {
            try
            {
                if (string.IsNullOrEmpty(dir) || !Directory.Exists(dir)) return false;
                string probe = Path.Combine(dir, ".obscure-ml-" + Guid.NewGuid().ToString("N") + ".tmp");
                using (FileStream fs = File.Create(probe)) { fs.WriteByte(0); }
                File.Delete(probe);
                return true;
            }
            catch { return false; }
        }

        public static string FindLoaderDll()
        {
            string dir = AppDomain.CurrentDomain.BaseDirectory;
            string[] candidates = new string[]
            {
                Path.Combine(dir, "dinput8.dll"),
                Path.Combine(dir, "dist", "dinput8.dll")
            };
            foreach (string c in candidates)
                if (File.Exists(c)) return c;

            DirectoryInfo parent = Directory.GetParent(dir.TrimEnd('\\'));
            if (parent != null)
            {
                string p = Path.Combine(parent.FullName, "dist", "dinput8.dll");
                if (File.Exists(p)) return p;
            }
            throw new Exception("dinput8.dll was not found next to ObscureModLoader.exe (expected in dist\\dinput8.dll).");
        }

        /// <summary>
        /// Optional d3d8to9 wrapper bundled next to the installer, or null.
        /// </summary>
        public static string FindWrapperDll()
        {
            string dir = AppDomain.CurrentDomain.BaseDirectory;
            string[] candidates = new string[]
            {
                Path.Combine(dir, "d3d8.dll"),
                Path.Combine(dir, "dist", "d3d8.dll")
            };
            foreach (string c in candidates)
                if (File.Exists(c)) return c;

            DirectoryInfo parent = Directory.GetParent(dir.TrimEnd('\\'));
            if (parent != null)
            {
                string p = Path.Combine(parent.FullName, "dist", "d3d8.dll");
                if (File.Exists(p)) return p;
            }
            return null;
        }

        private const string WrapperMarkerSuffix = ".modloader";
        private const string WrapperBackupSuffix = ".modloader-bak";

        /// <summary>True when this tool installed the d3d8to9 wrapper here.</summary>
        public static bool IsWrapperInstalled(string game)
        {
            if (string.IsNullOrEmpty(game)) return false;
            return File.Exists(Path.Combine(game, "d3d8.dll" + WrapperMarkerSuffix));
        }

        private static void InstallWrapper(string game, StringBuilder log)
        {
            string src = FindWrapperDll();
            if (src == null)
            {
                log.AppendLine("D3D9 wrapper: d3d8.dll not found next to the installer (skipped).");
                return;
            }

            string dst = Path.Combine(game, "d3d8.dll");
            string marker = dst + WrapperMarkerSuffix;
            string backup = dst + WrapperBackupSuffix;

            if (File.Exists(dst) && !FilesEqual(src, dst) && !File.Exists(backup))
            {
                File.Copy(dst, backup, true);
                log.AppendLine("Wrapper backup: " + backup);
            }
            if (!File.Exists(dst) || !FilesEqual(src, dst))
            {
                File.Copy(src, dst, true);
                log.AppendLine("D3D9 wrapper: " + dst + " (d3d8to9)");
            }
            else
            {
                log.AppendLine("D3D9 wrapper: already in place");
            }

            File.WriteAllText(marker,
                "d3d8to9 1.9.2 (crosire) - BSD 2-Clause\r\n" +
                "https://github.com/crosire/d3d8to9\r\n",
                new UTF8Encoding(false));
        }

        private static void UninstallWrapper(string game, StringBuilder log)
        {
            string dst = Path.Combine(game, "d3d8.dll");
            string marker = dst + WrapperMarkerSuffix;
            string backup = dst + WrapperBackupSuffix;
            if (!File.Exists(marker))
            {
                if (File.Exists(dst))
                    log.AppendLine("Kept:    " + dst + " (not installed by this tool)");
                return;
            }

            string src = FindWrapperDll();
            bool ours = !File.Exists(dst) || File.Exists(backup)
                || (src != null && FilesEqual(src, dst));
            if (File.Exists(dst))
            {
                if (ours)
                {
                    File.Delete(dst);
                    log.AppendLine("Removed: " + dst);
                }
                else
                {
                    log.AppendLine("Kept:    " + dst + " (changed after install)");
                }
            }
            if (File.Exists(backup) && !File.Exists(dst))
            {
                File.Move(backup, dst);
                log.AppendLine("Restored backup: " + dst);
            }
            File.Delete(marker);
        }

        public static void Install(string game, bool? widescreen, bool? wrapper, StringBuilder log)
        {
            game = TrimDir(game);
            if (!IsGameDir(game))
                throw new Exception("Obscure.exe / Obscure2.exe / final_exam.exe was not found in \"" + game + "\".");
            if (IsGameRunning())
                throw new Exception(GameLabel(game) + " is running. Close the game before installing.");

            bool isFinalExam = FindFile(game, "final_exam.exe") != null;

            string dll = FindLoaderDll();
            string target = FindFile(game, "dinput8.dll");
            if (target == null) target = Path.Combine(game, "dinput8.dll");

            bool skipCopy = string.Equals(Path.GetFullPath(dll), Path.GetFullPath(target), StringComparison.OrdinalIgnoreCase);
            if (File.Exists(target) && !skipCopy && !FilesEqual(dll, target))
            {
                string backup = target + ".bak";
                File.Copy(target, backup, true);
                log.AppendLine("Backup: " + backup);
            }
            if (!skipCopy)
            {
                File.Copy(dll, target, true);
                log.AppendLine("DLL:    " + target);
            }
            else
            {
                log.AppendLine("DLL:    " + target + " (already in place)");
            }

            string mods = FindDir(game, "~mods");
            if (mods == null)
            {
                mods = Path.Combine(game, "~mods");
                Directory.CreateDirectory(mods);
            }
            log.AppendLine("Mods:   " + mods);
            GrantModsWrite(mods, log);

            string ini = FindFile(mods, "modloader.ini");
            if (ini == null)
            {
                ini = Path.Combine(mods, "modloader.ini");
                File.WriteAllText(ini, IniText, new UTF8Encoding(false));
                log.AppendLine("Config: " + ini);
            }

            // Obscure 1 and Obscure 2 are supported on both the Steam
            // (Direct3D 9) and retail (Direct3D 8) builds: every known PC
            // build has an engine patch profile, and the Direct3D 8 builds
            // also get the inline Direct3DCreate8 hook. Final Exam has no
            // widescreen profile. Without an explicit value (command line)
            // keep the ini setting.
            bool wide = widescreen ?? GetWidescreen(game);
            bool isObscure1 = FindFile(game, "Obscure.exe") != null;
            bool wideCapable = !isFinalExam;
            if (!wideCapable)
            {
                wide = false;
                if (widescreen == true)
                    log.AppendLine("Widescreen: not available for this build.");
            }
            if (!isFinalExam)
            {
                SetIniValue(ini, "widescreen", wide ? "1" : "0");
                log.AppendLine("Widescreen fix: " + (wide ? "on (16:9)" : "off"));
            }

            // The retail Direct3D 8 builds of Obscure 1 present through the
            // legacy d3d8thk path, which stutters on modern Windows. The
            // optional d3d8to9 wrapper (crosire, BSD 2-Clause) converts the
            // D3D8 calls to D3D9 at runtime. It is only copied for the
            // Direct3D 8 Obscure 1 build; Steam builds already import D3D9.
            bool d3d8Retail = isObscure1 && UsesD3D8(GameExe(game));
            if (wrapper == true && !d3d8Retail)
                log.AppendLine("D3D9 wrapper: not needed for this build.");
            if (d3d8Retail && (wrapper ?? true))
                InstallWrapper(game, log);

            log.AppendLine();
            log.AppendLine("Installed successfully.");
            log.AppendLine("Each subfolder of the ~mods folder is a mod. Restart the game");
            log.AppendLine("after adding or removing mods.");
        }

        public static void Uninstall(string game, bool removeMods, StringBuilder log)
        {
            game = TrimDir(game);
            if (!IsGameDir(game))
                throw new Exception("Obscure.exe / Obscure2.exe / final_exam.exe was not found in \"" + game + "\".");
            if (IsGameRunning())
                throw new Exception(GameLabel(game) + " is running. Close the game before uninstalling.");

            string dll = FindFile(game, "dinput8.dll");
            string backup = Path.Combine(game, "dinput8.dll.bak");
            if (dll != null)
            {
                File.Delete(dll);
                log.AppendLine("Removed: " + dll);
                if (File.Exists(backup))
                {
                    File.Move(backup, dll);
                    log.AppendLine("Restored backup: " + dll);
                }
            }
            else
            {
                log.AppendLine("dinput8.dll was not installed (nothing to remove).");
                if (File.Exists(backup))
                {
                    string restored = Path.Combine(game, "dinput8.dll");
                    File.Move(backup, restored);
                    log.AppendLine("Restored backup: " + restored);
                }
            }

            UninstallWrapper(game, log);

            string mods = FindDir(game, "~mods");
            if (mods == null)
            {
                log.AppendLine("The ~mods folder does not exist.");
            }
            else if (removeMods)
            {
                Directory.Delete(mods, true);
                log.AppendLine("Removed: " + mods);
            }
            else
            {
                log.AppendLine("Kept:    " + mods + " (your mods are safe)");
            }

            log.AppendLine();
            log.AppendLine("Uninstalled.");
        }

        public static string TrimDir(string dir)
        {
            if (string.IsNullOrEmpty(dir)) return dir;
            string d = dir.Trim().Trim('"');
            while (d.Length > 3 && d.EndsWith("\\")) d = d.Substring(0, d.Length - 1);
            return d;
        }

        private static bool FilesEqual(string a, string b)
        {
            try
            {
                FileInfo fa = new FileInfo(a);
                FileInfo fb = new FileInfo(b);
                if (fa.Length != fb.Length) return false;
                byte[] ba = File.ReadAllBytes(a);
                byte[] bb = File.ReadAllBytes(b);
                for (int i = 0; i < ba.Length; i++)
                    if (ba[i] != bb[i]) return false;
                return true;
            }
            catch { return false; }
        }
    }

    // -----------------------------------------------------------------------
    // GUI
    // -----------------------------------------------------------------------
    internal sealed class InstallerForm : Form
    {
        private readonly double scale;
        private readonly Color colBg = Color.FromArgb(255, 8, 9, 11);
        private readonly Color colText = Color.FromArgb(255, 236, 236, 238);
        private readonly Color colMuted = Color.FromArgb(255, 146, 150, 154);
        private readonly Color colDim = Color.FromArgb(255, 104, 108, 112);
        private readonly Color colAccent = Color.FromArgb(255, 168, 30, 34);
        private readonly Color colAccent2 = Color.FromArgb(255, 198, 48, 46);
        private readonly Color colAccentDk = Color.FromArgb(255, 128, 22, 26);
        private readonly Color colGold = Color.FromArgb(255, 198, 164, 104);
        private readonly Color colOk = Color.FromArgb(255, 122, 200, 140);
        private readonly Color colErr = Color.FromArgb(255, 222, 96, 92);
        private readonly Color colField = Color.FromArgb(255, 13, 15, 17);
        private readonly Color colBorder = Color.FromArgb(255, 38, 42, 46);
        private readonly Color colGhost = Color.FromArgb(255, 22, 24, 27);
        private readonly Color colGhostHov = Color.FromArgb(255, 34, 37, 41);
        private readonly Color colLogBg = Color.FromArgb(255, 7, 8, 10);

        private readonly Font fontTitle;
        private readonly Font fontSubtitle;
        private readonly Font fontTag;
        private readonly Font fontLabel;
        private readonly Font fontStatus;
        private readonly Font fontButton;
        private readonly Font fontField;
        private readonly Font fontSmall;
        private readonly Font fontLog;
        private readonly Font fontVersion;

        private Bitmap background;
        private string backgroundKind;

        private readonly TextBox txtPath;
        private readonly TextBox txtLog;
        private readonly Button btnBrowse;
        private readonly Button btnInstall;
        private readonly Button btnUninstall;
        private readonly Button btnMods;
        private readonly CheckBox chkRemove;
        private readonly CheckBox chkWide;
        private readonly CheckBox chkWrap;
        private readonly Button btnWrapToggle;
        private readonly Label lblWrapInfo;
        private readonly ToolTip tips;
        private Panel logPanel;
        private bool wrapExpanded;

        private readonly Rectangle closeZone;
        private readonly Rectangle linkZone;
        private bool closeHover;
        private bool linkHover;

        private string statusText = "";
        private Color statusColor;
        /// <summary>Folder found by the auto-detection, used only as the
        /// starting point of the Browse dialog. The path field always starts
        /// empty so the window never looks like it is tied to one game.</summary>
        private readonly string detectedGame;
        private Rectangle pathPanelRect;
        private Rectangle logPanelRect;

        public InstallerForm(string initialGame, string screenshot)
        {
            using (Graphics g = Graphics.FromHwnd(IntPtr.Zero)) scale = g.DpiX / 96.0;

            colBg = Color.FromArgb(255, 8, 9, 11);
            colText = Color.FromArgb(255, 236, 236, 238);
            colMuted = Color.FromArgb(255, 146, 150, 154);
            colDim = Color.FromArgb(255, 104, 108, 112);
            colAccent = Color.FromArgb(255, 168, 30, 34);
            colAccent2 = Color.FromArgb(255, 198, 48, 46);
            colAccentDk = Color.FromArgb(255, 128, 22, 26);
            colGold = Color.FromArgb(255, 198, 164, 104);
            colOk = Color.FromArgb(255, 122, 200, 140);
            colErr = Color.FromArgb(255, 222, 96, 92);
            colField = Color.FromArgb(255, 13, 15, 17);
            colBorder = Color.FromArgb(255, 38, 42, 46);
            colGhost = Color.FromArgb(255, 22, 24, 27);
            colGhostHov = Color.FromArgb(255, 34, 37, 41);
            colLogBg = Color.FromArgb(255, 7, 8, 10);

            fontTitle = new Font(PickTitleFamily(), S(46), FontStyle.Regular, GraphicsUnit.Pixel);
            fontSubtitle = MakeFont("Segoe UI", 13, FontStyle.Bold);
            fontTag = MakeFont("Segoe UI", 12, FontStyle.Regular);
            fontLabel = MakeFont("Segoe UI", 10, FontStyle.Bold);
            fontStatus = MakeFont("Segoe UI", 12, FontStyle.Regular);
            fontButton = MakeFont("Segoe UI", 14, FontStyle.Bold);
            fontField = MakeFont("Segoe UI", 14, FontStyle.Regular);
            fontSmall = MakeFont("Segoe UI", 12, FontStyle.Regular);
            fontLog = MakeFont("Consolas", 12, FontStyle.Regular);
            fontVersion = MakeFont("Segoe UI", 10, FontStyle.Regular);
            statusColor = colMuted;

            Text = "Obscure Mod Loader";
            FormBorderStyle = FormBorderStyle.None;
            StartPosition = FormStartPosition.CenterScreen;
            ClientSize = new Size(S(900), S(566));
            BackColor = colBg;
            KeyPreview = true;
            AllowDrop = true;
            ShowInTaskbar = true;
            DoubleBuffered = true;

            closeZone = new Rectangle(S(852), S(14), S(30), S(30));
            linkZone = new Rectangle(S(56), S(520), S(330), S(24));
            pathPanelRect = new Rectangle(S(58), S(238), S(620), S(40));
            logPanelRect = new Rectangle(S(58), S(414), S(784), S(100));

            background = LoadBackground(null);
            backgroundKind = null;

            Panel pathPanel = new Panel();
            pathPanel.SetBounds(pathPanelRect.X, pathPanelRect.Y, pathPanelRect.Width, pathPanelRect.Height);
            pathPanel.BackColor = colField;
            pathPanel.Paint += delegate(object s, PaintEventArgs e)
            {
                using (Pen p = new Pen(colBorder, 1))
                    e.Graphics.DrawRectangle(p, 0, 0, pathPanel.Width - 1, pathPanel.Height - 1);
            };

            txtPath = new TextBox();
            txtPath.BorderStyle = BorderStyle.None;
            txtPath.BackColor = colField;
            txtPath.ForeColor = colText;
            txtPath.Font = fontField;
            txtPath.AutoSize = false;
            txtPath.SetBounds(S(12), S(9), S(596), S(22));
            pathPanel.Controls.Add(txtPath);

            btnBrowse = MakeButton("Browse...", S(686), S(238), S(112), S(40), false);
            btnBrowse.Font = MakeFont("Segoe UI", 12, FontStyle.Regular);
            btnInstall = MakeButton("INSTALL", S(58), S(330), S(190), S(48), true);
            btnUninstall = MakeButton("Uninstall", S(256), S(330), S(168), S(48), false);
            btnMods = MakeButton("Open ~mods", S(432), S(330), S(160), S(48), false);
            btnMods.Font = MakeFont("Segoe UI", 13, FontStyle.Bold);

            chkRemove = new CheckBox();
            chkRemove.Text = "also delete the ~mods folder (all mods)";
            chkRemove.SetBounds(S(58), S(392), S(400), S(22));
            chkRemove.FlatStyle = FlatStyle.Flat;
            chkRemove.BackColor = colBg;
            chkRemove.ForeColor = colMuted;
            chkRemove.Font = MakeFont("Segoe UI", 12, FontStyle.Regular);
            chkRemove.Cursor = Cursors.Hand;

            chkWide = new CheckBox();
            chkWide.Text = "Widescreen fix (16:9)";
            chkWide.SetBounds(S(470), S(392), S(186), S(22));
            chkWide.FlatStyle = FlatStyle.Flat;
            chkWide.BackColor = colBg;
            chkWide.ForeColor = colMuted;
            chkWide.Font = MakeFont("Segoe UI", 12, FontStyle.Regular);
            chkWide.Cursor = Cursors.Hand;

            btnWrapToggle = new Button();
            btnWrapToggle.FlatStyle = FlatStyle.Flat;
            btnWrapToggle.FlatAppearance.BorderSize = 0;
            btnWrapToggle.BackColor = colBg;
            btnWrapToggle.SetBounds(S(656), S(389), S(26), S(26));
            btnWrapToggle.Cursor = Cursors.Hand;
            btnWrapToggle.TabStop = false;
            btnWrapToggle.Text = "";
            btnWrapToggle.Paint += delegate(object s, PaintEventArgs e)
            {
                e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
                float cx = btnWrapToggle.Width / 2f;
                float cy = btnWrapToggle.Height / 2f;
                float r = S(4.5);
                PointF[] tri;
                if (wrapExpanded)
                {
                    tri = new PointF[] {
                        new PointF(cx - r, cy - r / 2f),
                        new PointF(cx + r, cy - r / 2f),
                        new PointF(cx, cy + r) };
                }
                else
                {
                    tri = new PointF[] {
                        new PointF(cx - r / 2f, cy - r),
                        new PointF(cx - r / 2f, cy + r),
                        new PointF(cx + r, cy) };
                }
                using (SolidBrush b = new SolidBrush(colMuted))
                    e.Graphics.FillPolygon(b, tri);
            };
            btnWrapToggle.Click += delegate(object s, EventArgs e)
            {
                SetWrapExpanded(!wrapExpanded);
            };

            lblWrapInfo = new Label();
            lblWrapInfo.SetBounds(S(684), S(391), S(22), S(22));
            lblWrapInfo.BackColor = colBg;
            lblWrapInfo.Cursor = Cursors.Help;
            lblWrapInfo.Paint += delegate(object s, PaintEventArgs e)
            {
                e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
                int w = lblWrapInfo.Width;
                int h = lblWrapInfo.Height;
                using (Pen p = new Pen(colDim, 1.2f))
                    e.Graphics.DrawEllipse(p, 1f, 1f, w - 3f, h - 3f);
                TextRenderer.DrawText(e.Graphics, "i", fontLabel,
                    new Rectangle(0, 0, w, h), colDim,
                    TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter);
            };

            chkWrap = new CheckBox();
            chkWrap.Text = "D3D8 -> D3D9 wrapper";
            chkWrap.SetBounds(S(470), S(414), S(240), S(22));
            chkWrap.FlatStyle = FlatStyle.Flat;
            chkWrap.BackColor = colBg;
            chkWrap.ForeColor = colMuted;
            chkWrap.Font = MakeFont("Segoe UI", 12, FontStyle.Regular);
            chkWrap.Cursor = Cursors.Hand;

            tips = new ToolTip();
            const string wrapTip =
                "Optional d3d8to9 (crosire, BSD 2-Clause): converts the " +
                "Direct3D 8 calls of this build to Direct3D 9 and fixes the " +
                "stutter of the retail build. It is not part of the " +
                "widescreen fix and the Steam build does not need it.";
            tips.SetToolTip(btnWrapToggle, wrapTip);
            tips.SetToolTip(lblWrapInfo, wrapTip);
            tips.SetToolTip(chkWrap, wrapTip);

            logPanel = new Panel();
            logPanel.SetBounds(logPanelRect.X, logPanelRect.Y, logPanelRect.Width, logPanelRect.Height);
            logPanel.BackColor = colLogBg;
            logPanel.Paint += delegate(object s, PaintEventArgs e)
            {
                using (Pen p = new Pen(colBorder, 1))
                    e.Graphics.DrawRectangle(p, 0, 0, logPanel.Width - 1, logPanel.Height - 1);
            };

            txtLog = new TextBox();
            txtLog.Multiline = true;
            txtLog.ReadOnly = true;
            txtLog.WordWrap = true;
            txtLog.BorderStyle = BorderStyle.None;
            txtLog.BackColor = colLogBg;
            txtLog.ForeColor = Color.FromArgb(255, 132, 158, 148);
            txtLog.Font = fontLog;
            txtLog.ScrollBars = ScrollBars.None;
            txtLog.SetBounds(S(9), S(7), S(766), S(84));
            logPanel.Controls.Add(txtLog);

            Controls.AddRange(new Control[] { pathPanel, btnBrowse, btnInstall, btnUninstall, btnMods, chkRemove, chkWide, btnWrapToggle, lblWrapInfo, chkWrap, logPanel });
            SetWrapExpanded(false);

            // Vista+ hint shown inside the empty path field (ignored on XP).
            Program.SendMessage(txtPath.Handle, 0x1501, (IntPtr)1,
                "Game folder (e.g. C:\\Program Files\\Obscure)");

            Paint += FormPaint;
            MouseMove += FormMouseMove;
            MouseDown += FormMouseDown;
            KeyDown += delegate(object s, KeyEventArgs e)
            {
                if (e.KeyCode == Keys.Escape) Close();
            };
            DragEnter += delegate(object s, DragEventArgs e)
            {
                if (e.Data.GetDataPresent(DataFormats.FileDrop)) e.Effect = DragDropEffects.Copy;
            };
            DragDrop += delegate(object s, DragEventArgs e)
            {
                string[] items = e.Data.GetData(DataFormats.FileDrop) as string[];
                if (items == null || items.Length == 0) return;
                string path = items[0];
                if (File.Exists(path)) path = Path.GetDirectoryName(path);
                if (!string.IsNullOrEmpty(path))
                {
                    txtPath.Text = path;
                    UpdateState();
                }
            };
            FormClosed += delegate(object s, FormClosedEventArgs e)
            {
                if (background != null) background.Dispose();
                fontTitle.Dispose();
                fontSubtitle.Dispose();
                fontTag.Dispose();
                fontLabel.Dispose();
                fontStatus.Dispose();
                fontButton.Dispose();
                fontField.Dispose();
                fontSmall.Dispose();
                fontLog.Dispose();
                fontVersion.Dispose();
            };

            btnBrowse.Click += delegate(object s, EventArgs e)
            {
                using (FolderBrowserDialog dialog = new FolderBrowserDialog())
                {
                    dialog.Description = "Select the game folder (the one with Obscure.exe, Obscure2.exe or final_exam.exe)";
                    dialog.ShowNewFolderButton = false;
                    string current = txtPath.Text.Trim();
                    if (current.Length > 0 && Directory.Exists(current)) dialog.SelectedPath = current;
                    else if (!string.IsNullOrEmpty(detectedGame) && Directory.Exists(detectedGame))
                        dialog.SelectedPath = detectedGame;
                    if (dialog.ShowDialog(this) == DialogResult.OK)
                    {
                        txtPath.Text = dialog.SelectedPath;
                        UpdateState();
                    }
                }
            };

            btnInstall.Click += delegate(object s, EventArgs e) { RunAction(true); };
            btnUninstall.Click += delegate(object s, EventArgs e) { RunAction(false); };

            btnMods.Click += delegate(object s, EventArgs e)
            {
                string mods = Installer.FindDir(txtPath.Text.Trim(), "~mods");
                if (mods != null)
                {
                    ProcessStartInfo psi = new ProcessStartInfo("explorer.exe", "\"" + mods + "\"");
                    psi.UseShellExecute = true;
                    Process.Start(psi);
                }
                else
                {
                    SetLog("The ~mods folder does not exist yet.\r\nInstall the loader first.");
                }
            };

            txtPath.TextChanged += delegate(object s, EventArgs e) { UpdateState(); };

            // The window must not start with a game path filled in: all three
            // games are supported, so showing one of them (whichever the
            // detection happened to find first) would look like a hardcoded
            // path. The field starts empty with a hint; the detection result is
            // only used to open Browse... in the right folder.
            detectedGame = string.IsNullOrEmpty(initialGame) ? GameLocator.Find() : null;
            txtPath.Text = initialGame ?? "";
            txtPath.SelectionStart = txtPath.Text.Length;
            txtPath.SelectionLength = 0;
            UpdateState();

            if (!string.IsNullOrEmpty(initialGame) && Installer.IsGameDir(initialGame))
                SetLog("Game folder:\r\n" + initialGame + "\r\n\r\nClick INSTALL.");
            else
                SetLog("Select the game folder: Browse..., drop it here, or paste the path.");

            if (!string.IsNullOrEmpty(screenshot))
                SetupScreenshot(screenshot);
        }

        private int S(double value)
        {
            return (int)Math.Round(value * scale);
        }

        private Font MakeFont(string family, double px, FontStyle style)
        {
            return new Font(family, S(px), style, GraphicsUnit.Pixel);
        }

        private static FontFamily PickTitleFamily()
        {
            foreach (string name in new string[] { "Palatino Linotype", "Georgia", "Segoe UI" })
            {
                try { return new FontFamily(name); } catch { }
            }
            return FontFamily.GenericSerif;
        }

        private Bitmap LoadBackground(string kind)
        {
            string resource = "Default.png";
            if (kind == "obscure1") resource = "Obscure1.png";
            else if (kind == "obscure2") resource = "Background.jpg";
            else if (kind == "finalexam") resource = "FinalExam.png";

            try
            {
                using (Stream stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(resource))
                {
                    if (stream == null) return null;
                    using (Image raw = Image.FromStream(stream))
                        return new Bitmap(raw);
                }
            }
            catch { return null; }
        }

        /// <summary>Game profile of a folder, or null when it is not a game.</summary>
        private static string GameKindOf(string path)
        {
            if (Installer.FindFile(path, "Obscure2.exe") != null) return "obscure2";
            if (Installer.FindFile(path, "Obscure.exe") != null) return "obscure1";
            if (Installer.FindFile(path, "final_exam.exe") != null) return "finalexam";
            return null;
        }

        private void UpdateBackground(string kind)
        {
            if (kind == backgroundKind) return;
            Bitmap next = LoadBackground(kind);
            if (next == null && kind != null) next = LoadBackground(null);
            Bitmap old = background;
            background = next;
            backgroundKind = kind;
            if (old != null) old.Dispose();
        }

        private void FormPaint(object sender, PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.InterpolationMode = InterpolationMode.HighQualityBicubic;
            g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;

            Size cs = ClientSize;
            if (background != null) DrawCover(g, background, cs);
            else g.Clear(colBg);

            Rectangle full = new Rectangle(0, 0, cs.Width, cs.Height);
            using (LinearGradientBrush overlay = new LinearGradientBrush(
                full,
                Color.FromArgb(255, 6, 7, 9),
                Color.FromArgb(255, 6, 7, 9),
                0.0f))
            {
                ColorBlend blend = new ColorBlend(3);
                blend.Colors = new Color[]
                {
                    Color.FromArgb(246, 6, 7, 9),
                    Color.FromArgb(186, 6, 7, 9),
                    Color.FromArgb(52, 6, 7, 9)
                };
                blend.Positions = new float[] { 0.0f, 0.55f, 1.0f };
                overlay.InterpolationColors = blend;
                g.FillRectangle(overlay, full);
            }

            Rectangle bottomRect = new Rectangle(0, (int)(cs.Height * 0.55), cs.Width, (int)(cs.Height * 0.45));
            using (LinearGradientBrush bottom = new LinearGradientBrush(
                bottomRect,
                Color.FromArgb(0, 4, 5, 7),
                Color.FromArgb(232, 4, 5, 7),
                90.0f))
            {
                g.FillRectangle(bottom, bottomRect);
            }

            using (Pen frame = new Pen(colBorder, 1))
                g.DrawRectangle(frame, 0, 0, cs.Width - 1, cs.Height - 1);

            using (SolidBrush bar = new SolidBrush(colAccent))
                g.FillRectangle(bar, S(36), S(44), S(4), S(92));

            using (SolidBrush white = new SolidBrush(colText))
                DrawSpaced(g, "OBSCURE", fontTitle, white, S(56), S(38), S(7));

            using (SolidBrush gold = new SolidBrush(colGold))
                DrawSpaced(g, "1, 2 & FINAL EXAM MOD LOADER", fontSubtitle, gold, S(58), S(102), S(4));

            using (SolidBrush muted = new SolidBrush(colMuted))
                g.DrawString("load mods without repacking the .hvp", fontTag, muted, (float)S(58), (float)S(128));

            using (SolidBrush dim = new SolidBrush(colDim))
                DrawSpaced(g, "GAME FOLDER", fontLabel, dim, S(58), S(216), S(2));

            using (SolidBrush statusBrush = new SolidBrush(statusColor))
                g.DrawString(statusText, fontStatus, statusBrush, (float)S(58), (float)S(292));

            if (closeHover)
            {
                using (SolidBrush hb = new SolidBrush(Color.FromArgb(255, 120, 24, 26)))
                    g.FillRectangle(hb, closeZone);
            }
            using (Pen cp = new Pen(closeHover ? Color.White : colDim, 1.7f))
            {
                int x0 = closeZone.X + S(9);
                int y0 = closeZone.Y + S(9);
                int x1 = closeZone.Right - S(9);
                int y1 = closeZone.Bottom - S(9);
                g.DrawLine(cp, x0, y0, x1, y1);
                g.DrawLine(cp, x1, y0, x0, y1);
            }

            using (SolidBrush lb = new SolidBrush(linkHover ? colText : colDim))
                g.DrawString("github.com/Kapie77/Obscure-ModLoader", fontVersion, lb, (float)S(56), (float)S(524));

            using (SolidBrush vb = new SolidBrush(colDim))
            {
                float vw = g.MeasureString(Program.Version, fontVersion).Width;
                g.DrawString(Program.Version, fontVersion, vb, (float)(cs.Width - S(40) - vw), (float)S(524));
            }
        }

        private static void DrawCover(Graphics g, Image img, Size size)
        {
            double sc = Math.Max((double)size.Width / img.Width, (double)size.Height / img.Height);
            int dw = (int)(img.Width * sc);
            int dh = (int)(img.Height * sc);
            int dx = (size.Width - dw) / 2;
            int dy = (size.Height - dh) / 2;
            g.DrawImage(img, dx, dy, dw, dh);
        }

        private static void DrawSpaced(Graphics g, string text, Font font, Brush brush, double x, double y, double spacing)
        {
            StringFormat fmt = StringFormat.GenericTypographic;
            fmt.FormatFlags = StringFormatFlags.NoWrap | StringFormatFlags.MeasureTrailingSpaces;
            double cx = x;
            foreach (char c in text.ToCharArray())
            {
                string piece = c.ToString();
                g.DrawString(piece, font, brush, (float)cx, (float)y, fmt);
                cx += g.MeasureString(piece, font, new PointF(0, 0), fmt).Width + spacing;
            }
        }

        private Button MakeButton(string text, int x, int y, int w, int h, bool accent)
        {
            Button b = new Button();
            b.Text = text;
            b.SetBounds(x, y, w, h);
            b.FlatStyle = FlatStyle.Flat;
            b.Font = fontButton;
            b.Cursor = Cursors.Hand;
            b.UseVisualStyleBackColor = false;
            if (accent)
            {
                b.BackColor = colAccent;
                b.ForeColor = Color.White;
                b.FlatAppearance.BorderSize = 0;
                b.FlatAppearance.MouseOverBackColor = colAccent2;
                b.FlatAppearance.MouseDownBackColor = colAccentDk;
            }
            else
            {
                b.BackColor = colGhost;
                b.ForeColor = colText;
                b.FlatAppearance.BorderSize = 1;
                b.FlatAppearance.BorderColor = colBorder;
                b.FlatAppearance.MouseOverBackColor = colGhostHov;
                b.FlatAppearance.MouseDownBackColor = colGhostHov;
            }
            return b;
        }

        private void UpdateState()
        {
            string path = txtPath.Text.Trim();
            bool hasExe = Installer.IsGameDir(path);
            bool installed = hasExe && Installer.FindFile(path, "dinput8.dll") != null;

            if (path.Length == 0)
            {
                statusText = "Choose the game folder.";
                statusColor = colMuted;
            }
            else if (!hasExe)
            {
                statusText = "X Obscure.exe / Obscure2.exe / final_exam.exe was not found in that folder.";
                statusColor = colErr;
            }
            else if (installed)
            {
                statusText = "OK Mod loader installed (dinput8.dll present).";
                statusColor = colOk;
            }
            else
            {
                statusText = "OK Folder looks good, ready to install.";
                statusColor = colGold;
            }

            btnInstall.Enabled = hasExe;
            btnUninstall.Enabled = hasExe && installed;
            btnMods.Enabled = hasExe;
            chkRemove.Enabled = hasExe;

            string kind = GameKindOf(path);
            bool wideAvailable = hasExe && kind != null && kind != "finalexam";
            chkWide.Enabled = wideAvailable;
            if (wideAvailable)
            {
                bool wide = Installer.GetWidescreen(path);
                if (chkWide.Checked != wide) chkWide.Checked = wide;
            }
            else
            {
                chkWide.Checked = false;
            }

            // The wrapper only makes sense for the Direct3D 8 builds of
            // Obscure 1; the Steam build already imports D3D9.
            bool wrapAvailable = hasExe && kind == "obscure1"
                && Installer.UsesD3D8(Installer.GameExe(path));
            btnWrapToggle.Visible = wrapAvailable;
            lblWrapInfo.Visible = wrapAvailable;
            chkWrap.Enabled = wrapAvailable;
            if (wrapAvailable)
            {
                bool have = Installer.IsWrapperInstalled(path);
                if (chkWrap.Checked != have) chkWrap.Checked = have;
                if (have) SetWrapExpanded(true);
            }
            else
            {
                chkWrap.Checked = false;
                SetWrapExpanded(false);
            }

            UpdateBackground(kind);
            Invalidate();
        }

        private void SetLog(string text)
        {
            string[] lines = text.Replace("\r\n", "\n").Split('\n');
            List<string> kept = new List<string>();
            foreach (string line in lines)
                if (line.Trim().Length > 0) kept.Add(line.TrimEnd());
            if (kept.Count > 7) kept = kept.GetRange(kept.Count - 7, 7);

            StringBuilder sb = new StringBuilder();
            for (int i = 0; i < kept.Count; i++)
            {
                if (i > 0) sb.Append("\r\n");
                sb.Append(kept[i]);
            }
            txtLog.Text = sb.ToString();
            txtLog.SelectionStart = txtLog.Text.Length;
            txtLog.SelectionLength = 0;
        }

        /// <summary>
        /// Collapse or reveal the optional Direct3D 8 wrapper below the
        /// widescreen option. The wrapper row takes the space of the top of
        /// the log panel, which moves down (and gets shorter) while open.
        /// </summary>
        private void SetWrapExpanded(bool expanded)
        {
            wrapExpanded = expanded;
            btnWrapToggle.Invalidate();
            chkWrap.Visible = expanded;

            int logY = expanded ? 440 : 414;
            int logH = expanded ? 74 : 100;
            logPanelRect = new Rectangle(S(58), S(logY), S(784), S(logH));
            logPanel.SetBounds(logPanelRect.X, logPanelRect.Y,
                logPanelRect.Width, logPanelRect.Height);
            txtLog.SetBounds(S(9), S(7), S(766), S(logH - 16));
        }

        private void SetBusy(bool busy)
        {
            foreach (Control c in new Control[] { btnInstall, btnUninstall, btnMods, btnBrowse, chkRemove, chkWide, chkWrap, btnWrapToggle })
                c.Enabled = !busy;
            Cursor = busy ? Cursors.WaitCursor : Cursors.Default;
            if (busy)
            {
                statusText = "Working...";
                statusColor = colGold;
                Invalidate();
                Application.DoEvents();
            }
        }

        private void RunAction(bool install)
        {
            string path = Installer.TrimDir(txtPath.Text);
            if (!Installer.IsGameDir(path)) return;

            bool removeMods = chkRemove.Checked;
            bool widescreen = chkWide.Checked;
            bool wrapper = chkWrap.Enabled && chkWrap.Checked;
            if (!install && removeMods)
            {
                DialogResult answer = MessageBox.Show(
                    "This will delete the ~mods folder and ALL installed mods. Continue?",
                    "Obscure Mod Loader",
                    MessageBoxButtons.YesNo,
                    MessageBoxIcon.Warning);
                if (answer != DialogResult.Yes) return;
            }

            SetBusy(true);
            int code = 0;
            string log = "";

            try
            {
                if (Installer.CanWrite(path))
                {
                    StringBuilder sb = new StringBuilder();
                    if (install) Installer.Install(path, widescreen, wrapper, sb);
                    else Installer.Uninstall(path, removeMods, sb);
                    log = sb.ToString();
                }
                else
                {
                    code = RunElevated(install, path, removeMods, widescreen, wrapper, out log);
                }
            }
            catch (Exception ex)
            {
                code = 1;
                log = "ERROR: " + ex.Message;
            }

            if (!IsDisposed)
            {
                SetLog(log);
                if (code == 1223)
                {
                    statusText = "X Administrator permission was cancelled.";
                    statusColor = colErr;
                }
                else if (code != 0)
                {
                    statusText = install ? "X Install failed. See the log." : "X Uninstall failed. See the log.";
                    statusColor = colErr;
                }
                SetBusy(false);
                UpdateState();
            }
        }

        private int RunElevated(bool install, string path, bool removeMods, bool widescreen, bool wrapper, out string log)
        {
            string result = Path.Combine(Path.GetTempPath(), "obscure-ml-" + Guid.NewGuid().ToString("N") + ".txt");
            StringBuilder args = new StringBuilder();
            args.Append(install ? "--install" : "--uninstall");
            args.Append(" --game-path \"").Append(path).Append("\"");
            if (!install && removeMods) args.Append(" --remove-mods");
            if (install)
            {
                args.Append(widescreen ? " --widescreen" : " --no-widescreen");
                args.Append(wrapper ? " --wrapper" : " --no-wrapper");
            }
            args.Append(" --result \"").Append(result).Append("\"");

            ProcessStartInfo psi = new ProcessStartInfo(Application.ExecutablePath, args.ToString());
            psi.UseShellExecute = true;
            psi.Verb = "runas";
            psi.WorkingDirectory = AppDomain.CurrentDomain.BaseDirectory;

            int code;
            try
            {
                using (Process p = Process.Start(psi))
                {
                    while (!p.HasExited)
                    {
                        Application.DoEvents();
                        Thread.Sleep(50);
                    }
                    code = p.ExitCode;
                }
            }
            catch (System.ComponentModel.Win32Exception)
            {
                code = 1223;
            }

            log = "";
            try
            {
                if (File.Exists(result)) log = File.ReadAllText(result).Trim();
            }
            catch { }
            try { if (File.Exists(result)) File.Delete(result); } catch { }

            if (log.Length == 0)
                log = code == 1223
                    ? "Administrator permission was cancelled."
                    : "The installer did not return any output.";
            return code;
        }

        private void FormMouseMove(object sender, MouseEventArgs e)
        {
            bool c = closeZone.Contains(e.Location);
            bool l = linkZone.Contains(e.Location);
            if (c != closeHover || l != linkHover)
            {
                closeHover = c;
                linkHover = l;
                Invalidate();
            }
            Cursor = (c || l) ? Cursors.Hand : Cursors.Default;
        }

        private void FormMouseDown(object sender, MouseEventArgs e)
        {
            if (closeZone.Contains(e.Location)) { Close(); return; }
            if (linkZone.Contains(e.Location)) { Process.Start("https://github.com/Kapie77/Obscure-ModLoader"); return; }
            if (e.Button == MouseButtons.Left)
            {
                Program.ReleaseCapture();
                Program.SendMessage(Handle, 0xA1, (IntPtr)2, IntPtr.Zero);
            }
        }

        private void SetupScreenshot(string file)
        {
            // The documentation screenshot shows the expanded wrapper option.
            if (chkWrap.Enabled) SetWrapExpanded(true);

            System.Windows.Forms.Timer timer = new System.Windows.Forms.Timer();
            timer.Interval = 900;
            timer.Tick += delegate(object s, EventArgs e)
            {
                timer.Stop();
                timer.Dispose();
                using (Bitmap bmp = new Bitmap(Width, Height))
                {
                    DrawToBitmap(bmp, new Rectangle(0, 0, Width, Height));
                    bmp.Save(file, ImageFormat.Png);
                }
                Close();
            };
            Shown += delegate(object s, EventArgs e) { timer.Start(); };
        }
    }
}
